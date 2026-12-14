// SPDX-License-Identifier: Apache-2.0
//! Decode the terminal protocol without treating pasted text as keyboard actions.
use super::Input;

#[derive(Default)]
pub(super) struct Keys {
    escape: Vec<u8>,
    discard_escape_action: bool,
    utf8: Vec<u8>,
    paste: Option<Paste>,
    osc: Option<Vec<u8>>,
    pub(super) background: Option<super::Theme>,
}

const END: &[u8] = b"\x1b[201~";

#[derive(Default)]
struct Paste {
    bytes: Vec<u8>,
    matched: usize,
    ended: bool,
    limited: bool,
}

impl Paste {
    fn push(&mut self, byte: u8) {
        self.ended = false;
        if self.bytes.len() < super::super::INPUT_LIMIT + END.len() {
            self.bytes.push(byte);
        } else {
            self.limited = true;
        }
        self.matched = if byte == END[self.matched] {
            self.matched + 1
        } else {
            usize::from(byte == END[0])
        };
        if self.matched == END.len() {
            self.ended = true;
            self.matched = 0;
        }
    }

    fn finish(mut self) -> Input {
        if !self.limited {
            self.bytes.truncate(self.bytes.len() - END.len());
        }
        self.bytes.truncate(super::super::INPUT_LIMIT);
        let mut text = String::from_utf8_lossy(&self.bytes).into_owned();
        if text.len() > super::super::INPUT_LIMIT {
            text.truncate(text.floor_char_boundary(super::super::INPUT_LIMIT));
            self.limited = true;
        }
        Input::Paste {
            text,
            limited: self.limited,
        }
    }
}

/// A POSIX tty reports a byte stream without physical-key provenance. After a paste,
/// only a fresh, displayed challenge restores action keys. Unlocking never dispatches.
pub(super) struct PasteReview {
    pub(super) prompt: String,
    code: String,
    entry: String,
}
impl PasteReview {
    pub(super) fn new(code: String, limited: bool) -> Self {
        let label = if limited {
            "Paste limited"
        } else {
            "Pasted text"
        };
        let prompt = format!("{label} · Type {code} and Enter to resume keyboard actions");
        Self {
            prompt,
            code,
            entry: String::new(),
        }
    }
    pub(super) fn accept(&mut self, key: Input) -> bool {
        match key {
            Input::Character(ch)
                if ch.is_ascii_hexdigit() && self.entry.len() < self.code.len() =>
            {
                self.entry.push(ch)
            }
            Input::Backspace => {
                self.entry.pop();
            }
            Input::Enter => {
                let ok = self.entry == self.code;
                self.entry.clear();
                return ok;
            }
            _ => self.entry.clear(),
        }
        false
    }
}

impl Keys {
    pub(super) fn finish_recovery(&mut self) {
        // The final byte of an offline function key may arrive after re-admission.
        self.discard_escape_action = !self.escape.is_empty();
    }

    pub(super) fn expire_escape(&mut self) -> Option<Input> {
        self.osc = None; // An unterminated device reply must not capture later typing after idle.
        if self.paste.as_ref().is_some_and(|paste| paste.ended) {
            return self.paste.take().map(Paste::finish);
        }
        if self.escape == b"\x1b" {
            self.escape.clear();
            return (!std::mem::take(&mut self.discard_escape_action)).then_some(Input::Clear);
        }
        None
    }

