// SPDX-License-Identifier: Apache-2.0
//! Opt-in block sequences and deliberately narrow scalar operands.

use super::data::{MAX_DATA_LINES, MAX_KEY, MAX_VALUES, yaml_scalar};
use super::{DataKey, DataValueSpan, MAX_DEPTH, Reader, Result, TextError};
use std::collections::BTreeSet;

const MAX_ITEMS: usize = 256;
const MAX_FOLDED_LINES: usize = 5;

#[derive(Clone, Copy)]
struct Row<'s> {
    line: usize,
    indent: usize,
    text: &'s str,
}

impl<'s> Row<'s> {
    fn item(self) -> Option<&'s str> {
        if self.text == "-" {
            Some("")
        } else {
            self.text.strip_prefix("- ")
        }
    }

    fn pair(self) -> Option<(&'s str, &'s str)> {
        let (key, tail) = self.text.split_once(':')?;
        (!key.is_empty()
            && key.len() <= MAX_KEY
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            && (tail.is_empty() || tail.starts_with(' ')))
        .then_some((key, tail.trim()))
    }
}

impl<'s> Reader<'s, '_, '_> {
    pub(super) fn yaml_sequences(&mut self) -> Result<()> {
        let mut rows = Vec::new();
        while !self.rest().is_empty() {
            self.budget.charge_matches(1)?;
            if rows.len() == MAX_DATA_LINES {
                return Err(TextError::Limit);
            }
            let (raw, width) = self.physical_line()?;
            let text = raw.trim_start_matches(' ');
            if text.starts_with('\t') {
                return Err(TextError::Unsupported);
            }
            rows.push(Row {
                line: self.line,
                indent: raw.len() - text.len(),
                text,
            });
            self.skip(width)?;
        }
        let mut input = Yaml {
            rows: &rows,
            next: 0,
            path: Vec::new(),
        };
        if let Some(row) = input.look(self)? {
            if row.indent != 0 {
                return Err(TextError::Unsupported);
            }
            input.block(self, row)?;
            if input.look(self)?.is_some() {
                return Err(TextError::Unsupported);
            }
        }
        Ok(())
    }
}

struct Yaml<'s, 'r> {
    rows: &'r [Row<'s>],
    next: usize,
    path: Vec<DataKey>,
}

