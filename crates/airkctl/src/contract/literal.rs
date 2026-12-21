// SPDX-License-Identifier: Apache-2.0
//! Names and commands shown to a person exactly as they are. Every printed
//! page uses these rules, so a name cannot hide a character, steer a terminal
//! or become Markdown.
use std::{borrow::Cow, fmt::Write};

/// The two forms of a page for people.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Text,
    Markdown,
}

impl Style {
    /// Text that already shows every character, such as a command: in a code
    /// span for Markdown.
    pub fn exact(self, text: &str) -> String {
        match self {
            Self::Text => text.to_owned(),
            Self::Markdown => code(text),
        }
    }

    /// A name, path or heading of a source: literal, and in a code span for
    /// Markdown.
    pub fn name(self, text: &str) -> String {
        self.exact(&literal(text))
    }
}

/// The value as printed: bare when it holds no hidden character, no `\` or
/// `"`, and no surrounding whitespace; otherwise quoted.
pub fn literal(text: &str) -> String {
    let bare = !text.is_empty()
        && text.trim() == text
        && !text
            .chars()
            .any(|character| hidden(character) || character == '\\' || character == '"');
    if bare { text.to_owned() } else { quoted(text) }
}

/// The value in double quotes, with `\\`, `\"` and `\u{…}` for every hidden
/// character, so an escape can never be mistaken for a literal backslash.
pub fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for character in text.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            character if hidden(character) => {
                let _ = write!(out, "\\u{{{:x}}}", u32::from(character));
            }
            character => out.push(character),
        }
    }
    out.push('"');
    out
}

/// A sentence that may name something of the user, such as the message of an
/// error. Every hidden character is `\u{…}`, so it stays one line. Nothing else
/// changes: a value that must be told apart from an escape needs [`literal`].
pub fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        if hidden(character) {
            let _ = write!(out, "\\u{{{:x}}}", u32::from(character));
        } else {
            out.push(character);
        }
    }
    out
}

/// A finished page, or written text of a source, as a person gets it. Every
/// page of the program passes here once, so nothing that a source, a name or a
/// message holds can steer the terminal. Line feeds and tabs stay. So do the
/// joiners and variation selectors, because ordinary text of many languages
/// needs them and they change nothing around it. Every other hidden character
/// is `\u{…}`. A name that must stay on one line needs [`literal`] before.
pub fn printable(text: &str) -> Cow<'_, str> {
    let steers = |character: char| {
        hidden(character)
            && !matches!(
                character,
                '\n' | '\t' | '\u{200C}' | '\u{200D}' | '\u{FE00}'..='\u{FE0F}'
            )
    };
    if !text.contains(steers) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 16);
    for character in text.chars() {
        if steers(character) {
            let _ = write!(out, "\\u{{{:x}}}", u32::from(character));
        } else {
            out.push(character);
        }
    }
    Cow::Owned(out)
}

/// A CommonMark code span that shows `text` exactly: the fence is longer than
/// any backtick run inside, and a value that starts or ends with a space or
/// backtick gets one padding space on each side, which CommonMark removes.
pub fn code(text: &str) -> String {
    let longest = text
        .split(|character| character != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    let edge = |character: char| character == ' ' || character == '`';
    let pad = text.chars().any(|character| character != ' ')
        && (text.starts_with(edge) || text.ends_with(edge));
    if pad {
        format!("{fence} {text} {fence}")
    } else {
        format!("{fence}{text}{fence}")
    }
}

/// A character that is invisible or changes how text around it displays:
/// controls, line and paragraph separators, Unicode format characters
/// (general category Cf, which includes the directional controls) and the
/// other default-ignorable characters.
pub fn hidden(character: char) -> bool {
    character.is_control()
        || matches!(
            u32::from(character),
            0x00AD
                | 0x034F
                | 0x0600..=0x0605
                | 0x061C
                | 0x06DD
                | 0x070F
                | 0x0890..=0x0891
                | 0x08E2
                | 0x115F..=0x1160
                | 0x17B4..=0x17B5
                | 0x180B..=0x180F
                | 0x200B..=0x200F
                | 0x2028..=0x202E
                | 0x2060..=0x206F
                | 0x3164
                | 0xFE00..=0xFE0F
                | 0xFEFF
                | 0xFFA0
                | 0xFFF0..=0xFFFB
                | 0x110BD
                | 0x110CD
                | 0x13430..=0x1343F
                | 0x1BCA0..=0x1BCA3
                | 0x1D173..=0x1D17A
                | 0xE0000..=0xE0FFF
        )
}
