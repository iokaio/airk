// SPDX-License-Identifier: Apache-2.0
//! Bounded structured values with original spellings and unambiguous paths.

use super::{DataKey, DataValueSpan, MAX_DEPTH, Reader, Result, TextError};
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use std::{collections::BTreeSet, fmt, str};

pub(super) const MAX_VALUES: usize = 2048;
pub(super) const MAX_DATA_LINES: usize = 4096;
pub(super) const MAX_KEY: usize = 128;

impl<'s> Reader<'s, '_, '_> {
    pub(super) fn data_value(
        &mut self,
        path: &[DataKey],
        line: usize,
        text: &'s str,
    ) -> Result<()> {
        if path.len() > MAX_DEPTH || self.spans.values.len() == MAX_VALUES {
            return Err(TextError::Limit);
        }
        self.budget.charge_matches(path.len() + 1)?;
        self.spans.values.push(DataValueSpan {
            path: path.to_vec(),
            line,
            text,
        });
        Ok(())
    }

    pub(super) fn json(&mut self) -> Result<()> {
        self.json_value(&mut Vec::new())?;
        self.json_space()?;
        self.rest()
            .is_empty()
            .then_some(())
            .ok_or(TextError::Unsupported)
    }

    fn json_space(&mut self) -> Result<()> {
        while self
            .rest()
            .first()
            .is_some_and(|byte| b" \t\r\n".contains(byte))
        {
            self.skip(1)?;
        }
        Ok(())
    }

    fn json_delimiter(&mut self, byte: u8) -> Result<()> {
        self.json_space()?;
        if self.rest().first() != Some(&byte) {
            return Err(TextError::Unsupported);
        }
        self.skip(1)
    }

