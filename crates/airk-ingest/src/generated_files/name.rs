// SPDX-License-Identifier: Apache-2.0
//! What a file name says about who wrote the file.
use airk_core::size_exclusions::FileKind;
use std::ops::Range;

/// The longest name part after the last dot that counts as an extension.
const EXTENSION_BYTES: usize = 10;

/// Words that say nothing of what a file is about. A note that a person or a
/// notes application names after a time has no other ones.
const NO_NAMES: [&str; 7] = ["am", "pm", "utc", "gmt", "copy", "note", "notes"];

pub struct Name {
    /// The name without what changes from file to file.
    pub form: String,
    pub generated: bool,
    /// A document that is named like a generated file. It stays, and it does
    /// not count against its folder.
    pub dated_document: bool,
}

pub fn read(name: &str) -> Name {
    let (stem, extension) = split(name);
    let evidence = Evidence::of(stem);
    let second = evidence.fraction || !evidence.ids.is_empty() && !evidence.times.is_empty();
    let kind = kind(name, extension);
    let only_a_time = matches!(kind, Kind::Prose) && !evidence.names_more(stem);
    Name {
        form: format!("{}{}", evidence.form(stem), digits(&name[stem.len()..])),
        generated: second && !only_a_time && matches!(kind, Kind::Prose | Kind::Data),
        dated_document: second && matches!(kind, Kind::Document),
    }
}

/// The form of the name of a folder. An ID in it stays, because folders with
/// one name each do not repeat.
pub fn folder_form(name: &str) -> String {
    let times = times(name, &[]);
    replaced(name, times.into_iter().map(|time| time.at).collect())
}

enum Kind {
    /// Never generated: source code, project files, and formats that people and
    /// migration tools name after a time.
    Kept,
    Document,
    Prose,
    Data,
}

fn kind(name: &str, extension: &str) -> Kind {
    let extension = extension.to_ascii_lowercase();
    if name
        .get(..6)
        .is_some_and(|start| start.eq_ignore_ascii_case("readme"))
    {
        return Kind::Kept;
    }
    match extension.as_str() {
        "docm" | "dotx" | "xlsm" | "ppsx" | "epub" | "vtt" | "srt" | "html" | "htm" => {
            return Kind::Document;
        }
        "yaml" | "yml" | "xml" | "toml" | "props" | "targets" | "tex" | "sass" | "nix" => {
            return Kind::Kept;
        }
        project if project.ends_with("proj") => return Kind::Kept,
        _ => {}
    }
    match crate::file_kind::of(name) {
        FileKind::SourceCode => Kind::Kept,
        FileKind::Document => Kind::Document,
        FileKind::Other => match extension.as_str() {
            "" | "md" | "markdown" | "mdx" | "txt" | "text" | "rst" | "adoc" | "org" => Kind::Prose,
            _ => Kind::Data,
        },
    }
}

/// The name before its extension, and the extension without its dot. Digits
/// alone are no extension, because they can be a fraction of a second.
fn split(name: &str) -> (&str, &str) {
    match name.rsplit_once('.') {
        Some((stem, extension))
            if !stem.is_empty()
                && (1..=EXTENSION_BYTES).contains(&extension.len())
                && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
                && extension.bytes().any(|byte| byte.is_ascii_alphabetic()) =>
        {
            (stem, extension)
        }
        _ => (name, ""),
    }
}

struct Time {
    at: Range<usize>,
    fraction: bool,
}

struct Evidence {
    ids: Vec<Range<usize>>,
    times: Vec<Range<usize>>,
    fraction: bool,
}

impl Evidence {
    /// IDs come first: the digits of one can look like a date.
    fn of(stem: &str) -> Self {
        let ids = ids(stem);
        let times = times(stem, &ids);
        Self {
            fraction: times.iter().any(|time| time.fraction),
            times: times.into_iter().map(|time| time.at).collect(),
            ids,
        }
    }

    /// Whether the name has an ID or a word beside its times. A number alone,
    /// such as the one of a copy, is no name.
    fn names_more(&self, stem: &str) -> bool {
        let mut from = 0;
        let ends = self.times.iter().map(|time| (time.start, time.end));
        !self.ids.is_empty()
            || ends.chain([(stem.len(), stem.len())]).any(|(start, end)| {
                let between = &stem[from..start];
                from = end;
                between
                    .split(|character: char| !character.is_alphabetic())
                    .any(|word| {
                        !word.is_empty()
                            && !NO_NAMES.iter().any(|none| word.eq_ignore_ascii_case(none))
                    })
            })
    }

    fn form(&self, stem: &str) -> String {
        let mut spans: Vec<_> = self.ids.iter().chain(&self.times).cloned().collect();
        spans.sort_by_key(|span| span.start);
        replaced(stem, spans)
    }
}

