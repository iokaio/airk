// SPDX-License-Identifier: Apache-2.0
//! Lexical spans for Rust, C, C++, C# and Java source.

use super::{MAX_DEPTH, OperandKind, Reader, Result, TextError};
use crate::service_runtime::agent_hooks::behavior::syntax::rust_conditional_ranges;

impl Reader<'_, '_, '_> {
    pub(super) fn source(&mut self, rust: bool) -> Result<()> {
        let mut conditional = if rust {
            let source = std::str::from_utf8(self.bytes).map_err(|_| TextError::Encoding)?;
            let Some(ranges) = rust_conditional_ranges(source, self.budget) else {
                self.budget.checkpoint()?;
                return Err(TextError::Unsupported);
            };
            ranges
        } else {
            Vec::new()
        }
        .into_iter()
        .peekable();
        while let Some(&byte) = self.rest().first() {
            if conditional
                .peek()
                .is_some_and(|range| range.start <= self.at)
            {
                let range = conditional.next().ok_or(TextError::Unsupported)?;
                if range.start != self.at {
                    return Err(TextError::Unsupported);
                }
                self.skip(range.len())?;
            } else if self.see(b"//") {
                while self.rest().first().is_some_and(|&at| at != b'\n') {
                    self.skip(1)?;
                }
            } else if self.see(b"/*") {
                self.block_comment(rust)?;
            } else if rust && self.rust_raw()? || !rust && self.cpp_raw()? {
                continue;
            } else if !rust && self.see(b"@\"") {
                self.skip(1)?;
                self.quoted(b'"', true)?;
            } else if !rust && self.see(b"\"\"\"") {
                self.triple_string()?;
            } else if let Some((prefix, quote)) = ordinary_string(self.rest(), rust) {
                let (start, line) = (self.at, self.line);
                self.skip(prefix)?;
                self.quoted(quote, false)?;
                if rust {
                    let kind = if quote == b'\'' {
                        OperandKind::RustChar
                    } else {
                        OperandKind::RustString
                    };
                    self.push_operand(start, line, kind)?;
                }
            } else {
                if !rust && (self.interpolated()? || self.see(b"@$\"") || self.see(b"`")) {
                    return Err(TextError::Unsupported);
                }
                if byte == b'\'' && (!rust || rust_char(self.rest())) {
                    let (start, line) = (self.at, self.line);
                    self.quoted(b'\'', false)?;
                    if rust {
                        self.push_operand(start, line, OperandKind::RustChar)?;
                    }
                } else {
                    self.take(1, true)?;
                }
            }
        }
        if conditional.peek().is_some() {
            return Err(TextError::Unsupported);
        }
        Ok(())
    }

    pub(super) fn block_comment(&mut self, nested: bool) -> Result<()> {
        self.skip(2)?;
        let mut depth = 1;
        while !self.rest().is_empty() {
            if self.see(b"*/") {
                self.skip(2)?;
                depth -= 1;
                if depth == 0 {
                    return Ok(());
                }
            } else if nested && self.see(b"/*") {
                self.skip(2)?;
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err(TextError::Limit);
                }
            } else {
                self.skip(1)?;
            }
        }
        Err(TextError::Unsupported)
    }

    pub(super) fn quoted(&mut self, quote: u8, verbatim: bool) -> Result<()> {
        self.skip(1)?;
        while let Some(&byte) = self.rest().first() {
            self.skip(1)?;
            if byte == quote {
                if verbatim && self.rest().first() == Some(&quote) {
                    self.skip(1)?;
                } else {
                    return Ok(());
                }
            } else if byte == b'\\' && !verbatim {
                self.skip(1)?;
            }
        }
        Err(TextError::Unsupported)
    }

    fn rust_raw(&mut self) -> Result<bool> {
        let Some(prefix) = [b"br".as_slice(), b"cr", b"r"]
            .into_iter()
            .find(|prefix| self.see(prefix))
        else {
            return Ok(false);
        };
        let rest = &self.rest()[prefix.len()..];
        let hashes = rest
            .iter()
            .take(256)
            .take_while(|&&byte| byte == b'#')
            .count();
        if hashes == 256 {
            return Err(TextError::Limit);
        }
        if rest.get(hashes) != Some(&b'"') {
            return Ok(false);
        }
        let mut end = [b'#'; 256];
        end[0] = b'"';
        let (start, line) = (self.at, self.line);
        self.skip(prefix.len() + hashes + 1)?;
        self.skip_through(&end[..=hashes])?;
        self.push_operand(start, line, OperandKind::RustString)?;
        Ok(true)
    }

    fn cpp_raw(&mut self) -> Result<bool> {
        let Some(prefix) = [b"u8R\"".as_slice(), b"uR\"", b"UR\"", b"LR\"", b"R\""]
            .into_iter()
            .find(|prefix| self.see(prefix))
        else {
            return Ok(false);
        };
        let rest = &self.rest()[prefix.len()..];
        let len = rest
            .iter()
            .take(17)
            .position(|&byte| byte == b'(')
            .ok_or(TextError::Unsupported)?;
        let delimiter = &rest[..len];
        if !delimiter
            .iter()
            .all(|&byte| byte.is_ascii_graphic() && !b")\\".contains(&byte))
        {
            return Err(TextError::Unsupported);
        }
        let mut end = [0_u8; 18];
        end[0] = b')';
        end[1..=len].copy_from_slice(delimiter);
        end[len + 1] = b'"';
        self.skip(prefix.len() + len + 1)?;
        self.skip_through(&end[..len + 2])?;
        Ok(true)
    }

    fn triple_string(&mut self) -> Result<()> {
        let width = self.run_length(b'"')?;
        self.skip(width)?;
        while let Some(&byte) = self.rest().first() {
            if byte == b'"' {
                let run = self.run_length(byte)?;
                self.skip(run)?;
                if run == width {
                    return Ok(());
                }
                if run > width {
                    return Err(TextError::Unsupported);
                }
            } else if byte == b'\\' {
                // Java and C# disagree about escapes in triple-quoted strings.
                return Err(TextError::Unsupported);
            } else {
                self.skip(1)?;
            }
        }
        Err(TextError::Unsupported)
    }

    fn interpolated(&self) -> Result<bool> {
        if !self.see(b"$") {
            return Ok(false);
        }
        let body = &self.rest()[self.run_length(b'$')?..];
        Ok(body.starts_with(b"\"") || body.starts_with(b"@\""))
    }
}

fn ordinary_string(bytes: &[u8], rust: bool) -> Option<(usize, u8)> {
    let prefixes: &[&[u8]] = if rust {
        &[b"b", b"c", b""]
    } else {
        &[b"u8", b"u", b"U", b"L", b""]
    };
    prefixes.iter().find_map(|prefix| {
        let body = bytes.strip_prefix(*prefix)?;
        let quote = *body.first()?;
        (quote == b'"' || (quote == b'\'' && !prefix.is_empty())).then_some((prefix.len(), quote))
    })
}

fn rust_char(bytes: &[u8]) -> bool {
    let width = match bytes.get(1) {
        Some(b'\\') => return true,
        Some(0x00..=0x7f) => 1,
        Some(0xc2..=0xdf) => 2,
        Some(0xe0..=0xef) => 3,
        Some(0xf0..=0xf4) => 4,
        _ => return false,
    };
    bytes.get(width + 1) == Some(&b'\'')
}
