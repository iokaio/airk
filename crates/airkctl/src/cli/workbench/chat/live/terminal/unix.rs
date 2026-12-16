// SPDX-License-Identifier: Apache-2.0
//! Foreground Linux and macOS terminal I/O.
use super::{
    ENTER, ErrorLine, Input, LEAVE, Screen, TICK, Theme, frame,
    keys::{Keys, PasteReview},
    output_error, owner_error,
};
use std::{
    collections::VecDeque,
    io::{self, Write},
    mem::MaybeUninit,
};

const PASTE_ON: &str = "\x1b[?2004h";
const PASTE_OFF: &str = "\x1b[?2004l";

pub(in super::super) struct Terminal {
    saved: libc::termios,
    signals: Option<super::signals::Signals>,
    entered: bool,
    keys: Keys,
    review: Option<PasteReview>,
    bytes: VecDeque<u8>,
    last_size: (usize, usize),
    last_frame: String,
    theme: Theme,
}

impl Terminal {
    pub(in super::super) fn open() -> Result<Self, ErrorLine> {
        if std::env::var_os("TERM").is_some_and(|term| term == "dumb") {
            return Err(owner_error(
                "workbench_terminal_input",
                "Workbench needs a terminal with ANSI screen and key support.",
            ));
        }
        require_foreground()?;
        let mut saved = MaybeUninit::uninit();
        // SAFETY: the verified stdin terminal descriptor is borrowed and the
        // buffer is initialized by a successful tcgetattr.
        if unsafe { libc::tcgetattr(libc::STDIN_FILENO, saved.as_mut_ptr()) } != 0 {
            return Err(input_error(io::Error::last_os_error()));
        }
        let mut terminal = Self {
            saved: unsafe { saved.assume_init() },
            signals: None,
            entered: false,
            keys: Keys::default(),
            review: None,
            bytes: VecDeque::new(),
            last_size: (0, 0),
            last_frame: String::new(),
            theme: Theme::Dark,
        };
        terminal.resume()?;
        terminal.theme = Theme::detect(|| terminal.background());
        Ok(terminal)
    }

    // Query only the foreground tty. Keep every byte for the normal key decoder, including
    // keys that arrive before the reply and bracketed paste that resembles a color report.
    fn background(&mut self) -> Option<Theme> {
        use std::time::{Duration, Instant};
        write("\x1b]11;?\x07").ok()?;
        let deadline = Instant::now() + Duration::from_millis(80);
        let mut decoder = Keys::default();
        let mut ready = libc::pollfd {
            fd: libc::STDIN_FILENO,
            events: libc::POLLIN,
            revents: 0,
        };
        while self.bytes.len() < 512 {
            let remaining = deadline.checked_duration_since(Instant::now())?;
            // SAFETY: one borrowed tty descriptor and initialized, bounded input storage.
            if unsafe { libc::poll(&mut ready, 1, remaining.as_millis() as i32) } <= 0
                || ready.revents & libc::POLLIN == 0
            {
                break;
            }
            let mut bytes = [0u8; 128];
            let count = unsafe { libc::read(ready.fd, bytes.as_mut_ptr().cast(), bytes.len()) };
            if count <= 0 {
                break;
            }
            let bytes = &bytes[..count as usize];
            self.bytes.extend(bytes);
            for &byte in bytes {
                decoder.push(byte);
                if let Some(theme) = decoder.background.take() {
                    return Some(theme);
                }
            }
        }
        None
    }