    pub(super) fn push(&mut self, byte: u8) -> Option<Input> {
        if let Some(paste) = &mut self.paste {
            paste.push(byte);
            return None;
        }
        if let Some(payload) = &mut self.osc {
            let terminated = byte == 7 || (byte == b'\\' && payload.last() == Some(&27));
            if terminated {
                if payload.last() == Some(&27) {
                    payload.pop();
                }
                self.background = super::Theme::osc(payload);
                self.osc = None;
            } else if payload.len() < 48 {
                payload.push(byte);
            } else if byte == 27 {
                // Track ST even after an oversized reply, without retaining arbitrary text.
                payload[47] = 27;
            } else {
                payload[47] = 0;
            }
            return None;
        }
        if self.escape == b"\x1b" && byte == b']' {
            self.escape.clear();
            self.osc = Some(Vec::new());
            return None;
        }
        if byte == b'\x1b' {
            self.discard_escape_action = false;
            self.utf8.clear();
            self.escape.clear();
            self.escape.push(byte);
            return None;
        }
        if !self.escape.is_empty() {
            let action = self.sequence(byte);
            return if self.discard_escape_action {
                None
            } else {
                action
            };
        }
        if byte.is_ascii() {
            self.utf8.clear();
            return Some(match byte {
                b'\r' => Input::Enter,
                b'\n' => Input::Newline,
                3 => Input::Interrupt,
                17 => Input::Quit,
                8 | 127 => Input::Backspace,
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
                self.paste = Some(Paste::default());
                None
            }
            b"\x1bOP" | b"\x1b[11~" | b"\x1b[[A" => Some(Input::Commands),
            b"\x1bOQ" | b"\x1b[12~" | b"\x1b[[B" => Some(Input::Command),
            b"\x1bOR" | b"\x1b[13~" | b"\x1b[[C" => Some(Input::Full),
            b"\x1bOS" | b"\x1b[14~" | b"\x1b[[D" => Some(Input::AddFolder),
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
    fn workbench_console_paste_size_and_fresh_keyboard_review() {
        let mut keys = Keys::default();
        for &b in b"\x1b[200~" {
            assert_eq!(keys.push(b), None);
        }
        for _ in 0..super::super::super::INPUT_LIMIT + 20 {
            assert_eq!(keys.push(b'x'), None);
        }
        assert_eq!(keys.expire_escape(), None);
        for &b in END {
            assert_eq!(keys.push(b), None);
        }
        assert!(
            matches!(keys.expire_escape(),Some(Input::Paste{text,limited:true}) if text.len()==super::super::super::INPUT_LIMIT)
        );
        let mut gate = PasteReview::new("12ab34cd".into(), true);
        assert!(gate.prompt.starts_with("Paste limited"));
        for key in [Input::Command, Input::Send, Input::Stop, Input::Enter] {
            assert!(!gate.accept(key));
        }
        for ch in "12ab34cd".chars() {
            assert!(!gate.accept(Input::Character(ch)));
        }
        assert!(gate.accept(Input::Enter));
    }

    #[test]
    fn osc_reply_is_not_keyboard_input_and_does_not_escape_bracketed_paste() {
        use super::super::Theme;
        let mut keys = Keys::default();
        for end in [b"\x07".as_slice(), b"\x1b\\"] {
            let input: Vec<_> = [b"a\x1b]11;rgb:f/fff/ff".as_slice(), end, b"b"]
                .concat()
                .into_iter()
                .filter_map(|byte| keys.push(byte))
                .collect();
            assert_eq!(input, [Input::Character('a'), Input::Character('b')]);
            assert_eq!(keys.background.take(), Some(Theme::Light));
        }
        for &byte in b"\x1b[200~\x1b]11;rgb:f/f/f\x07\x1b[201~" {
            assert!(keys.push(byte).is_none());
        }
        assert!(matches!(keys.expire_escape(), Some(Input::Paste { .. })));
        assert!(keys.background.is_none());
    }

    #[test]
    fn recovery_boundary_keeps_unicode_and_suppresses_an_incomplete_action() {
        let mut keys = Keys::default();
        for byte in b"\x1b[12" {
            assert!(keys.push(*byte).is_none());
        }
        keys.finish_recovery();
        assert!(keys.push(b'~').is_none());
        assert_eq!(
            b"\x1bOQ"
                .iter()
                .filter_map(|b| keys.push(*b))
                .collect::<Vec<_>>(),
            [Input::Command]
        );
        assert!(keys.push(0x1b).is_none());
        keys.finish_recovery();
        assert!(keys.expire_escape().is_none());
        assert!(keys.push(0xc3).is_none());
        keys.finish_recovery();
        assert_eq!(keys.push(0xa9), Some(Input::Character('é')));
    }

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
        assert_eq!(input("é".as_bytes()), [Input::Character('é')]);
        assert_eq!(input(b"\x1b[19~\x1b[21~"), [Input::Stop, Input::Quit]);
        assert_eq!(
            input(b"\x1bOS\x1b[14~\x1b[[D"),
            [Input::AddFolder, Input::AddFolder, Input::AddFolder]
        );
        assert!(input(b"\x1b[200~").is_empty());
        let text = "draft é\r\u{1b}OQ";
        assert!(input(text.as_bytes()).is_empty());
        assert!(input(END).is_empty());
        assert!(input(b"more text").is_empty());
        assert!(input(END).is_empty());
        assert!(
            matches!(keys.expire_escape(),Some(Input::Paste {text:literal,limited:false})
            if literal == format!("{text}{}more text",String::from_utf8_lossy(END)))
        );
        assert_eq!(keys.push(b'\x1b'), None);
        assert_eq!(keys.expire_escape(), Some(Input::Clear));
        assert_eq!(keys.expire_escape(), None);
    }
}
