// SPDX-License-Identifier: Apache-2.0
//! Closed literal parameter declarations. Each parser refuses ambiguous or dynamic shapes.

use crate::service_runtime::agent_hooks::{
    behavior::syntax::{Kind, Token, lex},
    budget::ScanBudget,
};
use airk_core::agent_assist::secret_marker;
use std::collections::BTreeMap;

pub(super) const MAX_SOURCE: usize = 128 * 1024;
const MAX_NAMES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Parser {
    PowerShell,
    Clap,
    Argparse,
    Getopts,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Parameter {
    pub(super) name: String,
    pub(super) line: u32,
    pub(super) takes_value: bool,
}

pub(super) type Catalog = BTreeMap<String, Parameter>;

pub(super) fn safe_name(name: &str) -> bool {
    let name = name.trim_start_matches('-');
    name.len() <= 48
        && name.starts_with(|ch: char| ch.is_ascii_alphabetic())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        && !secret_marker(name)
        && !(name.len() >= 24 && name.bytes().any(|b| b.is_ascii_digit()))
}

impl Parser {
    pub(super) fn for_path(path: &str) -> Option<Self> {
        Some(
            match path.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
                "ps1" => Self::PowerShell,
                "rs" => Self::Clap,
                "py" => Self::Argparse,
                "sh" => Self::Getopts,
                _ => return None,
            },
        )
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::PowerShell => "PowerShell param",
            Self::Clap => "Rust clap derive",
            Self::Argparse => "Python argparse",
            Self::Getopts => "shell getopts",
        }
    }

    pub(super) fn read(self, text: &str, scan: &ScanBudget<'_>) -> Option<Catalog> {
        if text.len() > MAX_SOURCE {
            return None;
        }
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        match self {
            Self::PowerShell => powershell(text, scan),
            Self::Clap => clap(text, scan),
            Self::Argparse => argparse(text, scan),
            Self::Getopts => getopts(text, scan),
        }
    }

    pub(super) fn key(self, name: &str) -> String {
        match self {
            Self::PowerShell => name.to_ascii_lowercase(),
            _ => name.to_owned(),
        }
    }

    fn insert(self, into: &mut Catalog, name: String, line: u32, takes_value: bool) -> Option<()> {
        if into.len() == MAX_NAMES || !safe_name(&name) {
            return None;
        }
        let key = self.key(&name);
        if into.contains_key(&key) {
            return None;
        }
        into.insert(
            key,
            Parameter {
                name,
                line,
                takes_value,
            },
        );
        Some(())
    }

    /// An unrecognized explicit spelling is reportable only if it is not an
    /// implicit help flag, common parameter, or possible prefix abbreviation.
    pub(super) fn excludes_name(self, at_tag: &Catalog, flag: &str) -> bool {
        let key = self.key(flag);
        if at_tag.contains_key(&key) {
            return false;
        }
        match self {
            Self::PowerShell => {
                const COMMON: &[&str] = &[
                    "-verbose",
                    "-debug",
                    "-erroraction",
                    "-errorvariable",
                    "-warningaction",
                    "-warningvariable",
                    "-informationaction",
                    "-informationvariable",
                    "-outvariable",
                    "-outbuffer",
                    "-pipelinevariable",
                    "-whatif",
                    "-confirm",
                    "-progressaction",
                    "-ea",
                    "-ev",
                    "-wa",
                    "-wv",
                    "-infa",
                    "-iv",
                    "-ov",
                    "-ob",
                    "-pv",
                    "-proga",
                ];
                key.starts_with('-')
                    && !key.starts_with("--")
                    && !COMMON.iter().any(|name| name.starts_with(&key))
                    && !at_tag.keys().any(|name| name.starts_with(&key))
            }
            Self::Argparse => {
                key.starts_with("--")
                    && !"--help".starts_with(&key)
                    && !at_tag.keys().any(|name| name.starts_with(&key))
            }
            // Only classify guide options for Getopts when it is a single
            // POSIX letter. A cluster can include the argument of an option.
            Self::Getopts => key.len() == 2,
            Self::Clap => !matches!(key.as_str(), "--help" | "help"),
        }
    }
}

struct Header<'a> {
    rest: &'a str,
    line: u32,
}

impl<'a> Header<'a> {
    fn advance(&mut self, bytes: usize) {
        self.line += self.rest.as_bytes()[..bytes]
            .iter()
            .filter(|&&b| b == b'\n')
            .count() as u32;
        self.rest = &self.rest[bytes..];
    }

