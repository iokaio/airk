// SPDX-License-Identifier: Apache-2.0
//! Decode the terminal protocol without treating pasted text as keyboard actions.
use super::Input;

#[derive(Default)]
pub(super) struct Keys {
    escape: Vec<u8>,
    utf8: Vec<u8>,
    pasted: bool,
}

impl Keys {
    pub(super) fn expire_escape(&mut self) -> Option<Input> {
        if self.escape == b"\x1b" {
            self.escape.clear();
            return (!self.pasted).then_some(Input::Clear);
        }
        None
    }

    pub(super) fn push(&mut self, byte: u8) -> Option<Input> {
        if byte == b'\x1b' {
            self.utf8.clear();
            self.escape.clear();
            self.escape.push(byte);
            return None;
        }
        if !self.escape.is_empty() {
            return self.sequence(byte);
        }
        if byte.is_ascii() {
            self.utf8.clear();
            return Some(match byte {
                b'\r' | b'\n' if self.pasted => Input::Newline,
                b'\r' => Input::Enter,
                b'\n' => Input::Newline,
                3 if !self.pasted => Input::Stop,
                8 | 127 if !self.pasted => Input::Backspace,
                b' '..=b'~' => Input::Character(char::from(byte)),
                _ => return None,
            });
        }
        self.utf8.push(byte);
        match std::str::from_utf8(&self.utf8) {
            Ok(text) => {
                let character = text.chars().next().expect("non-empty UTF-8 input");
                self.utf8.clear();
                (!character.is_control()).then_some(Input::Character(character))
            }
            Err(error) => {
                if error.error_len().is_some() {
                    self.utf8.clear();
                }
                None
            }
        }
    }

    fn sequence(&mut self, byte: u8) -> Option<Input> {
        self.escape.push(byte);
        let prefix = self.escape.get(1);
        if matches!(prefix, Some(b'[' | b'O'))
            && (self.escape.len() == 2
                || self.escape == b"\x1b[["
                || (self.escape.len() < 32 && !(0x40..=0x7e).contains(&byte)))
        {
            return None;
        }
        let key = match self.escape.as_slice() {
            b"\x1b[200~" => {
                self.pasted = true;
                None
            }
            b"\x1b[201~" => {
                self.pasted = false;
                None
            }
            _ if self.pasted => None,
            b"\x1bOP" | b"\x1b[11~" | b"\x1b[[A" => Some(Input::Commands),
            b"\x1bOQ" | b"\x1b[12~" | b"\x1b[[B" => Some(Input::Command),
            b"\x1bOR" | b"\x1b[13~" | b"\x1b[[C" => Some(Input::Full),
            b"\x1b[15~" | b"\x1b[[E" => Some(Input::Preview),
            b"\x1b[17~" => Some(Input::Send),
            b"\x1b[19~" => Some(Input::Stop),
            b"\x1b[21~" => Some(Input::Quit),
            b"\x1b[A" | b"\x1bOA" => Some(Input::Up),
            b"\x1b[B" | b"\x1bOB" => Some(Input::Down),
            b"\x1b[5~" => Some(Input::PageUp),
            b"\x1b[6~" => Some(Input::PageDown),
            b"\x1b[H" | b"\x1bOH" | b"\x1b[1~" => Some(Input::Top),
            b"\x1b[F" | b"\x1bOF" | b"\x1b[4~" => Some(Input::Bottom),
            b"\x1b[13;2u" | b"\x1b[27;2;13~" => Some(Input::Newline),
            _ => None,
        };
        self.escape.clear();
        key
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_terminal_keys_decode_fragmented_input_and_suppress_paste_actions() {
        let mut keys = Keys::default();
        let mut input = |bytes: &[u8]| {
            bytes
                .iter()
                .filter_map(|&byte| keys.push(byte))
                .collect::<Vec<_>>()
        };
        assert_eq!(input(b"\x1bO"), []);
        assert_eq!(
            input(b"Q\x1b[17~\r\n"),
            [Input::Command, Input::Send, Input::Enter, Input::Newline]
        );
        assert_eq!(
            input(b"\x1b[A\x1bOB\x1bOR"),
            [Input::Up, Input::Down, Input::Full]
        );
        assert_eq!(
            input(b"\x1b[200~\x1bOQ\x1b[17~\x1b[A\x1bOR\r\x03"),
            [Input::Newline]
        );
        assert_eq!(input("é".as_bytes()), [Input::Character('é')]);
        assert_eq!(
            input(b"\x1b[201~\x1b[19~\x1b[21~"),
            [Input::Stop, Input::Quit]
        );
        assert_eq!(keys.push(b'\x1b'), None);
        assert_eq!(keys.expire_escape(), Some(Input::Clear));
        assert_eq!(keys.expire_escape(), None);
    }
}