impl<'s> Yaml<'s, '_> {
    fn look(&mut self, reader: &Reader<'s, '_, '_>) -> Result<Option<Row<'s>>> {
        while let Some(&row) = self.rows.get(self.next) {
            reader.budget.charge_matches(1)?;
            if !row.text.is_empty() && !row.text.starts_with('#') {
                return Ok(Some(row));
            }
            self.next += 1;
        }
        Ok(None)
    }

    fn block(&mut self, reader: &mut Reader<'s, '_, '_>, row: Row<'s>) -> Result<()> {
        if self.path.len() >= MAX_DEPTH {
            return Err(TextError::Limit);
        }
        if row.item().is_some() {
            self.sequence(reader, row.indent)
        } else {
            self.mapping(reader, row.indent, None)
        }
    }

    fn mapping(
        &mut self,
        reader: &mut Reader<'s, '_, '_>,
        indent: usize,
        mut inline: Option<Row<'s>>,
    ) -> Result<()> {
        let mut keys = BTreeSet::new();
        loop {
            let row = if let Some(row) = inline.take() {
                row
            } else {
                let Some(row) = self.look(reader)? else {
                    return Ok(());
                };
                if row.indent < indent || (row.indent == indent && row.item().is_some()) {
                    return Ok(());
                }
                if row.indent != indent {
                    return Err(TextError::Unsupported);
                }
                self.next += 1;
                row
            };
            let (key, raw) = row.pair().ok_or(TextError::Unsupported)?;
            if keys.len() == MAX_VALUES || self.path.len() == MAX_DEPTH {
                return Err(TextError::Limit);
            }
            if !keys.insert(key) {
                return Err(TextError::Unsupported);
            }
            self.path.push(DataKey::Key(key.to_owned()));
            self.value(reader, row, raw, true)?;
            self.path.pop();
        }
    }

    fn sequence(&mut self, reader: &mut Reader<'s, '_, '_>, indent: usize) -> Result<()> {
        let mut item = 0;
        while let Some(row) = self.look(reader)? {
            let Some(raw) = row.item().filter(|_| row.indent == indent) else {
                return Ok(());
            };
            if item == MAX_ITEMS || self.path.len() == MAX_DEPTH {
                return Err(TextError::Limit);
            }
            self.next += 1;
            self.path.push(DataKey::Index(item));
            let text = raw.trim_start_matches(' ');
            let inline = Row {
                indent: indent + 2 + raw.len() - text.len(),
                text,
                ..row
            };
            if inline.pair().is_some() {
                self.mapping(reader, inline.indent, Some(inline))?;
            } else {
                self.value(reader, row, text, false)?;
            }
            self.path.pop();
            item += 1;
        }
        Ok(())
    }

    fn value(
        &mut self,
        reader: &mut Reader<'s, '_, '_>,
        row: Row<'s>,
        raw: &'s str,
        indentless_sequence: bool,
    ) -> Result<()> {
        if raw
            .strip_prefix(['-', '?', ':'])
            .is_some_and(|tail| tail.is_empty() || tail.starts_with(' '))
        {
            return Err(TextError::Unsupported);
        }
        if raw.starts_with('[') {
            return self.flow_atoms(reader, row.line, raw);
        }
        if matches!(raw.trim_end(), ">" | ">-" | ">+") {
            return self.folded(reader, row);
        }
        if let Some(value) = yaml_scalar(raw, reader.budget)? {
            return reader.data_value(&self.path, row.line, value);
        }
        let child = self.look(reader)?.ok_or(TextError::Unsupported)?;
        if child.indent <= row.indent
            && !(indentless_sequence && child.indent == row.indent && child.item().is_some())
        {
            return Err(TextError::Unsupported);
        }
        self.block(reader, child)
    }

    /// A flow list of bare atoms only. The default YAML mode still refuses every flow form.
    fn flow_atoms(
        &mut self,
        reader: &mut Reader<'s, '_, '_>,
        line: usize,
        raw: &'s str,
    ) -> Result<()> {
        let (body, suffix) = raw[1..].split_once(']').ok_or(TextError::Unsupported)?;
        if !suffix.trim().is_empty()
            && !(suffix.starts_with(' ') && suffix.trim_start().starts_with('#'))
        {
            return Err(TextError::Unsupported);
        }
        if body.trim().is_empty() {
            return reader.data_value(&self.path, line, &raw[..body.len() + 2]);
        }
        for item in reader.budget.iter(body.split(',').enumerate()) {
            let (index, raw) = item?;
            if index == MAX_ITEMS || self.path.len() == MAX_DEPTH {
                return Err(TextError::Limit);
            }
            let atom = raw.trim();
            if atom.is_empty()
                || !atom
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            {
                return Err(TextError::Unsupported);
            }
            self.path.push(DataKey::Index(index));
            reader.data_value(&self.path, line, atom)?;
            self.path.pop();
        }
        Ok(())
    }

    /// Keep physical lines for citations. Only contiguous payload lines at one
    /// indentation are supported, so whitespace folding cannot change token boundaries.
    fn folded(&mut self, reader: &mut Reader<'s, '_, '_>, header: Row<'s>) -> Result<()> {
        let first = *self.rows.get(self.next).ok_or(TextError::Unsupported)?;
        if first.indent <= header.indent || first.text.is_empty() {
            return Err(TextError::Unsupported);
        }
        let mut end = first.text.as_ptr().addr() + first.text.len();
        let mut count = 0;
        while let Some(row) = self.rows.get(self.next) {
            reader.budget.charge_matches(1)?;
            if row.text.is_empty() || row.indent <= header.indent {
                break;
            }
            if row.indent != first.indent || row.text.starts_with('#') {
                return Err(TextError::Unsupported);
            }
            if count == MAX_FOLDED_LINES {
                return Err(TextError::Limit);
            }
            end = row.text.as_ptr().addr() + row.text.len();
            count += 1;
            self.next += 1;
        }
        let base = reader.bytes.as_ptr().addr();
        let start = first.text.as_ptr().addr() - base;
        let text = std::str::from_utf8(&reader.bytes[start..end - base])
            .map_err(|_| TextError::Encoding)?;
        if reader.spans.folded.len() == MAX_VALUES {
            return Err(TextError::Limit);
        }
        reader.budget.charge_matches(self.path.len() + 1)?;
        reader.spans.folded.push(DataValueSpan {
            path: self.path.clone(),
            line: first.line,
            text,
        });
        Ok(())
    }
}
