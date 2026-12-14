// SPDX-License-Identifier: Apache-2.0
//! Foreground Win32 terminal input and alternate-screen presentation.
use super::{
    ENTER, ErrorLine, Input, LEAVE, Screen, TICK, Theme, frame, output_error, owner_error,
};
use std::{
    collections::VecDeque,
    io,
    mem::zeroed,
    ptr::null_mut,
    sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering},
};
use windows_sys::Win32::{
    Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{
        Console::{
            COMMON_LVB_REVERSE_VIDEO, CONSOLE_MODE, CONSOLE_SCREEN_BUFFER_INFO,
            CONSOLE_SCREEN_BUFFER_INFOEX, CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT,
            ENABLE_ECHO_INPUT, ENABLE_EXTENDED_FLAGS, ENABLE_LINE_INPUT, ENABLE_PROCESSED_INPUT,
            ENABLE_PROCESSED_OUTPUT, ENABLE_QUICK_EDIT_MODE, ENABLE_VIRTUAL_TERMINAL_INPUT,
            ENABLE_VIRTUAL_TERMINAL_PROCESSING, ENABLE_WINDOW_INPUT, GetConsoleMode,
            GetConsoleScreenBufferInfo, GetConsoleScreenBufferInfoEx, GetStdHandle, INPUT_RECORD,
            KEY_EVENT, KEY_EVENT_RECORD, ReadConsoleInputW, SHIFT_PRESSED, STD_ERROR_HANDLE,
            STD_INPUT_HANDLE, SetConsoleCtrlHandler, SetConsoleMode, WINDOW_BUFFER_SIZE_EVENT,
            WriteConsoleA, WriteConsoleW,
        },
        Threading::WaitForSingleObject,
    },
    UI::Input::KeyboardAndMouse::{
        VK_BACK, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F2, VK_F3, VK_F5, VK_F6, VK_F8, VK_F10,
        VK_HOME, VK_NEXT, VK_PACKET, VK_PRIOR, VK_RETURN, VK_UP,
    },
};

static EXIT: AtomicBool = AtomicBool::new(false);
static INPUT: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());
static OUTPUT: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());
static INPUT_MODE: AtomicU32 = AtomicU32::new(0);
static OUTPUT_MODE: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn console_control(event: u32) -> i32 {
    if !matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT | CTRL_CLOSE_EVENT) {
        return 0;
    }
    let input = INPUT.load(Ordering::Acquire);
    if input.is_null() {
        return 0;
    }
    let output = OUTPUT.load(Ordering::Relaxed);
    let mut count = 0;
    // SAFETY: These borrowed standard handles and original modes are published
    // before registration. Console close can end the process as soon as this
    // callback returns, so restore directly without waiting for Rust destructors.
    unsafe {
        WriteConsoleA(
            output,
            LEAVE.as_ptr(),
            LEAVE.len() as u32,
            &mut count,
            null_mut(),
        );
        SetConsoleMode(input, INPUT_MODE.load(Ordering::Relaxed));
        SetConsoleMode(output, OUTPUT_MODE.load(Ordering::Relaxed));
    }
    EXIT.store(true, Ordering::Release);
    1
}

pub(in super::super) struct Terminal {
    input: HANDLE,
    output: HANDLE,
    input_mode: CONSOLE_MODE,
    output_mode: CONSOLE_MODE,
    entered: bool,
    high_surrogate: Option<u16>,
    input_events: VecDeque<Input>,
    last_frame: String,
    theme: Theme,
}

fn paste_unit(key: &KEY_EVENT_RECORD) -> Option<u16> {
    // SAFETY: the console fills this member for ReadConsoleInputW.
    let unit = unsafe { key.uChar.UnicodeChar };
    if key.wVirtualKeyCode == VK_RETURN {
        Some(13)
    } else if matches!(unit, 10 | 13 | 32..=65535)
        || (unit != 0 && matches!(key.wVirtualKeyCode, 0 | VK_PACKET))
    {
        Some(unit)
    } else {
        None
    }
}