    fn json_string(&mut self) -> Result<&'s str> {
        let (start, line) = (self.at, self.line);
        if !self.see(b"\"") {
            return Err(TextError::Unsupported);
        }
        self.quoted(b'"', false)?;
        if self.line != line {
            return Err(TextError::Unsupported);
        }
        str::from_utf8(&self.bytes[start..self.at]).map_err(|_| TextError::Encoding)
    }

    fn json_value(&mut self, path: &mut Vec<DataKey>) -> Result<()> {
        self.budget.charge_matches(1)?;
        if path.len() == MAX_DEPTH {
            return Err(TextError::Limit);
        }
        self.json_space()?;
        let (start, line) = (self.at, self.line);
        match self.rest().first() {
            Some(b'{') => {
                self.skip(1)?;
                self.json_space()?;
                if self.see(b"}") {
                    self.skip(1)?;
                } else {
                    let mut keys = BTreeSet::new();
                    loop {
                        self.budget.charge_matches(1)?;
                        let raw = self.json_string()?;
                        let key = serde_json::from_str::<String>(raw)
                            .map_err(|_| TextError::Unsupported)?;
                        if key.len() > MAX_KEY || keys.len() == MAX_VALUES {
                            return Err(TextError::Limit);
                        }
                        if !keys.insert(key.clone()) {
                            return Err(TextError::Unsupported);
                        }
                        self.json_delimiter(b':')?;
                        path.push(DataKey::Key(key));
                        self.json_value(path)?;
                        path.pop();
                        self.json_space()?;
                        if self.see(b"}") {
                            return self.skip(1);
                        }
                        self.json_delimiter(b',')?;
                        self.json_space()?;
                    }
                }
            }
            Some(b'[') => {
                self.skip(1)?;
                self.json_space()?;
                if self.see(b"]") {
                    self.skip(1)?;
                } else {
                    let mut i = 0;
                    loop {
                        self.budget.charge_matches(1)?;
                        if i == MAX_VALUES {
                            return Err(TextError::Limit);
                        }
                        path.push(DataKey::Index(i));
                        self.json_value(path)?;
                        path.pop();
                        i += 1;
                        self.json_space()?;
                        if self.see(b"]") {
                            return self.skip(1);
                        }
                        self.json_delimiter(b',')?;
                    }
                }
            }
            Some(b'"') => {
                let raw = self.json_string()?;
                serde_json::from_str::<String>(raw).map_err(|_| TextError::Unsupported)?;
            }
            Some(b't' | b'f' | b'n' | b'-' | b'0'..=b'9') => {
                while self
                    .rest()
                    .first()
                    .is_some_and(|ch| !b",]} \t\r\n".contains(ch))
                {
                    self.skip(1)?;
                }
                let raw = &self.bytes[start..self.at];
                serde_json::from_slice::<serde_json::Value>(raw)
                    .map_err(|_| TextError::Unsupported)?;
            }
            _ => return Err(TextError::Unsupported),
        }
        let raw = str::from_utf8(&self.bytes[start..self.at]).map_err(|_| TextError::Encoding)?;
        self.data_value(path, line, raw)
    }

    /// Deliberately accept only block mappings with plain keys and single-line
    /// scalars. Alternate YAML grammars must use their own typed reader.
    pub(super) fn yaml(&mut self) -> Result<()> {
        let mut parents: Vec<YamlParent> = Vec::new();
        let mut keys = BTreeSet::new();
        while !self.rest().is_empty() {
            self.budget.charge_matches(1)?;
            let (raw, width) = self.physical_line()?;
            let line = self.line;
            self.skip(width)?;
            let row = raw.trim_start_matches(' ');
            if row.is_empty() || row.starts_with('#') {
                continue;
            }
            let indent = raw.len() - row.len();
            let (key, tail) = row.split_once(':').ok_or(TextError::Unsupported)?;
            if key.is_empty()
                || key.len() > MAX_KEY
                || !key
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
                || !tail.is_empty() && !tail.starts_with(' ')
            {
                return Err(TextError::Unsupported);
            }
            while parents.last().is_some_and(|parent| indent <= parent.indent) {
                self.budget.charge_matches(1)?;
                if parents.pop().is_some_and(|parent| parent.child.is_none()) {
                    return Err(TextError::Unsupported);
                }
            }
            if let Some(parent) = parents.last_mut() {
                if *parent.child.get_or_insert(indent) != indent {
                    return Err(TextError::Unsupported);
                }
            } else if indent != 0 {
                return Err(TextError::Unsupported);
            }
            if parents.len() == MAX_DEPTH || keys.len() == MAX_VALUES {
                return Err(TextError::Limit);
            }
            self.budget.charge_matches(parents.len() + 1)?;
            let key = DataKey::Key(key.to_owned());
            let mut path: Vec<_> = parents.iter().map(|parent| parent.key.clone()).collect();
            path.push(key.clone());
            if !keys.insert(path.clone()) {
                return Err(TextError::Unsupported);
            }
            if let Some(value) = yaml_scalar(tail.trim(), self.budget)? {
                self.data_value(&path, line, value)?;
            } else {
                parents.push(YamlParent {
                    indent,
                    key,
                    child: None,
                });
            }
        }
        if parents.last().is_some_and(|parent| parent.child.is_none()) {
            return Err(TextError::Unsupported);
        }
        Ok(())
    }

    pub(super) fn toml(&mut self) -> Result<()> {
        let mut line_starts = Vec::new();
        while !self.rest().is_empty() {
            self.budget.charge_matches(1)?;
            if line_starts.len() == MAX_DATA_LINES {
                return Err(TextError::Limit);
            }
            line_starts.push(self.at);
            let (_, width) = self.physical_line()?;
            self.skip(width)?;
        }
        let input = str::from_utf8(self.bytes).map_err(|_| TextError::Encoding)?;
        // Let the existing TOML parser own key quoting, tables, duplicate
        // declarations, comments and source offsets.
        self.budget.checkpoint()?;
        let root = toml::from_str::<TomlNode>(input).map_err(|_| TextError::Unsupported)?;
        self.budget.checkpoint()?;
        self.toml_values(root, input, &line_starts, &mut Vec::new())
    }

    fn toml_values(
        &mut self,
        node: TomlNode,
        input: &'s str,
        line_starts: &[usize],
        path: &mut Vec<DataKey>,
    ) -> Result<()> {
        self.budget.charge_matches(1)?;
        if path.len() == MAX_DEPTH {
            return Err(TextError::Limit);
        }
        let span = node.0.span();
        match node.0.into_inner() {
            TomlKind::Table(entries) if !entries.is_empty() => {
                for (key, value) in entries {
                    self.budget.charge_matches(1)?;
                    path.push(DataKey::Key(key));
                    self.toml_values(value, input, line_starts, path)?;
                    path.pop();
                }
            }
            TomlKind::Array(entries) if !entries.is_empty() => {
                for (i, value) in entries.into_iter().enumerate() {
                    self.budget.charge_matches(1)?;
                    path.push(DataKey::Index(i));
                    self.toml_values(value, input, line_starts, path)?;
                    path.pop();
                }
            }
            _ if path.is_empty() => {}
            _ => {
                let line = line_starts.partition_point(|&offset| offset <= span.start);
                let text = input.get(span).ok_or(TextError::Unsupported)?;
                self.data_value(path, line, text)?;
            }
        }
        Ok(())
    }
}

