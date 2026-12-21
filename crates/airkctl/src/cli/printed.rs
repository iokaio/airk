// SPDX-License-Identifier: Apache-2.0
//! The commands that AIRK prints for a person to run again.
//!
//! Every printed command that holds a value of the user is built here, so one
//! place knows how each shell quotes a word and which words PowerShell changes
//! on their way to a program. A command that would arrive changed is not
//! printed: [`unrepeatable`] gives the reason and the complete request.
//!
//! A command that holds only fixed words, placeholders such as `<folder>` and
//! stable IDs needs no quoting and is written where it is used.
use crate::contract::literal::{Style, hidden};
use serde_json::Value;
#[cfg(not(windows))]
use serde_json::json;
use std::{
    ffi::{OsStr, OsString},
    fmt::Write,
};

#[cfg(test)]
pub(super) mod tests;

/// `words` as one part of a command line, or why no part can carry them.
pub(super) fn line(words: &[OsString], shell: Shell) -> Result<String, &'static str> {
    let words: Result<Vec<String>, _> = words.iter().map(|word| carried(word, shell)).collect();
    Ok(words?.join(" "))
}

/// The whole `airk` command with these arguments, or why none can carry them.
pub(super) fn command(arguments: &[OsString], shell: Shell) -> Result<String, &'static str> {
    Ok(format!("{} {}", super::CLI_NAME, line(arguments, shell)?))
}

/// What stands in the place of a command that cannot be printed. `request` is
/// the complete request as JSON without hidden characters.
pub(super) fn unrepeatable(reason: &str, request: &str) -> String {
    format!("no command can replay this request ({reason}); the complete request is {request}")
}

/// The words of one option. A value that begins with `-` is joined to its
/// name, so the parser never reads it as an option.
pub(super) fn option(name: &str, value: impl AsRef<OsStr>) -> Vec<OsString> {
    let value = value.as_ref();
    if value.as_encoded_bytes().starts_with(b"-") {
        let mut word = OsString::from(name);
        word.push("=");
        word.push(value);
        vec![word]
    } else {
        vec![name.into(), value.to_owned()]
    }
}

/// The options `named` with these values as part of a command, or the values
/// and the reason that no command can carry them.
pub(super) fn options(named: &[(&str, &str)], shell: Shell, style: Style) -> String {
    let words: Vec<OsString> = named
        .iter()
        .flat_map(|(name, value)| option(name, value))
        .collect();
    match line(&words, shell) {
        Ok(words) => style.exact(&words),
        Err(reason) => {
            let request: serde_json::Map<String, Value> = named
                .iter()
                .map(|(name, value)| (name.trim_start_matches('-').into(), (*value).into()))
                .collect();
            let request = visible_json(&Value::Object(request).to_string());
            unrepeatable(reason, &style.exact(&request))
        }
    }
}

/// The command of the next page: the one that ran, with its page token
/// replaced.
pub(super) fn next_page(arguments: &[OsString], token: &str, shell: Shell) -> String {
    let mut words = Vec::new();
    let mut rest = arguments.iter();
    let mut trailing = Vec::new();
    while let Some(argument) = rest.next() {
        match argument.to_str() {
            Some("--") => {
                trailing.push(argument.clone());
                trailing.extend(rest.by_ref().cloned());
            }
            // A refreshed first page continues the snapshot it read.
            Some("--refresh") => {}
            Some("--continue") => {
                rest.next();
            }
            Some(given) if given.starts_with("--continue=") => {}
            _ => words.push(argument.clone()),
        }
    }
    words.extend(option("--continue", token));
    words.append(&mut trailing);
    command(&words, shell).unwrap_or_else(|reason| {
        let words: Vec<String> = words.iter().map(|word| exact_json(word)).collect();
        unrepeatable(reason, &format!("{{\"arguments\":[{}]}}", words.join(",")))
    })
}

/// The JSON object `request` without hidden characters, and with one more
/// member whose value may not be text.
pub(super) fn with_member(request: &Value, member: Option<(&str, &OsStr)>) -> String {
    let mut out = visible_json(&request.to_string());
    if let Some((name, value)) = member {
        out.pop();
        let comma = if out.ends_with('{') { "" } else { "," };
        let _ = write!(out, "{comma}{}:{}}}", Value::from(name), exact_json(value));
    }
    out
}

/// Why no command is printed for an argument that is not Unicode.
const NOT_UNICODE: &str =
    "one of its arguments is not valid Unicode; \\uXXXX in the request is one UTF-16 unit of it";

/// One argument as `shell` passes it on unchanged, or why it cannot.
fn carried(argument: &OsStr, shell: Shell) -> Result<String, &'static str> {
    let Some(text) = argument.to_str() else {
        // An argument of a POSIX system is bytes, and its shells can write each.
        #[cfg(unix)]
        if shell == Shell::Posix {
            return Ok(posix_escaped(std::os::unix::ffi::OsStrExt::as_bytes(
                argument,
            )));
        }
        return Err(NOT_UNICODE);
    };
    if shell == Shell::PowerShell && !powershell_passes(text) {
        return Err(POWERSHELL_CHANGES);
    }
    Ok(word(text, shell))
}

