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
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering},
    },
    thread::JoinHandle,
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
            GetConsoleScreenBufferInfo, GetConsoleScreenBufferInfoEx,
            GetNumberOfConsoleInputEvents, GetStdHandle, INPUT_RECORD, KEY_EVENT, KEY_EVENT_RECORD,
            ReadConsoleInputW, SHIFT_PRESSED, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
            SetConsoleCtrlHandler, SetConsoleMode, WINDOW_BUFFER_SIZE_EVENT, WriteConsoleA,
            WriteConsoleW,
        },
        Threading::WaitForSingleObject,
    },
    UI::Input::KeyboardAndMouse::{
        VK_BACK, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F8,
        VK_F10, VK_HOME, VK_NEXT, VK_PACKET, VK_PRIOR, VK_RETURN, VK_UP,
    },
};

// Allow a short gap between the console's writes for one text burst. A
// standalone Return after that gap is still a normal physical Enter.
const INPUT_BURST_GAP_MS: u32 = 6;
const MAX_BURST_UNITS: usize = 2 * super::super::INPUT_LIMIT + 2;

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
    typed: Arc<Typed>,
    reader: Option<JoinHandle<()>>,
    last_frame: String,
    theme: Theme,
}

/// Input read from the console, in the order it arrived.
///
/// The console marks neither typed keys nor pasted text. Only the time between
/// records tells them apart, so a thread reads them as they arrive. Reading them
/// only when a command finishes would make everything typed meanwhile look like
/// one paste, and a typed command would become text of the prompt.
#[derive(Default)]
struct Typed {
    queue: Mutex<Queue>,
    arrived: Condvar,
    stop: AtomicBool,
}

#[derive(Default)]
struct Queue {
    events: VecDeque<Input>,
    /// Records were taken from the console and their burst may still grow.
    receiving: bool,
    failed: Option<ErrorLine>,
}

impl Typed {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn receive(&self, input: HANDLE) {
        let mut decoder = Decoder::default();
        let failed = loop {
            if self.stop.load(Ordering::Acquire) {
                break None;
            }
            match wait(input, TICK.as_millis() as u32) {
                Ok(false) => continue,
                Ok(true) if self.stop.load(Ordering::Acquire) => break None,
                Ok(true) => {}
                Err(error) => break Some(error),
            }
            self.queue().receiving = true;
            let read = decoder.read_burst(input);
            let mut queue = self.queue();
            queue.receiving = false;
            queue.events.append(&mut decoder.events);
            self.arrived.notify_all();
            if let Err(error) = read {
                break Some(error);
            }
        };
        self.queue().failed = failed;
        self.arrived.notify_all();
    }
}

/// Reports whether the console has input within the wait.
fn wait(input: HANDLE, milliseconds: u32) -> Result<bool, ErrorLine> {
    // SAFETY: input is the borrowed console handle validated by open.
    match unsafe { WaitForSingleObject(input, milliseconds) } {
        WAIT_TIMEOUT => Ok(false),
        WAIT_OBJECT_0 => Ok(true),
        _ => Err(input_error()),
    }
}

