// SPDX-License-Identifier: Apache-2.0
//! Refuse ambiguous audience metadata before a case exposes a document.
#![cfg_attr(not(test), expect(dead_code, reason = "Phase 6C adopts this parser"))]

use std::collections::BTreeSet;

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_DEPTH: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Audience {
    Public,
    Refuse,
}

#[derive(Clone, Copy)]
enum Format {
    Yaml,
    Toml,
}

enum Header<'a> {
    Absent,
    Body(Format, &'a str),
    Refuse,
}

fn delimiter(line: &str) -> Option<Format> {
    match line.trim_end_matches([' ', '\t', '\r', '\n']) {
        "---" => Some(Format::Yaml),
        "+++" => Some(Format::Toml),
        _ => None,
    }
}

fn header(document: &str) -> Header<'_> {
    let document = document.strip_prefix('\u{feff}').unwrap_or(document);
    if document.starts_with('\u{feff}') {
        return Header::Refuse;
    }
    let mut end = document.len().min(MAX_HEADER_BYTES);
    while !document.is_char_boundary(end) {
        end -= 1;
    }
    let prefix = &document[..end];
    let mut lines = prefix.split_inclusive('\n');
    let Some(first) = lines.next() else {
        return Header::Absent;
    };
    let Some(format) = delimiter(first) else {
        // Indented or delayed openers can be interpreted as front matter by other readers.
        let candidate = prefix.trim_start();
        if delimiter(candidate.lines().next().unwrap_or("")).is_some()
            || ["---", "+++"].iter().any(|marker| {
                candidate
                    .strip_prefix(marker)
                    .is_some_and(|tail| tail.trim_start_matches([' ', '\t']).starts_with('#'))
            })
            || (candidate.is_empty() && end < document.len())
        {
            return Header::Refuse;
        }
        return Header::Absent;
    };
    let start = first.len();
    let mut at = start;
    for line in lines {
        let complete = line.ends_with('\n') || end == document.len();
        if !complete {
            break;
        }
        let close = line.trim_end_matches([' ', '\t', '\r', '\n']);
        if match format {
            Format::Yaml => matches!(close, "---" | "..."),
            Format::Toml => close == "+++",
        } {
            return Header::Body(format, &prefix[start..at]);
        }
        at += line.len();
    }
    Header::Refuse
}

/// No front matter is public. A present header must give one exact, top-level public audience
/// and no other audience mention. Comments are opaque. Unsupported syntax refuses the document.
pub(super) fn audience(document: &str) -> Audience {
    let public = match header(document) {
        Header::Absent => true,
        Header::Body(Format::Yaml, text) => yaml_public(text),
        Header::Body(Format::Toml, text) => toml_public(text),
        Header::Refuse => false,
    };
    if public {
        Audience::Public
    } else {
        Audience::Refuse
    }
}

fn mentions_audience(text: &str) -> bool {
    text.split(|ch: char| !ch.is_alphanumeric())
        .any(|word| word.eq_ignore_ascii_case("audience"))
}

struct Cursor<'a> {
    rest: &'a str,
}

#[derive(Clone, Copy)]
struct Scalar<'a> {
    text: &'a str,
    quoted: bool,
}

impl<'a> Cursor<'a> {
    fn skip_space(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\t', '\r', '\n']);
        while let Some(comment) = self.rest.strip_prefix('#') {
            self.rest = comment.split_once('\n').map_or("", |(_, after)| after);
            self.rest = self.rest.trim_start_matches([' ', '\t', '\r', '\n']);
        }
    }

    fn take(&mut self, ch: char) -> bool {
        if let Some(after) = self.rest.strip_prefix(ch) {
            self.rest = after;
            true
        } else {
            false
        }
    }