    fn trivia(&mut self, scan: &ScanBudget<'_>) -> Option<()> {
        loop {
            scan.charge_matches(1).ok()?;
            self.advance(self.rest.len() - self.rest.trim_start().len());
            if let Some(tail) = self.rest.strip_prefix("<#") {
                self.advance(tail.find("#>")? + 4);
            } else if self.rest.starts_with('#') {
                self.advance(self.rest.find('\n').unwrap_or(self.rest.len()));
            } else {
                return Some(());
            }
        }
    }

    fn eat(&mut self, word: &str, scan: &ScanBudget<'_>) -> Option<bool> {
        self.trivia(scan)?;
        let found = self
            .rest
            .get(..word.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(word));
        if found {
            self.advance(word.len());
        }
        Some(found)
    }

    fn require(&mut self, word: &str, scan: &ScanBudget<'_>) -> Option<()> {
        self.eat(word, scan)?.then_some(())
    }

    fn name(&mut self) -> Option<&'a str> {
        let end = self
            .rest
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        let name = &self.rest[..end];
        safe_name(name).then(|| self.advance(end))?;
        Some(name)
    }
}

fn powershell(text: &str, scan: &ScanBudget<'_>) -> Option<Catalog> {
    let mut header = Header {
        rest: text,
        line: 1,
    };
    // Common parameters are implicit and excluded from the declarations.
    header.eat("[CmdletBinding()]", scan)?;
    header.require("param", scan)?;
    header.require("(", scan)?;
    let mut found = Catalog::new();
    if !header.eat(")", scan)? {
        loop {
            let mut aliases = Vec::new();
            if header.eat("[Alias", scan)? {
                header.require("(", scan)?;
                loop {
                    header.trivia(scan)?;
                    let line = header.line;
                    let (name, tail) = quoted(header.rest)?;
                    // PowerShell escape/interpolation forms are outside this
                    // header grammar. Restrict aliases to literal identifiers.
                    header.advance(header.rest.len() - tail.len());
                    if !plain_identifier(name) || aliases.len() == MAX_NAMES {
                        return None;
                    }
                    aliases.push((name, line));
                    if !header.eat(",", scan)? {
                        break;
                    }
                }
                header.require(")", scan)?;
                header.require("]", scan)?;
            }
            let takes_value = !header.eat("[switch]", scan)?;
            if takes_value {
                header.require("[string]", scan)?;
            }
            header.require("$", scan)?;
            let line = header.line;
            let name = header.name()?;
            Parser::PowerShell.insert(&mut found, format!("-{name}"), line, takes_value)?;
            for (alias, line) in aliases {
                Parser::PowerShell.insert(&mut found, format!("-{alias}"), line, takes_value)?;
            }
            if header.eat(")", scan)? {
                break;
            }
            header.require(",", scan)?;
        }
    }
    // Dynamic parameters belong to their own block, after the static header.
    if header.eat("dynamicparam", scan)? {
        return None;
    }
    Some(found)
}

fn quoted(text: &str) -> Option<(&str, &str)> {
    let quote = text.as_bytes().first().copied()?;
    if !matches!(quote, b'\'' | b'"') {
        return None;
    }
    let rest = &text[1..];
    let end = rest.bytes().position(|b| b == quote)?;
    Some((&rest[..end], &rest[end + 1..]))
}

/// The supported script is a top-level parser setup and one parse, with each
/// registration a single literal long option. Any other use is ambiguous.
fn argparse(text: &str, scan: &ScanBudget<'_>) -> Option<Catalog> {
    let mut lines = scan.iter(text.lines().enumerate());
    let mut next = || {
        for line in &mut lines {
            let (index, line) = line.ok()?;
            let trimmed = line.trim();
            if !trimmed.is_empty() && !trimmed.starts_with('#') {
                return Some(Some((index, line)));
            }
        }
        Some(None)
    };
    if next()??.1.trim_end() != "import argparse" {
        return None;
    }
    let (_, declaration) = next()??;
    let (name, init) = declaration.split_once('=')?;
    let name = name.trim_end();
    if !plain_identifier(name) || init.trim() != "argparse.ArgumentParser()" {
        return None;
    }
    let mut found = Catalog::new();
    loop {
        scan.charge_matches(1).ok()?;
        let (index, statement) = next()??;
        let statement = statement.trim_end();
        let parse = format!("{name}.parse_args()");
        if statement == parse
            || statement.split_once('=').is_some_and(|(binding, rhs)| {
                plain_identifier(binding.trim_end()) && rhs.trim_start() == parse
            })
        {
            return next()?.is_none().then_some(found);
        }
        let call = statement
            .strip_prefix(name)?
            .strip_prefix(".add_argument(")?;
        let (option, tail) = quoted(call.trim_start())?;
        if tail.trim() != ")" || !option.starts_with("--") || option.starts_with("---") {
            return None;
        }
        Parser::Argparse.insert(&mut found, option.to_owned(), index as u32 + 1, true)?;
    }
}