/// Turns the records of one burst into keys or pasted text.
#[derive(Default)]
struct Decoder {
    high_surrogate: Option<u16>,
    events: VecDeque<Input>,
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
    // Keep short, single-line bursts usable for fast typing and IMEs.
    // A real standalone Return remains a key. A synthetic Return is data.
    if let [key] = keys
        && key.wVirtualKeyCode == VK_RETURN
        && key.wVirtualScanCode != 0
    {
        return None;
    }
    let has_line_break = keys
        .iter()
        .any(|key| matches!(paste_unit(key), Some(10 | 13)));
    if !has_line_break
        && char::decode_utf16(keys.iter().filter_map(paste_unit))
            .take(4)
            .count()
            < 4
    {
        return None;
    }
    let mut text = String::new();
    let mut previous_cr = false;
    let mut limited = keys.len() == MAX_BURST_UNITS;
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
            typed: Arc::default(),
            reader: None,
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
        self.last_frame.clear();
        self.write(ENTER)?;
        self.typed.stop.store(false, Ordering::Release);
        self.typed.queue().failed = None;
        let typed = Arc::clone(&self.typed);
        let console = self.input as usize;
        self.reader = Some(
            std::thread::Builder::new()
                .name("console-input".into())
                .spawn(move || typed.receive(console as HANDLE))
                .map_err(|_| input_error())?,
        );
        Ok(())
    }

    pub(in super::super) fn suspend(&mut self) {
        // Nothing else may read the console while another program or prompt owns it.
        if let Some(reader) = self.reader.take() {
            self.typed.stop.store(true, Ordering::Release);
            let _ = reader.join();
        }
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

    pub(in super::super) fn has_pending_input(&self) -> Result<bool, ErrorLine> {
        // Look at the console first. The reader marks a burst before it takes the records.
        if wait(self.input, 0)? {
            return Ok(true);
        }
        let queue = self.typed.queue();
        Ok(queue.receiving || !queue.events.is_empty())
    }

    pub(in super::super) fn read(&mut self) -> Result<Option<Input>, ErrorLine> {
        if EXIT.load(Ordering::Acquire) {
            self.suspend();
            return Ok(Some(Input::Quit));
        }
        let (mut queue, _) = self
            .typed
            .arrived
            .wait_timeout_while(self.typed.queue(), TICK, |queue| {
                queue.events.is_empty() && queue.failed.is_none()
            })
            .unwrap_or_else(PoisonError::into_inner);
        let event = queue.events.pop_front();
        if event.is_none()
            && let Some(error) = &queue.failed
        {
            return Err(error.clone());
        }
        drop(queue);
        if event == Some(Input::Resize) {
            self.last_frame.clear();
        }
        Ok(event)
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

impl Decoder {
    /// Reads the records that arrive together.
    fn read_burst(&mut self, input: HANDLE) -> Result<(), ErrorLine> {
        // SAFETY: zero is valid for these numeric records, which Windows overwrites.
        let mut records: [INPUT_RECORD; 256] = unsafe { zeroed() };
        let mut text = Vec::new();
        let mut resized = false;
        loop {
            let mut count = 0;
            // SAFETY: both calls borrow the validated input handle and live storage.
            // The count keeps the read from blocking when another process took the
            // records. The tag guards each union access below.
            if unsafe { GetNumberOfConsoleInputEvents(input, &mut count) } == 0 {
                return Err(input_error());
            }
            if count > 0
                && unsafe {
                    ReadConsoleInputW(
                        input,
                        records.as_mut_ptr(),
                        records.len() as u32,
                        &mut count,
                    )
                } == 0
            {
                return Err(input_error());
            }
            for record in &records[..count as usize] {
                if record.EventType == KEY_EVENT as u16 {
                    self.queue_key(unsafe { record.Event.KeyEvent }, &mut text);
                } else if record.EventType == WINDOW_BUFFER_SIZE_EVENT as u16 {
                    resized = true;
                }
            }
            let gap = if text.is_empty() {
                0
            } else {
                INPUT_BURST_GAP_MS
            };
            if !wait(input, gap)? {
                break;
            }
        }
        self.queue_text(&mut text);
        if resized {
            self.events.push_back(Input::Resize);
        }
        Ok(())
    }

    fn queue_key(&mut self, key: KEY_EVENT_RECORD, text: &mut Vec<KEY_EVENT_RECORD>) {
        // Both conhost and ConPTY can pair pasted characters with key-up
        // records and emit modifier keys. Neither marks the end of a burst.
        if key.bKeyDown == 0 {
            return;
        }
        if paste_unit(&key).is_some() {
            if text.len() < MAX_BURST_UNITS {
                text.push(key);
            }
        } else if let Some(event) = self.key(key) {
            self.queue_text(text);
            self.high_surrogate = None;
            self.events.push_back(event);
        }
    }

    fn queue_text(&mut self, keys: &mut Vec<KEY_EVENT_RECORD>) {
        if let Some(paste) = pasted_text(keys) {
            self.high_surrogate = None;
            self.events.push_back(paste);
        } else {
            for key in keys.iter().copied() {
                if let Some(event) = self.key(key) {
                    self.events.push_back(event);
                }
            }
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
            VK_F4 if unit == 0 => Input::AddFolder,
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

#[cfg(test)]
#[test]
fn buffered_windows_text_converts_return_into_literal_newlines() {
    fn event(code: u16, unit: u16) -> KEY_EVENT_RECORD {
        // SAFETY: zero is valid for the remaining numeric console event fields.
        let mut key: KEY_EVENT_RECORD = unsafe { zeroed() };
        key.bKeyDown = 1;
        key.wVirtualKeyCode = code;
        if code == VK_RETURN {
            key.wVirtualScanCode = 0x1c;
        }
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

#[cfg(test)]
mod burst_tests {
    use super::*;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT;

    fn key_pair(code: u16, unit: u16, shift: bool) -> [KEY_EVENT_RECORD; 2] {
        let key = KEY_EVENT_RECORD {
            bKeyDown: 1,
            wRepeatCount: 1,
            wVirtualKeyCode: code,
            wVirtualScanCode: code,
            uChar: windows_sys::Win32::System::Console::KEY_EVENT_RECORD_0 { UnicodeChar: unit },
            dwControlKeyState: if shift { SHIFT_PRESSED } else { 0 },
        };
        [key, KEY_EVENT_RECORD { bKeyDown: 0, ..key }]
    }

    #[test]
    fn paired_paste_with_shift_and_unicode_cannot_submit_a_slash_command() {
        let mut records = Vec::new();
        for unit in "/send\r/search x\rCafé Ω".encode_utf16() {
            let code = match unit {
                13 => VK_RETURN,
                0x00e9 | 0x03a9 => VK_PACKET,
                _ => u16::from((unit as u8).to_ascii_uppercase()),
            };
            let shift = unit == u16::from(b'C');
            if shift {
                records.push(key_pair(VK_SHIFT, 0, true)[0]);
            }
            records.extend(key_pair(code, unit, shift));
            if shift {
                records.push(key_pair(VK_SHIFT, 0, false)[1]);
            }
        }
        let mut console = Decoder::default();
        let mut text = Vec::new();
        for key in records {
            console.queue_key(key, &mut text);
        }
        console.queue_text(&mut text);
        assert_eq!(
            console.events,
            [Input::Paste {
                text: "/send\n/search x\nCafé Ω".into(),
                limited: false,
            }]
        );
    }

    #[test]
    fn physical_f4_requests_setup_but_f4_with_text_does_not() {
        let mut console = Decoder::default();
        let mut text = Vec::new();
        for key in key_pair(VK_F4, 0, false) {
            console.queue_key(key, &mut text);
        }
        console.queue_text(&mut text);
        assert_eq!(console.events.pop_front(), Some(Input::AddFolder));
        for key in key_pair(VK_F4, u16::from(b'x'), false) {
            console.queue_key(key, &mut text);
        }
        console.queue_text(&mut text);
        assert_eq!(console.events, [Input::Character('x')]);
    }

    #[test]
    fn three_ime_characters_type_and_four_become_pasted_text() {
        let input = "éΩ東京";
        let keys: Vec<_> = input
            .encode_utf16()
            .map(|unit| key_pair(VK_PACKET, unit, false)[0])
            .collect();
        let mut console = Decoder::default();
        console.queue_text(&mut keys[..3].to_vec());
        assert_eq!(console.events, ['é', 'Ω', '東'].map(Input::Character));
        console.events.clear();
        console.queue_text(&mut keys.clone());
        assert_eq!(
            console.events.pop_front(),
            Some(Input::Paste {
                text: input.into(),
                limited: false,
            })
        );
    }

    #[test]
    fn overlapping_keys_stay_typed_before_a_separate_enter() {
        use super::super::Event;

        let mut console = Decoder::default();
        let mut text = Vec::new();
        let [x, x_up] = key_pair(u16::from(b'X'), u16::from(b'x'), false);
        let [y, y_up] = key_pair(u16::from(b'Y'), u16::from(b'y'), false);
        for key in [x, y, x_up, y_up] {
            console.queue_key(key, &mut text);
        }
        console.queue_text(&mut text);
        let mut composer = "/search ".to_owned();
        for event in console.events.drain(..) {
            assert!(matches!(event, Input::Character(_)));
            super::super::edit_text(&mut composer, &event);
        }
        for key in key_pair(VK_RETURN, 13, false) {
            console.queue_key(key, &mut text);
        }
        console.queue_text(&mut text);
        assert_eq!(
            Event::poll(false, Some(&mut composer), None, || Ok(console
                .events
                .pop_front()))
            .unwrap(),
            Event::Run("/search xy".into())
        );
    }

    #[test]
    fn short_burst_with_line_break_and_lone_synthetic_return_are_data() {
        let a = key_pair(u16::from(b'A'), u16::from(b'a'), false)[0];
        let physical_return = key_pair(VK_RETURN, 13, false)[0];
        assert_eq!(
            pasted_text(&[a, physical_return]),
            Some(Input::Paste {
                text: "a\n".into(),
                limited: false,
            })
        );
        let synthetic_return = KEY_EVENT_RECORD {
            wVirtualScanCode: 0,
            ..physical_return
        };
        assert_eq!(
            pasted_text(&[synthetic_return]),
            Some(Input::Paste {
                text: "\n".into(),
                limited: false,
            })
        );
    }

    #[test]
    fn return_at_start_of_the_next_console_read_remains_literal() {
        let mut console = Decoder::default();
        let mut text = Vec::new();
        for _ in 0..128 {
            for key in key_pair(u16::from(b'A'), u16::from(b'a'), false) {
                console.queue_key(key, &mut text);
            }
        }
        assert!(console.events.is_empty());
        for key in key_pair(VK_RETURN, 13, false) {
            console.queue_key(key, &mut text);
        }
        console.queue_text(&mut text);
        assert_eq!(
            console.events.pop_front(),
            Some(Input::Paste {
                text: format!("{}\n", "a".repeat(128)),
                limited: false,
            })
        );
        for key in key_pair(VK_RETURN, 13, false) {
            console.queue_key(key, &mut text);
        }
        console.queue_text(&mut text);
        assert_eq!(console.events.pop_front(), Some(Input::Enter));
    }
}

#[cfg(test)]
mod typed_ahead_tests {
    use super::super::{Editor, Event, edit_text};
    use super::*;
    use std::{
        fs::OpenOptions,
        os::windows::{io::AsRawHandle, process::CommandExt},
        sync::mpsc,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::System::{
        Console::{INPUT_RECORD_0, KEY_EVENT_RECORD_0, SetStdHandle, WriteConsoleInputW},
        Threading::CREATE_NO_WINDOW,
    };

    const CHILD: &str = "AIRK_TEST_TYPED_AHEAD";
    const OBSERVED: &str = "observed: ";
    // A person at an ordinary typing speed.
    const KEY_INTERVAL: Duration = Duration::from_millis(100);

    fn records(text: &str) -> Vec<INPUT_RECORD> {
        text.encode_utf16()
            .flat_map(|unit| {
                let (code, unit) = if unit == 10 {
                    (VK_RETURN, 13)
                } else {
                    (VK_PACKET, unit)
                };
                [1, 0].map(|down| INPUT_RECORD {
                    EventType: KEY_EVENT as u16,
                    Event: INPUT_RECORD_0 {
                        KeyEvent: KEY_EVENT_RECORD {
                            bKeyDown: down,
                            wRepeatCount: 1,
                            wVirtualKeyCode: code,
                            wVirtualScanCode: 0x1c,
                            uChar: KEY_EVENT_RECORD_0 { UnicodeChar: unit },
                            dwControlKeyState: 0,
                        },
                    },
                })
            })
            .collect()
    }

    fn write(input: usize, records: &[INPUT_RECORD]) {
        let mut count = 0;
        // SAFETY: the handle is this process's own console and the slice outlives the call.
        assert_ne!(
            unsafe {
                WriteConsoleInputW(
                    input as HANDLE,
                    records.as_ptr(),
                    records.len() as u32,
                    &mut count,
                )
            },
            0
        );
        assert_eq!(count as usize, records.len());
    }

    /// Runs the composer as the console does until a line is submitted or pasted.
    fn next_line(terminal: &mut Terminal, editor: &mut Editor) -> String {
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            let composer = (!editor.pasted).then_some(&mut editor.composer);
            match Event::poll(false, composer, None, || terminal.read()).unwrap() {
                Event::Run(line) => return format!("run {line}"),
                Event::Key(Input::Enter) => return format!("preview {}", editor.composer),
                Event::Key(Input::Paste { text, .. }) => return format!("paste {text}"),
                Event::Key(key) => {
                    edit_text(&mut editor.composer, &key);
                }
                Event::Idle | Event::Refresh => {}
            }
        }
        format!("nothing after {}", editor.composer)
    }

    #[test]
    fn a_command_typed_while_another_runs_is_still_a_typed_command() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["typed_ahead_child", "--ignored", "--nocapture"])
            .env(CHILD, "1")
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{text}");
        let observed: Vec<_> = text
            .lines()
            .filter_map(|line| line.strip_prefix(OBSERVED))
            .collect();
        assert_eq!(
            observed,
            [
                "run /evidence add 1",
                "run /draft show",
                "run /context list",
                // A paste stays text also when the console was busy.
                "paste /send\\nfollow-up",
            ]
        );
    }

    #[test]
    #[ignore = "run inside its own console by a_command_typed_while_another_runs_is_still_a_typed_command"]
    fn typed_ahead_child() {
        assert!(
            std::env::var_os(CHILD).is_some(),
            "needs its own hidden console"
        );
        let open = |name| {
            OpenOptions::new()
                .read(true)
                .write(true)
                .open(name)
                .unwrap()
        };
        let (input, screen) = (open("CONIN$"), open("CONOUT$"));
        // SAFETY: both files stay open until the end of this test process's only test.
        unsafe {
            assert_ne!(SetStdHandle(STD_INPUT_HANDLE, input.as_raw_handle()), 0);
            assert_ne!(SetStdHandle(STD_ERROR_HANDLE, screen.as_raw_handle()), 0);
        }
        let console = input.as_raw_handle() as usize;
        let mut terminal = Terminal::open().unwrap();
        let mut editor = Editor::default();
        let (typed, finished) = mpsc::channel();
        let typist = std::thread::spawn(move || {
            let type_line = |line: &str| {
                for key in line.chars() {
                    write(console, &records(&key.to_string()));
                    std::thread::sleep(KEY_INTERVAL);
                }
                typed.send(()).unwrap();
            };
            type_line("/evidence add 1\n");
            type_line("/draft show\n");
            type_line("/context list\n");
            write(console, &records("/send\nfollow-up"));
            typed.send(()).unwrap();
        });

        // This process's standard error is the console, so the caller compares these lines.
        let mut observe = || {
            let line = next_line(&mut terminal, &mut editor).replace('\n', "\\n");
            println!("\n{OBSERVED}{line}");
        };
        observe();
        // The console is busy with that command until everything else has been typed.
        for _ in 0..4 {
            finished.recv_timeout(Duration::from_secs(30)).unwrap();
        }
        typist.join().unwrap();
        for _ in 0..3 {
            observe();
        }
    }
}