    fn scalar(&mut self) -> Option<Scalar<'a>> {
        let first = self.rest.chars().next()?;
        let (text, after) = if matches!(first, '"' | '\'') {
            let (text, after) = self.rest[1..].split_once(first)?;
            if text.chars().any(|ch| ch == '\\' || ch.is_control()) || after.starts_with(first) {
                return None;
            }
            (text, after)
        } else {
            let width = self
                .rest
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || b"_.-/".contains(b))
                .count();
            if width == 0 {
                return None;
            }
            self.rest.split_at(width)
        };
        // A # touching the scalar is not the start of a YAML comment.
        if after.starts_with('#') {
            return None;
        }
        self.rest = after;
        Some(Scalar {
            text,
            quoted: matches!(first, '"' | '\''),
        })
    }
}

fn yaml_entry<'a>(
    cursor: &mut Cursor<'a>,
    keys: &mut BTreeSet<&'a str>,
    public: &mut bool,
    depth: usize,
    flow: bool,
) -> Option<()> {
    let key = cursor.scalar()?;
    if key.text.is_empty() || !key.text.is_ascii() || !keys.insert(key.text) {
        return None;
    }
    cursor.rest = cursor.rest.trim_start_matches([' ', '\t']);
    if !cursor.take(':')
        || cursor.rest.starts_with('#')
        || !(flow && key.quoted || cursor.rest.starts_with([' ', '\t', '\r', '\n']))
    {
        return None;
    }
    cursor.skip_space();
    if mentions_audience(key.text) {
        if depth != 0 || key.text != "audience" || *public || cursor.scalar()?.text != "public" {
            return None;
        }
        *public = true;
    } else {
        yaml_value(cursor, depth + 1)?;
    }
    Some(())
}

fn yaml_value(cursor: &mut Cursor<'_>, depth: usize) -> Option<()> {
    if depth > MAX_DEPTH {
        return None;
    }
    let parsed = if cursor.take('{') {
        yaml_mapping(cursor, depth).map(|_| ())
    } else if cursor.take('[') {
        if cursor.rest.starts_with('#') {
            return None;
        }
        cursor.skip_space();
        if cursor.take(']') {
            return (!cursor.rest.starts_with('#')).then_some(());
        }
        loop {
            yaml_value(cursor, depth + 1)?;
            cursor.skip_space();
            if cursor.take(']') {
                return (!cursor.rest.starts_with('#')).then_some(());
            }
            if !cursor.take(',') || cursor.rest.starts_with('#') {
                return None;
            }
            cursor.skip_space();
        }
    } else {
        (!mentions_audience(cursor.scalar()?.text)).then_some(())
    };
    parsed?;
    (!cursor.rest.starts_with('#')).then_some(())
}

// Flow maps use the same entry rule as a block map. The only block form admitted below is
// one unindented assignment per line, optionally containing a flow value.
fn yaml_mapping(cursor: &mut Cursor<'_>, depth: usize) -> Option<bool> {
    let mut keys = BTreeSet::new();
    let mut public = false;
    if cursor.rest.starts_with('#') {
        return None;
    }
    cursor.skip_space();
    if cursor.take('}') {
        return Some(false);
    }
    loop {
        yaml_entry(cursor, &mut keys, &mut public, depth, true)?;
        cursor.skip_space();
        if cursor.take('}') {
            return Some(public);
        }
        if !cursor.take(',') {
            return None;
        }
        cursor.skip_space();
    }
}

fn yaml_public(text: &str) -> bool {
    let mut cursor = Cursor { rest: text };
    cursor.skip_space();
    if cursor.take('{') {
        let public = yaml_mapping(&mut cursor, 0);
        // A comment must be separated from the closing token too.
        if cursor.rest.starts_with('#') {
            return false;
        }
        cursor.skip_space();
        return public == Some(true) && cursor.rest.is_empty();
    }
    let mut keys = BTreeSet::new();
    let mut public = false;
    for line in text.lines() {
        let trimmed = line.trim_start_matches([' ', '\t']);
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed != line {
            return false;
        }
        let mut cursor = Cursor { rest: line };
        if yaml_entry(&mut cursor, &mut keys, &mut public, 0, false).is_none()
            || cursor.rest.starts_with('#')
        {
            return false;
        }
        cursor.skip_space();
        if !cursor.rest.is_empty() {
            return false;
        }
    }
    public
}