    pub(in super::super) fn resume(&mut self) -> Result<(), ErrorLine> {
        require_foreground()?;
        self.signals = Some(super::signals::Signals::install().map_err(input_error)?);
        let mut raw = self.saved;
        // SAFETY: raw is a copy of the modes from the same terminal.
        unsafe { libc::cfmakeraw(&mut raw) };
        raw.c_cc[libc::VMIN] = 0;
        raw.c_cc[libc::VTIME] = 0;
        if unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, &raw) } != 0 {
            return Err(input_error(io::Error::last_os_error()));
        }
        self.entered = true;
        self.keys = Keys::default();
        self.bytes.clear();
        self.last_frame.clear();
        write(ENTER)?;
        write(PASTE_ON)
    }

    pub(in super::super) fn suspend(&mut self) {
        if self.entered {
            let _ = write(PASTE_OFF);
            let _ = write(LEAVE);
            // SAFETY: restores the modes read from the borrowed descriptor.
            unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, &self.saved) };
            self.entered = false;
        }
        self.signals.take();
    }

    pub(in super::super) fn read(&mut self) -> Result<Option<Input>, ErrorLine> {
        if self
            .signals
            .as_ref()
            .is_some_and(super::signals::Signals::exiting)
        {
            self.suspend();
            return Ok(Some(Input::Quit));
        }
        let Some(key) = self.raw_key()? else {
            return Ok(None);
        };
        if let Input::Paste { limited, .. } = &key {
            let code = super::super::challenge_text(&super::super::id()?);
            self.review = Some(PasteReview::new(code, *limited));
            return Ok(Some(key));
        }
        if let Some(review) = &mut self.review {
            if review.accept(key) {
                self.review = None;
            }
            return Ok(None);
        }
        Ok(Some(key))
    }

    pub(in super::super) fn has_pending_input(&self) -> Result<bool, ErrorLine> {
        if !self.bytes.is_empty() {
            return Ok(true);
        }
        let mut ready = libc::pollfd {
            fd: libc::STDIN_FILENO,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one initialized poll record, checked without waiting.
        match unsafe { libc::poll(&mut ready, 1, 0) } {
            -1 => interrupted(io::Error::last_os_error()).map(|_| true),
            0 => Ok(false),
            _ => Ok(true),
        }
    }

    pub(super) fn finish_recovery_input(&mut self) {
        self.keys.finish_recovery();
    }

    fn raw_key(&mut self) -> Result<Option<Input>, ErrorLine> {
        while let Some(byte) = self.bytes.pop_front() {
            if let Some(key) = self.keys.push(byte) {
                return Ok(Some(key));
            }
        }
        let mut ready = libc::pollfd {
            fd: libc::STDIN_FILENO,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: ready is one initialized poll record, with a bounded timeout.
        match unsafe { libc::poll(&mut ready, 1, TICK.as_millis() as i32) } {
            0 => return Ok(self.keys.expire_escape()),
            -1 => return interrupted(io::Error::last_os_error()),
            _ => {}
        }
        if ready.revents & libc::POLLIN == 0 {
            return Err(owner_error(
                "workbench_terminal_input",
                "The terminal input closed.",
            ));
        }
        let mut bytes = [0; 256];
        // SAFETY: the pointer and length describe a writable stack slice.
        let count = unsafe { libc::read(ready.fd, bytes.as_mut_ptr().cast(), bytes.len()) };
        if count < 0 {
            return interrupted(io::Error::last_os_error());
        }
        if count == 0 && ready.revents & libc::POLLHUP != 0 {
            return Err(owner_error(
                "workbench_terminal_input",
                "The terminal input closed.",
            ));
        }
        self.bytes.extend(&bytes[..count as usize]);
        while let Some(byte) = self.bytes.pop_front() {
            if let Some(key) = self.keys.push(byte) {
                return Ok(Some(key));
            }
        }
        Ok(None)
    }

    pub(in super::super) fn paint(
        &mut self,
        screen: &Screen<'_>,
        input: &str,
        offset: usize,
    ) -> Result<(usize, usize), ErrorLine> {
        let size = dimensions()?;
        if size != self.last_size {
            self.last_size = size;
            self.last_frame.clear();
        }
        let input = self
            .review
            .as_ref()
            .map_or(input, |review| review.prompt.as_str());
        let (frame, page, start) = frame(screen, input, offset, size.0, size.1, self.theme);
        if frame != self.last_frame {
            write(&frame)?;
            self.last_frame = frame;
        }
        Ok((page, start))
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.suspend();
    }
}

fn require_foreground() -> Result<(), ErrorLine> {
    // SAFETY: these process and terminal queries borrow standard descriptors.
    let foreground = unsafe {
        let group = libc::getpgrp();
        libc::tcgetpgrp(libc::STDIN_FILENO) == group
            && libc::tcgetpgrp(libc::STDERR_FILENO) == group
    };
    if !foreground {
        return Err(owner_error(
            "workbench_terminal_input",
            "Start Workbench in the foreground of the same terminal for input and diagnostics.",
        ));
    }
    Ok(())
}

fn dimensions() -> Result<(usize, usize), ErrorLine> {
    let mut size: MaybeUninit<libc::winsize> = MaybeUninit::uninit();
    // SAFETY: TIOCGWINSZ initializes one winsize at the pointer on success.
    if unsafe { libc::ioctl(libc::STDERR_FILENO, libc::TIOCGWINSZ, size.as_mut_ptr()) } != 0 {
        return Err(output_error());
    }
    let size = unsafe { size.assume_init() };
    Ok((
        usize::from(size.ws_col).max(1),
        usize::from(size.ws_row).max(1),
    ))
}

fn write(text: &str) -> Result<(), ErrorLine> {
    let mut output = io::stderr().lock();
    output
        .write_all(text.as_bytes())
        .and_then(|()| output.flush())
        .map_err(|_| output_error())
}

fn interrupted(error: io::Error) -> Result<Option<Input>, ErrorLine> {
    if error.kind() == io::ErrorKind::Interrupted {
        return Ok(None);
    }
    Err(input_error(error))
}

fn input_error(error: io::Error) -> ErrorLine {
    owner_error(
        "workbench_terminal_input",
        &format!("Could not use the live terminal: {error}"),
    )
}