fn plain_identifier(name: &str) -> bool {
    name.starts_with(|ch: char| ch == '_' || ch.is_ascii_alphabetic())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn getopts(text: &str, scan: &ScanBudget<'_>) -> Option<Catalog> {
    let mut started = false;
    let mut closed = false;
    let mut found = Catalog::new();
    for item in scan.iter(text.lines().enumerate()) {
        let (index, line) = item.ok()?;
        let statement = line.trim_end();
        if statement.trim_start().starts_with('#') || statement.trim().is_empty() {
            continue;
        }
        if started {
            if statement.contains("getopts") {
                return None;
            }
            if statement == "done" {
                closed = true;
            }
            continue;
        }
        if matches!(statement, "set -e" | "set -eu" | "set -euo pipefail") {
            continue;
        }
        let literal = statement.strip_prefix("while getopts ")?;
        let (options, rest) = quoted(literal)?;
        let variable = rest.strip_suffix("; do")?.strip_prefix(' ')?;
        if !plain_identifier(variable) || secret_marker(options) {
            return None;
        }
        let mut letters = options
            .strip_prefix(':')
            .unwrap_or(options)
            .bytes()
            .peekable();
        while let Some(letter) = letters.next() {
            if !letter.is_ascii_alphabetic() {
                return None;
            }
            let takes_value = letters.next_if_eq(&b':').is_some();
            Parser::Getopts.insert(
                &mut found,
                format!("-{}", char::from(letter)),
                index as u32 + 1,
                takes_value,
            )?;
        }
        started = true;
    }
    (started && closed).then_some(found)
}

fn attr<'a, 'source>(
    tokens: &'a [Token<'source>],
    index: usize,
) -> Option<(&'a [Token<'source>], usize)> {
    let open = tokens.get(index + 1)?;
    if tokens.get(index)?.text != "#" || open.text != "[" {
        return None;
    }
    Some((tokens.get(index + 2..open.close)?, open.close + 1))
}