// Restrict the lexical envelope before invoking the TOML decoder. A depth bound protects the
// decoder, and refusing multiline or escaped text makes the direct spelling check unambiguous.
fn toml_line<'a>(line: &'a str, depth: &mut usize) -> Option<&'a str> {
    let mut quote = None;
    let mut dots = 0;
    for (i, ch) in line.char_indices() {
        match (quote, ch) {
            (Some(_), '\\') => return None,
            (Some(open), close) if open == close => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'')
                if !line[i..].starts_with("\"\"\"") && !line[i..].starts_with("'''") =>
            {
                quote = Some(ch);
            }
            (None, '"' | '\'') => return None,
            (None, '#') => return Some(&line[..i]),
            (None, '[' | '{') => {
                *depth += 1;
                if *depth > MAX_DEPTH {
                    return None;
                }
            }
            (None, ']' | '}') => *depth = depth.checked_sub(1)?,
            (None, '.') => {
                dots += 1;
                if dots > MAX_DEPTH {
                    return None;
                }
            }
            (None, _) => {}
        }
    }
    quote.is_none().then_some(line)
}

fn no_audience(value: &toml::Value) -> bool {
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            toml::Value::String(text) if mentions_audience(text) => return false,
            toml::Value::Array(values) => pending.extend(values),
            toml::Value::Table(table) => {
                for (key, value) in table {
                    if !key.is_ascii() || mentions_audience(key) {
                        return false;
                    }
                    pending.push(value);
                }
            }
            _ => {}
        }
    }
    true
}

fn toml_public(text: &str) -> bool {
    let mut depth = 0;
    let mut root = true;
    let mut witnessed = false;
    for line in text.lines() {
        let was_at_root = depth == 0;
        let Some(line) = toml_line(line, &mut depth).map(str::trim) else {
            return false;
        };
        if was_at_root && line.starts_with('[') {
            root = false;
        }
        if root
            && was_at_root
            && depth == 0
            && let Some((key, value)) = line.split_once('=')
            && matches!(key.trim(), "audience" | "\"audience\"" | "'audience'")
            && matches!(value.trim(), "\"public\"" | "'public'")
        {
            witnessed = true;
        }
    }
    if !witnessed || depth != 0 {
        return false;
    }
    let Ok(table) = text.parse::<toml::Table>() else {
        return false;
    };
    table.get("audience").and_then(toml::Value::as_str) == Some("public")
        && table.iter().all(|(key, value)| {
            key == "audience" || key.is_ascii() && !mentions_audience(key) && no_audience(value)
        })
}

#[cfg(test)]
mod tests {
    use super::{Audience::*, audience};