struct YamlParent {
    indent: usize,
    key: DataKey,
    child: Option<usize>,
}

pub(super) fn yaml_scalar<'s>(
    raw: &'s str,
    budget: &super::ScanBudget<'_>,
) -> Result<Option<&'s str>> {
    if raw.is_empty() || raw.starts_with('#') {
        return Ok(None);
    }
    if raw.starts_with(['[', '{', '>', '|', '&', '*', '!', '@', '%', '\x60']) {
        return Err(TextError::Unsupported);
    }
    if let Some(quote @ ('\'' | '"')) = raw.chars().next() {
        let mut chars = raw.char_indices().skip(1).peekable();
        while let Some((at, ch)) = chars.next() {
            budget.charge_matches(1)?;
            if quote == '"' && ch == '\\'
                || quote == '\''
                    && ch == quote
                    && chars.peek().is_some_and(|(_, next)| *next == quote)
            {
                chars.next().ok_or(TextError::Unsupported)?;
                continue;
            }
            if ch == quote {
                let end = at + 1;
                let suffix = &raw[end..];
                if !suffix.is_empty()
                    && (!suffix.starts_with(' ') || !suffix.trim().starts_with('#'))
                {
                    return Err(TextError::Unsupported);
                }
                let value = &raw[..end];
                if quote == '"' {
                    serde_json::from_str::<String>(value).map_err(|_| TextError::Unsupported)?;
                }
                return Ok(Some(value));
            }
        }
        return Err(TextError::Unsupported);
    }
    let mut previous = false;
    let mut colon = false;
    for byte in budget.iter(raw.bytes().enumerate()) {
        let (at, byte) = byte?;
        if byte == b'#' && previous {
            return Ok(Some(raw[..at].trim_end()));
        }
        if byte == b'\t' || colon && byte.is_ascii_whitespace() {
            return Err(TextError::Unsupported);
        }
        previous = byte == b' ';
        colon = byte == b':';
    }
    if colon {
        return Err(TextError::Unsupported);
    }
    Ok(Some(raw))
}

#[derive(serde::Deserialize)]
#[serde(transparent)]
struct TomlNode(toml::Spanned<TomlKind>);

enum TomlKind {
    Table(Vec<(String, TomlNode)>),
    Array(Vec<TomlNode>),
    Scalar,
}

impl<'de> Deserialize<'de> for TomlKind {
    fn deserialize<D: Deserializer<'de>>(de: D) -> std::result::Result<Self, D::Error> {
        de.deserialize_any(TomlVisitor)
    }
}

struct TomlVisitor;

impl<'de> Visitor<'de> for TomlVisitor {
    type Value = TomlKind;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a bounded TOML value")
    }

    fn visit_bool<E: serde::de::Error>(self, _: bool) -> std::result::Result<Self::Value, E> {
        Ok(TomlKind::Scalar)
    }

    fn visit_i64<E: serde::de::Error>(self, _: i64) -> std::result::Result<Self::Value, E> {
        Ok(TomlKind::Scalar)
    }

    fn visit_f64<E: serde::de::Error>(self, _: f64) -> std::result::Result<Self::Value, E> {
        Ok(TomlKind::Scalar)
    }

    fn visit_str<E: serde::de::Error>(self, _: &str) -> std::result::Result<Self::Value, E> {
        Ok(TomlKind::Scalar)
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> std::result::Result<Self::Value, A::Error> {
        let mut entries = Vec::new();
        while let Some(value) = seq.next_element()? {
            if entries.len() == MAX_VALUES {
                return Err(serde::de::Error::custom("TOML array exceeds value bound"));
            }
            entries.push(value);
        }
        Ok(TomlKind::Array(entries))
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> std::result::Result<Self::Value, A::Error> {
        let mut entries = Vec::new();
        while let Some(key) = map.next_key::<String>()? {
            if entries.len() == MAX_VALUES || key.len() > MAX_KEY {
                return Err(serde::de::Error::custom(
                    "TOML map exceeds value or key bound",
                ));
            }
            entries.push((key, map.next_value()?));
        }
        Ok(TomlKind::Table(entries))
    }
}