/// `text` with one `#` for each of `spans`, which are ordered, and for each
/// other run of digits.
fn replaced(text: &str, spans: Vec<Range<usize>>) -> String {
    let mut form = String::with_capacity(text.len());
    let mut from = 0;
    for span in spans {
        form.push_str(&digits(&text[from..span.start]));
        form.push('#');
        from = span.end;
    }
    form.push_str(&digits(&text[from..]));
    form
}

fn digits(text: &str) -> String {
    let mut form = String::with_capacity(text.len());
    let mut before = false;
    for character in text.chars() {
        let digit = character.is_ascii_digit();
        if !digit {
            form.push(character);
        } else if !before {
            form.push('#');
        }
        before = digit;
    }
    form
}

/// UUIDs, and runs of exactly 32, 40 or 64 hexadecimal digits.
fn ids(text: &str) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let hex = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_hexdigit);
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if !hex(at) || at > 0 && hex(at - 1) {
            at += 1;
            continue;
        }
        let uuid = (0..36).all(|place| match place {
            8 | 13 | 18 | 23 => bytes.get(at + place) == Some(&b'-'),
            _ => hex(at + place),
        });
        let run = (at..).take_while(|place| hex(*place)).count();
        let length = match run {
            _ if uuid && !hex(at + 36) => 36,
            32 | 40 | 64 => run,
            _ => 0,
        };
        if length > 0 {
            found.push(at..at + length);
        }
        at += length.max(1);
    }
    found
}

/// Dates with a time to the second, such as `20260303T101500` or
/// `2026-03-03_10-15-00.123`, outside of `taken`.
fn times(text: &str, taken: &[Range<usize>]) -> Vec<Time> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if let Some(id) = taken.iter().find(|id| id.contains(&at)) {
            at = id.end;
            continue;
        }
        let first = at == 0 || !bytes[at - 1].is_ascii_digit();
        let end = taken
            .iter()
            .map(|id| id.start)
            .find(|start| *start > at)
            .unwrap_or(bytes.len());
        match time_at(&bytes[at..end]).filter(|_| first) {
            Some((length, fraction)) => {
                found.push(Time {
                    at: at..at + length,
                    fraction,
                });
                at += length;
            }
            None => at += 1,
        }
    }
    found
}

/// The length of the date and time that `bytes` begins with, with its time zone,
/// and whether it has a fraction of a second.
fn time_at(bytes: &[u8]) -> Option<(usize, bool)> {
    let mut at = 0;
    let mut number = |separators: &[u8], digits: usize| -> Option<u32> {
        if bytes.get(at).is_some_and(|byte| separators.contains(byte)) {
            at += 1;
        }
        let text = bytes.get(at..at + digits)?;
        at += digits;
        text.iter().try_fold(0, |number, byte| {
            byte.is_ascii_digit()
                .then(|| number * 10 + u32::from(byte - b'0'))
        })
    };
    let (year, month, day) = (number(b"", 4)?, number(b"-", 2)?, number(b"-", 2)?);
    let (hour, minute, second) = (number(b"-_T ", 2)?, number(b"-_:", 2)?, number(b"-_:", 2)?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        4 | 6 | 9 | 11 => 30,
        2 => 28 + u32::from(leap),
        _ => 31,
    };
    if !(1900..2100).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=days).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    let digits = |from: usize| {
        let rest = bytes.get(from..).unwrap_or_default();
        rest.iter().take_while(|byte| byte.is_ascii_digit()).count()
    };
    let joined = digits(at);
    let separated = match bytes.get(at) {
        Some(b'.' | b',') => digits(at + 1),
        _ => 0,
    };
    let (end, fraction) = match (joined, separated) {
        (10.., _) => return None,
        // One or two more digits are the number of a file.
        (1.., _) => (at + joined, joined >= 3),
        (0, 1..=9) => (at + 1 + separated, true),
        _ => (at, false),
    };
    Some((end + zone(&bytes[end..]), fraction))
}

/// The length of the time zone that `bytes` begins with: `Z`, or the distance
/// from UTC as `+0200`, `+02:00` or `+02`. Where a file name cannot have a colon,
/// `-` or `_` is in its place.
fn zone(bytes: &[u8]) -> usize {
    let ends = |at: usize| !bytes.get(at).is_some_and(u8::is_ascii_alphanumeric);
    let number = |at: usize| {
        let digits = bytes.get(at..at + 2)?;
        let digits = std::str::from_utf8(digits).ok()?;
        digits
            .parse::<u8>()
            .ok()
            .filter(|_| !digits.starts_with('+'))
    };
    match bytes.first() {
        Some(b'Z' | b'z') if ends(1) => 1,
        Some(sign @ (b'+' | b'-')) if number(1).is_some_and(|hours| hours <= 14) => {
            let minutes = 3 + usize::from(matches!(bytes.get(3), Some(b':' | b'-' | b'_')));
            if matches!(number(minutes), Some(0 | 15 | 30 | 45)) && ends(minutes + 2) {
                minutes + 2
            } else if *sign == b'+' && ends(3) {
                3
            } else {
                0
            }
        }
        _ => 0,
    }
}

#[cfg(test)]
mod tests;