    #[test]
    fn audience_truth_table() {
        for (label, text, want) in [
            (
                "ordinary Markdown",
                "# Start\nA prose reference to audience.\n",
                Public,
            ),
            ("empty", "", Public),
            ("BOM before prose", "\u{feff}Title\n", Public),
            ("YAML block", "---\naudience: public\n---\n", Public),
            (
                "YAML quoted key/value and comments",
                "---\n# internal note\n\"audience\": 'public' # valid\n---\n",
                Public,
            ),
            (
                "YAML flow and BOM",
                "\u{feff}---\r\n{\"audience\":\"public\", tags: [one, two]}\r\n---\r\n",
                Public,
            ),
            (
                "YAML unrelated flow metadata",
                "---\naudience: public\nmeta: {lang: en}\n---",
                Public,
            ),
            (
                "YAML comment mention",
                "---\naudience: public # audience is a field\n---\n",
                Public,
            ),
            (
                "TOML assignment",
                "+++\naudience = \"public\"\n+++\n",
                Public,
            ),
            (
                "TOML quoted key and inline table",
                "+++\n'audience' = 'public' # note\nmeta = { lang = 'en' }\n+++\n",
                Public,
            ),
            (
                "TOML unrelated section",
                "+++\naudience = 'public'\n[meta]\nlang = 'en'\n+++",
                Public,
            ),
            ("YAML private", "---\naudience: internal\n---\n", Refuse),
            ("YAML case", "---\nAUDIENCE: public\n---\n", Refuse),
            ("YAML value case", "---\naudience: PUBLIC\n---\n", Refuse),
            (
                "YAML duplicate",
                "---\naudience: public\naudience: private\n---\n",
                Refuse,
            ),
            (
                "YAML doubled key quote",
                "---\n'au''dience': public\naudience: public\n---\n",
                Refuse,
            ),
            (
                "YAML duplicate by case",
                "---\naudience: public\nAudience: internal\n---\n",
                Refuse,
            ),
            (
                "YAML nested flow",
                "---\n{audience: public, meta: {\"Audience\": 'private'}}\n---\n",
                Refuse,
            ),
            (
                "YAML nested block",
                "---\naudience: public\nmeta:\n  audience: private\n---\n",
                Refuse,
            ),
            (
                "YAML escaped key",
                "---\n\"aud\\u0069ence\": public\n---\n",
                Refuse,
            ),
            (
                "YAML escaped value",
                "---\naudience: \"pub\\u006cic\"\n---\n",
                Refuse,
            ),
            (
                "YAML hidden mention in array",
                "---\naudience: public\nmeta: [audience]\n---\n",
                Refuse,
            ),
            (
                "YAML value with no separating space",
                "---\naudience:public\n---\n",
                Refuse,
            ),
            (
                "YAML glued comment",
                "---\naudience: public#internal\n---\n",
                Refuse,
            ),
            ("YAML alias", "---\naudience: *public\n---\n", Refuse),
            ("YAML no audience", "---\nname: sample\n---\n", Refuse),
            (
                "TOML bare string invalid",
                "+++\naudience = public\n+++\n",
                Refuse,
            ),
            (
                "TOML bare nested key",
                "+++\nmeta.audience = 'public'\n+++\n",
                Refuse,
            ),
            (
                "TOML duplicate nested key",
                "+++\naudience = 'public'\n[meta]\nAudience = 'private'\n+++\n",
                Refuse,
            ),
            (
                "TOML nested inline table",
                "+++\naudience = 'public'\nmeta = { audience = 'internal' }\n+++\n",
                Refuse,
            ),
            (
                "TOML escaped key",
                "+++\n\"aud\\u0069ence\" = 'public'\n+++\n",
                Refuse,
            ),
            (
                "TOML unverified multiline spelling",
                "+++\naudience = '''public'''\n+++\n",
                Refuse,
            ),
            ("TOML no audience", "+++\nname = 'sample'\n+++\n", Refuse),
            ("unclosed", "---\naudience: public\n", Refuse),
            ("wrong close", "+++\naudience = 'public'\n---", Refuse),
            ("indented opener", "  ---\naudience: public\n---\n", Refuse),
            ("delayed opener", "\n---\naudience: private\n---\n", Refuse),
        ] {
            assert_eq!(audience(text), want, "{label}");
        }
    }

    #[test]
    fn parser_bounds_do_not_confuse_a_partial_header_with_an_absent_one() {
        let giant = format!(
            "---\naudience: public\n# {}\n---\n",
            "x".repeat(super::MAX_HEADER_BYTES)
        );
        assert_eq!(audience(&giant), Refuse);
        let deep = format!(
            "+++\naudience = 'public'\nmeta = {}0{}\n+++",
            "[".repeat(100),
            "]".repeat(100)
        );
        assert_eq!(audience(&deep), Refuse);
        let body = format!(
            "---\naudience: public\n---\n{}",
            "x".repeat(super::MAX_HEADER_BYTES)
        );
        assert_eq!(audience(&body), Public);
    }
}
