// SPDX-License-Identifier: Apache-2.0
//! Foreground Win32 terminal input and alternate-screen presentation.
use super::{ENTER, ErrorLine, Input, LEAVE, Screen, TICK, frame, output_error, owner_error};
use std::{io, mem::zeroed, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{
        Console::{
            CONSOLE_MODE, CONSOLE_SCREEN_BUFFER_INFO, ENABLE_ECHO_INPUT, ENABLE_EXTENDED_FLAGS,
            ENABLE_LINE_INPUT, ENABLE_PROCESSED_INPUT, ENABLE_PROCESSED_OUTPUT,
            ENABLE_QUICK_EDIT_MODE, ENABLE_VIRTUAL_TERMINAL_INPUT,
            ENABLE_VIRTUAL_TERMINAL_PROCESSING, ENABLE_WINDOW_INPUT, GetConsoleMode,
            GetConsoleScreenBufferInfo, GetStdHandle, INPUT_RECORD, KEY_EVENT, ReadConsoleInputW,
            SHIFT_PRESSED, STD_ERROR_HANDLE, STD_INPUT_HANDLE, SetConsoleMode,
            WINDOW_BUFFER_SIZE_EVENT, WriteConsoleW,
        },
        Threading::WaitForSingleObject,
    },
    UI::Input::KeyboardAndMouse::{
        VK_BACK, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F2, VK_F3, VK_F5, VK_F6, VK_F8, VK_F10,
        VK_HOME, VK_NEXT, VK_PRIOR, VK_RETURN, VK_UP,
    },
};

pub(in super::super) struct Terminal {
    input: HANDLE,
    output: HANDLE,
    input_mode: CONSOLE_MODE,
    output_mode: CONSOLE_MODE,
    entered: bool,
    high_surrogate: Option<u16>,
    last_frame: String,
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
            last_frame: String::new(),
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
        // SAFETY: the stored standard handles were verified by GetConsoleMode.
        if unsafe { SetConsoleMode(self.output, output) } == 0 {
            return Err(output_error());
        }
        if unsafe { SetConsoleMode(self.input, input) } == 0 {
            unsafe { SetConsoleMode(self.output, self.output_mode) };
            return Err(input_error());
        }
        self.entered = true;
        self.high_surrogate = None;
        self.last_frame.clear();
        self.write(ENTER)
    }

    pub(in super::super) fn suspend(&mut self) {
        if self.entered {
            let _ = self.write(LEAVE);
            // SAFETY: restoring the modes read from the same live handles.
            unsafe {
                SetConsoleMode(self.input, self.input_mode);
                SetConsoleMode(self.output, self.output_mode);
            }
            self.entered = false;
        }
    }

    pub(in super::super) fn read(&mut self) -> Result<Option<Input>, ErrorLine> {
        // SAFETY: wait and read use the borrowed input handle and one valid
        // INPUT_RECORD. Only read the union after checking its event tag.
        match unsafe { WaitForSingleObject(self.input, TICK.as_millis() as u32) } {
            WAIT_TIMEOUT => return Ok(None),
            WAIT_OBJECT_0 => {}
            _ => return Err(input_error()),
        }
        let mut record: INPUT_RECORD = unsafe { zeroed() };
        let mut count = 0;
        if unsafe { ReadConsoleInputW(self.input, &mut record, 1, &mut count) } == 0 || count != 1 {
            return Err(input_error());
        }
        if record.EventType == WINDOW_BUFFER_SIZE_EVENT as u16 {
            self.last_frame.clear();
            return Ok(Some(Input::Resize));
        }
        if record.EventType != KEY_EVENT as u16 {
            return Ok(None);
        }
        let key = unsafe { record.Event.KeyEvent };
        if key.bKeyDown == 0 {
            return Ok(None);
        }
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
            _ if unit == 3 => Input::Stop,
            _ => return Ok(self.character(unit).map(Input::Character)),
        };
        self.high_surrogate = None;
        Ok(Some(action))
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
        let (frame, page, start) = frame(screen, input, offset, columns, rows);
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

fn input_error() -> ErrorLine {
    let error = io::Error::last_os_error();
    owner_error(
        "workbench_terminal_input",
        &format!("Could not use the live Windows console: {error}"),
    )
}
