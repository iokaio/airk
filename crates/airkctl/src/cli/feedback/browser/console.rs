// SPDX-License-Identifier: Apache-2.0
use super::{Entry, Failure};
use crate::cli::feedback::{Outcome, foreground_console, new_attempt, show_review, submit};
use std::{
    fs::File,
    io::{self, Write},
    os::windows::io::AsRawHandle,
};
use windows_sys::Win32::{
    Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{
        Console::{GetConsoleWindow, INPUT_RECORD, KEY_EVENT, ReadConsoleInputW},
        Threading::WaitForSingleObject,
    },
    UI::WindowsAndMessaging::{GetForegroundWindow, IsWindowVisible},
};

pub(super) struct Console {
    input: File,
    output: File,
}
const VK_F8: u16 = 0x77;
const ALT_CTRL_SHIFT: u32 = 0x001f;
const NO_CONSOLE: &str = "feedback_interactive_required";

impl Console {
    pub(super) fn open() -> io::Result<Self> {
        // A hidden pseudoconsole window cannot establish foreground ownership.
        // SAFETY: these APIs only inspect the calling process's console/window.
        if !foreground_console() || unsafe { IsWindowVisible(GetConsoleWindow()) } == 0 {
            return Err(io::ErrorKind::NotConnected.into());
        }
        Ok(Self {
            input: File::open("CONIN$")?,
            output: File::options().write(true).open("CONOUT$")?,
        })
    }

    pub(super) fn review(mut self, entry: &Entry) -> Result<Outcome, Failure> {
        if !entry.waiting() {
            return Err(super::STALE);
        }
        let code = new_attempt().map_err(|_| NO_CONSOLE)?;
        let code = &code[..8];
        let answer = self.read_confirmation(entry, &format!("submit {code}"))?;
        let mut outcome = entry.confirm_and_deliver(code, &answer, submit)?;
        if outcome == Outcome::DuplicateRisk {
            writeln!(self.output, "\n{}", crate::cli::feedback::DUPLICATE_WARNING)
                .map_err(|_| NO_CONSOLE)?;
            let fresh = new_attempt().map_err(|_| NO_CONSOLE)?;
            let code = &fresh[..8];
            let answer = self.read_confirmation(entry, &format!("duplicate {code}"))?;
            outcome = entry.confirm_duplicate(code, &answer, submit)?;
        }
        let _ = writeln!(self.output, "\n{}", outcome.description());
        Ok(outcome)
    }

    fn read_confirmation(&mut self, entry: &Entry, expected: &str) -> Result<String, Failure> {
        if !entry.waiting() {
            return Err(super::STALE);
        }
        show_review(&mut self.output, &entry.review).map_err(|_| NO_CONSOLE)?;
        writeln!(
            self.output,
            "Type {expected} here, then press F8 to post these exact bytes. Press Esc to cancel."
        )
        .map_err(|_| NO_CONSOLE)?;
        self.output.flush().map_err(|_| NO_CONSOLE)?;
        let mut answer = String::new();
        while entry.waiting() {
            // SAFETY: the owned console input handle and one output record remain live during these calls.
            let handle = self.input.as_raw_handle();
            match unsafe { WaitForSingleObject(handle, 100) } {
                WAIT_TIMEOUT => continue,
                WAIT_OBJECT_0 => (),
                _ => return Err(NO_CONSOLE),
            }
            let mut record = INPUT_RECORD::default();
            let mut count = 0;
            if unsafe { ReadConsoleInputW(handle, &mut record, 1, &mut count) } == 0 {
                return Err(NO_CONSOLE);
            }
            if count != 1 || record.EventType != KEY_EVENT as u16 {
                continue;
            }
            // SAFETY: EventType identifies the initialized union field. The console is
            // rechecked for every key, including the separate F8 confirmation.
            let key = unsafe { record.Event.KeyEvent };
            if unsafe { GetConsoleWindow() != GetForegroundWindow() } {
                answer.clear();
                continue;
            }
            if key.bKeyDown == 0 {
                continue;
            }
            if key.wVirtualScanCode == 0 || key.wRepeatCount != 1 {
                answer.clear();
                continue;
            }
            // Pasted text can contain a newline. Posting additionally requires a
            // non-text function key, after the locally generated review challenge.
            if key.wVirtualKeyCode == VK_F8 && key.dwControlKeyState & ALT_CTRL_SHIFT == 0 {
                if !foreground_console() {
                    return Err(NO_CONSOLE);
                }
                return Ok(answer);
            }
            let ch = unsafe { key.uChar.UnicodeChar };
            match ch {
                27 => return Err("feedback_cancelled"),
                8 => {
                    if answer.pop().is_some() {
                        write!(self.output, "\x08 \x08").map_err(|_| NO_CONSOLE)?;
                    }
                }
                32..=126 if answer.len() < expected.len() => {
                    answer.push(ch as u8 as char);
                    write!(self.output, "{}", ch as u8 as char).map_err(|_| NO_CONSOLE)?;
                    self.output.flush().map_err(|_| NO_CONSOLE)?;
                }
                _ => answer.clear(),
            }
        }
        Err(super::STALE)
    }
}