fn words(tokens: &[Token<'_>], expected: &[&str]) -> bool {
    tokens.len() == expected.len()
        && tokens.iter().zip(expected).all(|(token, &word)| {
            token.text == word
                && token.kind
                    == if plain_identifier(word) {
                        Kind::Word
                    } else {
                        Kind::Punct
                    }
        })
}

fn derive_kind(attr: &[Token<'_>], kind: &str, imported: bool) -> bool {
    if !attr
        .get(..2)
        .is_some_and(|part| words(part, &["derive", "("]))
        || attr.last().is_none_or(|token| token.text != ")")
    {
        return false;
    }
    let mut derives = attr[2..attr.len() - 1]
        .split(|token| token.text == ",")
        .peekable();
    let mut seen = false;
    while let Some(part) = derives.next() {
        if words(part, &["clap", "::", kind]) || (imported && words(part, &[kind])) {
            if seen {
                return false;
            }
            seen = true;
        } else if !(words(part, &["Debug"])
            || words(part, &["Clone"])
            || (part.is_empty() && derives.peek().is_none()))
        {
            return false;
        }
    }
    seen
}

fn clap_imported(tokens: &[Token<'_>], kind: &str, scan: &ScanBudget<'_>) -> Option<bool> {
    for item in scan.iter(tokens.iter().enumerate()) {
        let (i, token) = item.ok()?;
        if token.parent.is_some()
            || token.opaque
            || !tokens
                .get(i..i + 3)
                .is_some_and(|part| words(part, &["use", "clap", "::"]))
        {
            continue;
        }
        let Some(import) = tokens.get(i + 3) else {
            continue;
        };
        if import.text == kind {
            return Some(tokens.get(i + 4).is_some_and(|token| token.text == ";"));
        }
        if import.text == "{" {
            let names = tokens.get(i + 4..import.close)?;
            for part in scan.iter(names.split(|token| token.text == ",")) {
                if words(part.ok()?, &[kind]) {
                    return Some(true);
                }
            }
        }
    }
    Some(false)
}

fn clap(text: &str, scan: &ScanBudget<'_>) -> Option<Catalog> {
    let tokens = lex(text, scan.token().flag())?;
    let imports_parser = clap_imported(&tokens, "Parser", scan)?;
    let imports_subcommands = clap_imported(&tokens, "Subcommand", scan)?;
    let mut entry = None;
    let mut enums = BTreeMap::new();
    let mut inspected = 0;
    for item in scan.iter(tokens.iter().enumerate()) {
        let (index, token) = item.ok()?;
        if index < inspected || token.text != "#" || token.parent.is_some() || token.opaque {
            continue;
        }
        let (declaration, mut next) = attr(&tokens, index)?;
        let parser = derive_kind(declaration, "Parser", imports_parser);
        let subcommand = derive_kind(declaration, "Subcommand", imports_subcommands);
        if !parser && !subcommand {
            // Other top-level attribute forms may conditionally compile a parser.
            return None;
        }
        if attr(&tokens, next).is_some_and(|(a, _)| words(a, &["command"])) {
            next = attr(&tokens, next)?.1;
        }
        if tokens.get(next)?.text == "pub" {
            next += 1;
        }
        let item = tokens.get(next..next + 3)?;
        let expected = if parser { "struct" } else { "enum" };
        if !words(&item[..1], &[expected])
            || item[1].kind != Kind::Word
            || !plain_identifier(item[1].text)
            || !words(&item[2..], &["{"])
        {
            return None;
        }
        let body = tokens.get(next + 3..item[2].close)?;
        inspected = item[2].close + 1;
        if parser {
            if entry.replace(body).is_some() {
                return None;
            }
        } else if enums.insert(item[1].text, body).is_some() {
            return None;
        }
    }

    let mut found = Catalog::new();
    let body = entry?;
    let mut at = 0;
    let mut seen_commands = false;
    while at < body.len() {
        scan.charge_matches(1).ok()?;
        // Group indices point into the original token array. The known field
        // attributes are fixed literal token sequences.
        let field = body.get(at..at + 10)?;
        if words(&field[..7], &["#", "[", "arg", "(", "long", ")", "]"]) {
            let [name, colon, ty] = &field[7..] else {
                return None;
            };
            if colon.text != ":"
                || !plain_identifier(name.text)
                || !name
                    .text
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'_' || b.is_ascii_digit())
                || !matches!(
                    ty.text,
                    "bool"
                        | "String"
                        | "u8"
                        | "u16"
                        | "u32"
                        | "u64"
                        | "usize"
                        | "i8"
                        | "i16"
                        | "i32"
                        | "i64"
                        | "isize"
                )
            {
                return None;
            }
            if name.text.starts_with('_') || name.text.ends_with('_') || name.text.contains("__") {
                return None;
            }
            Parser::Clap.insert(
                &mut found,
                format!("--{}", name.text.replace('_', "-")),
                name.line,
                ty.text != "bool",
            )?;
        } else if !seen_commands
            && words(
                &field[..7],
                &["#", "[", "command", "(", "subcommand", ")", "]"],
            )
            && plain_identifier(field[7].text)
            && field[8].text == ":"
        {
            seen_commands = true;
            clap_commands(enums.remove(field[9].text)?, &mut found, scan)?;
        } else {
            return None;
        }
        at += 10;
        if at < body.len() {
            if body[at].text != "," {
                return None;
            }
            at += 1;
        }
    }
    Some(found)
}

fn clap_commands(body: &[Token<'_>], into: &mut Catalog, scan: &ScanBudget<'_>) -> Option<()> {
    let mut at = 0;
    while at < body.len() {
        scan.charge_matches(1).ok()?;
        if body
            .get(at..at + 4)
            .is_some_and(|group| words(group, &["#", "[", "command", "]"]))
        {
            at += 4;
        }
        let token = body.get(at)?;
        // Single Pascal-case words have one unambiguous default clap name.
        if token.kind != Kind::Word
            || !token.text.starts_with(|ch: char| ch.is_ascii_uppercase())
            || !token.text[1..].bytes().all(|b| b.is_ascii_lowercase())
        {
            return None;
        }
        Parser::Clap.insert(into, token.text.to_ascii_lowercase(), token.line, false)?;
        at += 1;
        if at < body.len() {
            if body[at].text != "," {
                return None;
            }
            at += 1;
        }
    }
    Some(())
}