fn pasted_text(keys: &[KEY_EVENT_RECORD]) -> Option<Input> {
    // The console does not identify every clipboard event. Treat queued text
    // bursts and synthetic Unicode records as data, including any Return.
    let synthetic = keys
        .iter()
        .any(|key| matches!(key.wVirtualKeyCode, 0 | VK_PACKET));
    if keys.len() < 2 && !synthetic {
        return None;
    }
    let mut text = String::new();
    let mut previous_cr = false;
    let mut limited = false;
    for ch in char::decode_utf16(keys.iter().filter_map(paste_unit))
        .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
    {
        if ch == '\n' && previous_cr {
            previous_cr = false;
            continue;
        }
        previous_cr = ch == '\r';
        let ch = if previous_cr { '\n' } else { ch };
        if ch.is_control() && ch != '\n' {
            continue;
        }
        if text.len() + ch.len_utf8() > super::super::INPUT_LIMIT {
            limited = true;
            break;
        }
        text.push(ch);
    }
    Some(Input::Paste { text, limited })
}

#[cfg(test)]
#[test]
fn buffered_windows_text_converts_return_into_literal_newlines() {
    fn event(code: u16, unit: u16) -> KEY_EVENT_RECORD {
        // SAFETY: zero is valid for the remaining numeric console event fields.
        let mut key: KEY_EVENT_RECORD = unsafe { zeroed() };
        key.bKeyDown = 1;
        key.wVirtualKeyCode = code;
        key.uChar.UnicodeChar = unit;
        key
    }
    let command: Vec<_> = "/send\r\nfollow-up"
        .encode_utf16()
        .map(|unit| event(if unit == 13 { VK_RETURN } else { VK_PACKET }, unit))
        .collect();
    assert_eq!(
        pasted_text(&command),
        Some(Input::Paste {
            text: "/send\nfollow-up".into(),
            limited: false
        })
    );
    assert_eq!(pasted_text(&[event(VK_RETURN, 13)]), None);
}

fn background(output: HANDLE) -> Option<Theme> {
    // SAFETY: Windows fills the sized structure using the validated console output handle.
    let mut info: CONSOLE_SCREEN_BUFFER_INFOEX = unsafe { zeroed() };
    info.cbSize = size_of::<CONSOLE_SCREEN_BUFFER_INFOEX>() as u32;
    if unsafe { GetConsoleScreenBufferInfoEx(output, &mut info) } == 0 {
        return None;
    }
    let attrs = info.wAttributes;
    let index = if attrs & COMMON_LVB_REVERSE_VIDEO != 0 {
        attrs
    } else {
        attrs >> 4
    };
    let rgb = info.ColorTable[usize::from(index & 15)];
    Some(Theme::rgb(rgb as u8, (rgb >> 8) as u8, (rgb >> 16) as u8))
}

impl Terminal {
    pub(in super::super) fn open() -> Result<Self, ErrorLine> {
        // SAFETY: process standard handles are borrowed, and each mode is written
        // into valid storage only after Windows recognizes a live console handle.
        let (input, output) = unsafe {
            (
                GetStdHandle(STD_INPUT_HANDLE),
                GetStdHandle(STD_ERROR_HANDLE),
            )
        };
        let valid = |handle: HANDLE| !handle.is_null() && handle != INVALID_HANDLE_VALUE;
        let (mut input_mode, mut output_mode) = (0, 0);
        if !valid(input)
            || !valid(output)
            || unsafe { GetConsoleMode(input, &mut input_mode) } == 0
            || unsafe { GetConsoleMode(output, &mut output_mode) } == 0
        {
            return Err(input_error());
        }
        let mut terminal = Self {
            input,
            output,
            input_mode,
            output_mode,
            entered: false,
            high_surrogate: None,
            input_events: VecDeque::new(),
            last_frame: String::new(),
            theme: Theme::detect(|| background(output)),
        };
        terminal.resume()?;
        Ok(terminal)
    }

