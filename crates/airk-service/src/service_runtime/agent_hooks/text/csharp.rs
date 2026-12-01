// SPDX-License-Identifier: Apache-2.0
//! C# string bodies, with interpolation and conditional compilation kept opaque.

use super::{MAX_DEPTH, OperandKind, Reader, Result, StatementKind, TextError};

#[derive(Clone, Copy)]
struct StringForm {
    width: usize,
    verbatim: bool,
    interpolated: bool,
}

fn string_form(bytes: &[u8]) -> Option<StringForm> {
    [
        ("$@\"", true, true),
        ("@$\"", true, true),
        ("@\"", true, false),
        ("$\"", false, true),
        ("\"", false, false),
    ]
    .into_iter()
    .find_map(|(prefix, verbatim, interpolated)| {
        bytes.starts_with(prefix.as_bytes()).then_some(StringForm {
            width: prefix.len(),
            verbatim,
            interpolated,
        })
    })
}

fn directive(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_start().strip_prefix('#')?.trim_start();
    let end = line
        .find(|c: char| c != '_' && !c.is_alphanumeric())
        .unwrap_or(line.len());
    let (name, tail) = line.split_at(end);
    let operand = tail.split_once("//").map_or(tail, |(text, _)| text).trim();
    Some((name, operand))
}

impl Reader<'_, '_, '_> {
    pub(super) fn csharp(&mut self) -> Result<()> {
        let mut regions = Vec::new();
        while !self.rest().is_empty() {
            if self.at == self.line_start {
                let (line, width) = self.physical_line()?;
                if let Some((name, operand)) = directive(line.trim_start_matches('\u{feff}')) {
                    match (name, operand.is_empty()) {
                        ("if", false) => {
                            if regions.len() == MAX_DEPTH {
                                return Err(TextError::Limit);
                            }
                            self.spans.csharp_conditionals = true;
                            regions.push(false);
                        }
                        ("elif", false) if regions.last() == Some(&false) => {}
                        ("else", true) if regions.last() == Some(&false) => {
                            *regions.last_mut().ok_or(TextError::Unsupported)? = true;
                        }
                        ("endif", true) if regions.pop().is_some() => {}
                        ("if" | "elif" | "else" | "endif", _) => {
                            return Err(TextError::Unsupported);
                        }
                        (
                            "define" | "undef" | "warning" | "error" | "line" | "region"
                            | "endregion" | "pragma" | "nullable",
                            _,
                        ) => {
                            if regions.is_empty() {
                                self.take(width, true)?;
                                continue;
                            }
                        }
                        _ => return Err(TextError::Unsupported),
                    }
                    self.skip(width)?;
                    continue;
                }
            }
            let emit = regions.is_empty();
            let start = self.at;
            let line = self.line;
            if !self.csharp_atom(0, emit)? {
                // A directive away from a physical line start is ambiguous.
                if self.see(b"#") {
                    return Err(TextError::Unsupported);
                }
                self.take(1, emit)?;
            } else if !emit && self.line != line {
                // Disabled text need not be valid C#. Refuse when an opaque
                // multiline comment or literal could conceal a directive.
                let atom = std::str::from_utf8(&self.bytes[start..self.at])
                    .map_err(|_| TextError::Encoding)?;
                for line in self.budget.iter(atom.split('\n').skip(1)) {
                    if directive(line?).is_some() {
                        return Err(TextError::Unsupported);
                    }
                }
            }
        }
        if regions.is_empty() {
            Ok(())
        } else {
            Err(TextError::Unsupported)
        }
    }

    fn csharp_atom(&mut self, depth: usize, emit: bool) -> Result<bool> {
        if self.see(b"//") {
            while self.rest().first().is_some_and(|&byte| byte != b'\n') {
                self.skip(1)?;
            }
        } else if self.see(b"/*") {
            self.block_comment(false)?;
        } else if self.see(b"\"\"\"") || self.see(b"$\"\"\"") || self.see(b"$$") {
            return Err(TextError::Unsupported);
        } else if let Some(form) = string_form(self.rest()) {
            self.csharp_string(form, depth, emit)?;
        } else if self.see(b"'") {
            let (start, line) = (self.at, self.line);
            self.quoted(b'\'', false)?;
            if emit {
                self.push_operand(start, line, OperandKind::CSharpChar)?;
            }
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    fn csharp_string(&mut self, form: StringForm, depth: usize, emit: bool) -> Result<()> {
        self.budget.charge_matches(1)?;
        if depth >= MAX_DEPTH {
            return Err(TextError::Limit);
        }
        self.skip(form.width)?;
        let kind = OperandKind::CSharpString {
            verbatim: form.verbatim,
            interpolated: form.interpolated,
        };
        let (mut start, mut line) = (self.at, self.line);
        let mut emitted_fragment = false;
        while let Some(&byte) = self.rest().first() {
            match byte {
                b'"' if form.verbatim && self.see(b"\"\"") => self.skip(2)?,
                b'"' => {
                    if emit && (start != self.at || !form.interpolated || !emitted_fragment) {
                        self.push_operand(start, line, kind)?;
                        if !form.interpolated {
                            self.statement_part(
                                start..self.at,
                                start - form.width..self.at + 1,
                                line,
                                StatementKind::Operand(kind),
                            )?;
                        }
                    }
                    return self.skip(1);
                }
                b'\\' if !form.verbatim => {
                    if self
                        .rest()
                        .get(1)
                        .is_none_or(|byte| matches!(byte, b'\r' | b'\n'))
                    {
                        return Err(TextError::Unsupported);
                    }
                    self.skip(2)?;
                }
                b'\r' | b'\n' if !form.verbatim => return Err(TextError::Unsupported),
                b'{' | b'}' if form.interpolated && self.rest().get(1) == Some(&byte) => {
                    self.skip(2)?
                }
                b'{' if form.interpolated => {
                    if emit && start != self.at {
                        self.push_operand(start, line, kind)?;
                        emitted_fragment = true;
                    }
                    self.skip(1)?;
                    self.csharp_hole(depth + 1)?;
                    (start, line) = (self.at, self.line);
                }
                b'}' if form.interpolated => return Err(TextError::Unsupported),
                _ => self.skip(1)?,
            }
        }
        Err(TextError::Unsupported)
    }

    fn csharp_hole(&mut self, depth: usize) -> Result<()> {
        let mut braces = 1;
        while let Some(&byte) = self.rest().first() {
            self.budget.checkpoint()?;
            if self.csharp_atom(depth, false)? {
                continue;
            }
            self.skip(1)?;
            match byte {
                b'{' => {
                    braces += 1;
                    if braces + depth > MAX_DEPTH {
                        return Err(TextError::Limit);
                    }
                }
                b'}' => {
                    braces -= 1;
                    if braces == 0 {
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
        Err(TextError::Unsupported)
    }
}