/// The JSON of one argument, from which its exact value can be read back. On
/// Windows an unpaired UTF-16 unit is its `\uXXXX` escape, and a literal
/// backslash is `\\`. Elsewhere an argument that is not text is an object with
/// its shell word.
fn exact_json(argument: &OsStr) -> String {
    if let Some(text) = argument.to_str() {
        return visible_json(&Value::from(text).to_string());
    }
    #[cfg(windows)]
    return units_json(std::os::windows::ffi::OsStrExt::encode_wide(argument));
    #[cfg(not(windows))]
    return visible_json(
        &json!({"shell_word": posix_escaped(argument.as_encoded_bytes())}).to_string(),
    );
}

/// A JSON string of UTF-16 units that may be unpaired.
#[cfg(windows)]
fn units_json(units: impl Iterator<Item = u16>) -> String {
    let mut out = String::from("\"");
    for unit in char::decode_utf16(units) {
        match unit {
            Ok(character) => {
                let json = visible_json(&Value::from(character.to_string()).to_string());
                out.push_str(&json[1..json.len() - 1]);
            }
            Err(unpaired) => {
                let _ = write!(out, "\\u{:04x}", unpaired.unpaired_surrogate());
            }
        }
    }
    out.push('"');
    out
}

/// The shell whose quoting a printed command uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shell {
    PowerShell,
    Posix,
}

impl Shell {
    /// PowerShell on Windows and a POSIX shell elsewhere.
    pub(super) fn host() -> Self {
        if cfg!(windows) {
            Self::PowerShell
        } else {
            Self::Posix
        }
    }
}

/// Quote one word without hidden characters for `shell`.
fn shell_word(word: &str, shell: Shell) -> String {
    // PowerShell cuts a bare `-name.value` in two at its dot.
    let cut = shell == Shell::PowerShell && word.starts_with('-') && !word.starts_with("--");
    let plain = !word.is_empty()
        && !cut
        && word.chars().all(|character| {
            character.is_alphanumeric() || matches!(character, '-' | '_' | '.' | '/' | ':' | '=')
        });
    if plain {
        return word.to_owned();
    }
    let mut out = String::from("'");
    for character in word.chars() {
        match (shell, character) {
            // PowerShell ends the string at a typographic single quote too,
            // and takes each of them doubled as itself.
            (Shell::PowerShell, '\'' | '\u{2018}'..='\u{201B}') => {
                out.extend([character, character]);
            }
            (Shell::Posix, '\'') => out.push_str(r"'\''"),
            _ => out.push(character),
        }
    }
    out.push('\'');
    out
}

/// Why a PowerShell command is not printed for some arguments.
const POWERSHELL_CHANGES: &str = "PowerShell may change an argument that is empty, contains a double quote, or contains whitespace and ends with a backslash before the program receives it";

/// Whether every PowerShell version and argument-passing mode hands `word` to
/// a native program unchanged. Windows PowerShell 5.1 and PowerShell 7 in
/// Legacy mode drop an empty argument, strip an embedded ASCII double quote,
/// and wrap an argument with whitespace in quotes without doubling a final
/// backslash, which then escapes the closing quote.
fn powershell_passes(word: &str) -> bool {
    !word.is_empty()
        && !word.contains('"')
        && !(word.ends_with('\\') && word.chars().any(char::is_whitespace))
}

/// One argument as `shell` reads it back unchanged, in the quoting of
/// [`shell_word`]. A hidden character is written as a visible escape.
pub(super) fn word(word: &str, shell: Shell) -> String {
    if !word.chars().any(hidden) {
        return shell_word(word, shell);
    }
    match shell {
        Shell::PowerShell => powershell_escaped(word),
        Shell::Posix => posix_escaped(word.as_bytes()),
    }
}

/// A double-quoted PowerShell string with backtick escapes, and `$([char]…)`
/// for hidden characters.
fn powershell_escaped(word: &str) -> String {
    let mut out = String::from("\"");
    for character in word.chars() {
        match character {
            '`' | '"' | '$' | '\u{201C}' | '\u{201D}' | '\u{201E}' => {
                out.push('`');
                out.push(character);
            }
            character if hidden(character) => {
                let code = u32::from(character);
                if code <= 0xFFFF {
                    let _ = write!(out, "$([char]0x{code:04x})");
                } else {
                    let _ = write!(out, "$([char]::ConvertFromUtf32(0x{code:x}))");
                }
            }
            character => out.push(character),
        }
    }
    out.push('"');
    out
}

/// `$'…'` for bash and zsh. The bytes of a hidden character and those that are
/// no text are written as `\xHH`: `\uHHHH` needs a UTF-8 locale, and bash 3.2
/// does not know it.
fn posix_escaped(word: &[u8]) -> String {
    let mut out = String::from("$'");
    let escape = |out: &mut String, bytes: &[u8]| {
        for byte in bytes {
            let _ = write!(out, "\\x{byte:02x}");
        }
    };
    for chunk in word.utf8_chunks() {
        for character in chunk.valid().chars() {
            match character {
                '\\' => out.push_str("\\\\"),
                '\'' => out.push_str("\\'"),
                character if hidden(character) => {
                    escape(&mut out, character.encode_utf8(&mut [0; 4]).as_bytes());
                }
                character => out.push(character),
            }
        }
        escape(&mut out, chunk.invalid());
    }
    out.push('\'');
    out
}

/// Compact JSON with every hidden character written as a JSON `\u` escape,
/// so it stays valid JSON and shows what it holds.
pub(super) fn visible_json(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for character in json.chars() {
        if hidden(character) {
            let mut units = [0u16; 2];
            for unit in character.encode_utf16(&mut units) {
                let _ = write!(out, "\\u{unit:04x}");
            }
        } else {
            out.push(character);
        }
    }
    out
}