    pub(in super::super) fn resume(&mut self) -> Result<(), ErrorLine> {
        let input = (self.input_mode
            & !(ENABLE_LINE_INPUT
                | ENABLE_ECHO_INPUT
                | ENABLE_PROCESSED_INPUT
                | ENABLE_QUICK_EDIT_MODE
                | ENABLE_VIRTUAL_TERMINAL_INPUT))
            | ENABLE_EXTENDED_FLAGS
            | ENABLE_WINDOW_INPUT;
        let output =
            self.output_mode | ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING;
        self.entered = true;
        OUTPUT.store(self.output, Ordering::Relaxed);
        INPUT_MODE.store(self.input_mode, Ordering::Relaxed);
        OUTPUT_MODE.store(self.output_mode, Ordering::Relaxed);
        EXIT.store(false, Ordering::Relaxed);
        INPUT.store(self.input, Ordering::Release);
        // SAFETY: The callback is static and retains only borrowed process standard handles.
        if unsafe { SetConsoleCtrlHandler(Some(console_control), 1) } == 0 {
            self.suspend();
            return Err(input_error());
        }
        // SAFETY: the stored standard handles were verified by GetConsoleMode.
        if unsafe { SetConsoleMode(self.output, output) } == 0 {
            let error = output_error();
            self.suspend();
            return Err(error);
        }
        if unsafe { SetConsoleMode(self.input, input) } == 0 {
            let error = input_error();
            self.suspend();
            return Err(error);
        }
        self.high_surrogate = None;
        self.last_frame.clear();
        self.write(ENTER)
    }

    pub(in super::super) fn suspend(&mut self) {
        if self.entered {
            if !EXIT.load(Ordering::Acquire) {
                let _ = self.write(LEAVE);
            }
            // SAFETY: restoring the modes read from the same live handles.
            unsafe {
                SetConsoleMode(self.input, self.input_mode);
                SetConsoleMode(self.output, self.output_mode);
            }
            INPUT.store(null_mut(), Ordering::Release);
            unsafe { SetConsoleCtrlHandler(Some(console_control), 0) };
            self.entered = false;
        }
    }

    pub(super) fn has_pending_input(&self) -> Result<bool, ErrorLine> {
        if !self.input_events.is_empty() {
            return Ok(true);
        }
        // SAFETY: input is the borrowed console handle used by read.
        match unsafe { WaitForSingleObject(self.input, 0) } {
            WAIT_TIMEOUT => Ok(false),
            WAIT_OBJECT_0 => Ok(true),
            _ => Err(input_error()),
        }
    }

    pub(in super::super) fn read(&mut self) -> Result<Option<Input>, ErrorLine> {
        if EXIT.load(Ordering::Acquire) {
            self.suspend();
            return Ok(Some(Input::Quit));
        }
        if let Some(event) = self.input_events.pop_front() {
            return Ok(Some(event));
        }
        // SAFETY: wait and read borrow the validated input handle and a live
        // array of INPUT_RECORDs. The tag guards each union access below.
        match unsafe { WaitForSingleObject(self.input, TICK.as_millis() as u32) } {
            WAIT_TIMEOUT => return Ok(None),
            WAIT_OBJECT_0 => {}
            _ => return Err(input_error()),
        }
        let mut records: [INPUT_RECORD; 256] = unsafe { zeroed() };
        let mut count = 0;
        if unsafe {
            ReadConsoleInputW(
                self.input,
                records.as_mut_ptr(),
                records.len() as u32,
                &mut count,
            )
        } == 0
            || count == 0
        {
            return Err(input_error());
        }
        let mut text = Vec::new();
        for record in &records[..count as usize] {
            if record.EventType == KEY_EVENT as u16 {
                let key = unsafe { record.Event.KeyEvent };
                if key.bKeyDown == 0 {
                    if text.last().is_some_and(|pressed: &KEY_EVENT_RECORD| {
                        pressed.wVirtualScanCode != 0
                            && pressed.wVirtualScanCode == key.wVirtualScanCode
                            && pressed.wVirtualKeyCode == key.wVirtualKeyCode
                            && !matches!(pressed.wVirtualKeyCode, 0 | VK_PACKET)
                    }) {
                        self.queue_text(&mut text);
                    }
                    continue;
                }
                if paste_unit(&key).is_some() {
                    text.push(key);
                    continue;
                }
                self.queue_text(&mut text);
                if let Some(event) = self.key(key) {
                    self.input_events.push_back(event);
                }
            } else if record.EventType == WINDOW_BUFFER_SIZE_EVENT as u16 {
                self.queue_text(&mut text);
                self.last_frame.clear();
                self.input_events.push_back(Input::Resize);
            }
        }
        self.queue_text(&mut text);
        Ok(self.input_events.pop_front())
    }

    fn queue_text(&mut self, keys: &mut Vec<KEY_EVENT_RECORD>) {
        if let Some(paste) = pasted_text(keys) {
            self.high_surrogate = None;
            self.input_events.push_back(paste);
        } else if let Some(key) = keys.first()
            && let Some(event) = self.key(*key)
        {
            self.input_events.push_back(event);
        }
        keys.clear();
    }

    fn key(&mut self, key: KEY_EVENT_RECORD) -> Option<Input> {
        let unit = unsafe { key.uChar.UnicodeChar };
        let action = match key.wVirtualKeyCode {
            VK_BACK => Input::Backspace,
            VK_RETURN if key.dwControlKeyState & SHIFT_PRESSED != 0 => Input::Newline,
            VK_RETURN => Input::Enter,
            VK_F5 => Input::Preview,
            VK_F3 if unit == 0 => Input::Full,
            VK_F1 => Input::Commands,
            // Function keys have no text representation that a pasted prompt
            // could use to invoke commands or approval actions.
            VK_F2 if unit == 0 => Input::Command,
            VK_F6 if unit == 0 => Input::Send,
            VK_F8 if unit == 0 => Input::Stop,
            VK_F10 if unit == 0 => Input::Quit,
            VK_UP if unit == 0 => Input::Up,
            VK_DOWN if unit == 0 => Input::Down,
            VK_PRIOR => Input::PageUp,
            VK_NEXT => Input::PageDown,
            VK_HOME => Input::Top,
            VK_END => Input::Bottom,
            VK_ESCAPE => Input::Clear,
            _ if unit == 3 => Input::Interrupt,
            _ if unit == 17 => Input::Quit,
            _ => return self.character(unit).map(Input::Character),
        };
        self.high_surrogate = None;
        Some(action)
    }

    fn character(&mut self, unit: u16) -> Option<char> {
        if (0xd800..=0xdbff).contains(&unit) {
            self.high_surrogate = Some(unit);
            return None;
        }
        let high = self.high_surrogate.take();
        let character = if (0xdc00..=0xdfff).contains(&unit) {
            char::decode_utf16([high?, unit]).next()?.ok()?
        } else {
            char::from_u32(u32::from(unit))?
        };
        (!character.is_control()).then_some(character)
    }

    pub(in super::super) fn paint(
        &mut self,
        screen: &Screen<'_>,
        input: &str,
        offset: usize,
    ) -> Result<(usize, usize), ErrorLine> {
        // SAFETY: the buffer info is filled by Windows for the validated screen.
        let mut info: CONSOLE_SCREEN_BUFFER_INFO = unsafe { zeroed() };
        if unsafe { GetConsoleScreenBufferInfo(self.output, &mut info) } == 0 {
            return Err(output_error());
        }
        let columns = (i32::from(info.srWindow.Right) - i32::from(info.srWindow.Left) + 1) as usize;
        let rows = (i32::from(info.srWindow.Bottom) - i32::from(info.srWindow.Top) + 1) as usize;
        let (frame, page, start) = frame(screen, input, offset, columns, rows, self.theme);
        if frame != self.last_frame {
            self.write(&frame)?;
            self.last_frame = frame;
        }
        Ok((page, start))
    }

    fn write(&self, text: &str) -> Result<(), ErrorLine> {
        let text = text.encode_utf16().collect::<Vec<_>>();
        let mut count = 0;
        // SAFETY: Windows reads the supplied UTF-16 slice for the exact number
        // of units specified. No handle is transferred or closed.
        if unsafe {
            WriteConsoleW(
                self.output,
                text.as_ptr(),
                text.len() as u32,
                &mut count,
                null_mut(),
            )
        } == 0
            || count as usize != text.len()
        {
            return Err(output_error());
        }
        Ok(())
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.suspend();
    }
}

#[cfg(test)]
pub(super) fn simulate_close_for_test() {
    // SAFETY: called by the isolated callback fixture with its own verified console.
    assert_eq!(unsafe { console_control(CTRL_CLOSE_EVENT) }, 1);
}

fn input_error() -> ErrorLine {
    let error = io::Error::last_os_error();
    owner_error(
        "workbench_terminal_input",
        &format!("Could not use the live Windows console: {error}"),
    )
}
