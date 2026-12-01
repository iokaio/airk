// SPDX-License-Identifier: Apache-2.0
//! Recognize bounded developer purposes using the coding and developer-work playbooks.
//!
//! Case authors can call [RequestIntents::recognize] on a prompt or read the same
//! projection from the hook's `PromptClues::situation`. Check the intent and
//! select its typed operands before applying the case's own proof requirements.

use super::{
    MAX_PROMPT_BYTES, cue, quoted_spans,
    request::{direct_clauses, reported},
    secret_marker, version_tag,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MAX_OPERANDS: usize = 16;
const MAX_OPERAND_BYTES: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Intent {
    Review,
    Document,
    Plan,
    Upgrade,
    Fix,
    Release,
    Handoff,
    Explain,
    Measure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperandKind {
    Path,
    Symbol,
    Version,
    Identifier,
}

/// A literal selector from the request. It still requires case-specific verification.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operand {
    Path(String),
    Symbol(String),
    Version(String),
    Identifier(String),
}

impl Operand {
    pub fn kind(&self) -> OperandKind {
        match self {
            Self::Path(_) => OperandKind::Path,
            Self::Symbol(_) => OperandKind::Symbol,
            Self::Version(_) => OperandKind::Version,
            Self::Identifier(_) => OperandKind::Identifier,
        }
    }

    pub fn value(&self) -> &str {
        match self {
            Self::Path(value)
            | Self::Symbol(value)
            | Self::Version(value)
            | Self::Identifier(value) => value,
        }
    }
}

/// Closed intent keys and bounded operands in prompt order within each intent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RequestIntents {
    intents: BTreeMap<Intent, Vec<Operand>>,
    paths: Vec<String>,
}

impl RequestIntents {
    pub fn recognize(prompt: &str) -> Self {
        let mut found = Self::default();
        if prompt.len() > MAX_PROMPT_BYTES
            || secret_marker(prompt)
            || prompt.contains("```")
            || prompt.contains("~~~")
        {
            return found;
        }
        for clause in direct_clauses(prompt)
            .into_iter()
            .filter(|clause| !reported(clause))
        {
            let tokens = tokens(clause);
            if tokens
                .iter()
                .any(|token| token.keyword().is_some_and(cue::negated))
            {
                continue;
            }
            let mut current = tokens.as_slice();
            while let Some((intent, object)) = direct_request(current) {
                let following = (0..object.len()).find(|&index| {
                    matches!(
                        object[index].keyword(),
                        Some("and" | "then" | "also" | "but")
                    ) && direct_request(&object[index + 1..]).is_some()
                });
                let (object, rest) = following.map_or((object, &[][..]), |index| {
                    (&object[..index], &object[index + 1..])
                });
                for token in object {
                    if path(token.value) {
                        push(&mut found.paths, token.value.to_owned());
                    }
                }
                if let Some(intent) = intent {
                    let operands = found.intents.entry(intent).or_default();
                    for (index, token) in object.iter().enumerate() {
                        let labelled = index > 0
                            && matches!(
                                object[index - 1].keyword(),
                                Some(
                                    "id" | "identifier"
                                        | "issue"
                                        | "ticket"
                                        | "branch"
                                        | "commit"
                                        | "setting"
                                        | "profile"
                                        | "flag"
                                        | "component"
                                )
                            );
                        if let Some(operand) = operand(token, labelled) {
                            push(operands, operand);
                        }
                    }
                }
                current = rest;
            }
        }
        found
    }

    pub fn has(&self, intent: Intent) -> bool {
        self.intents.contains_key(&intent)
    }

    pub fn has_operand(&self, intent: Intent, kind: OperandKind) -> bool {
        self.operands(intent)
            .iter()
            .any(|operand| operand.kind() == kind)
    }

    pub fn operands(&self, intent: Intent) -> &[Operand] {
        self.intents.get(&intent).map_or(&[], Vec::as_slice)
    }

    /// File selectors from positive direct clauses, including requests outside the intent catalog.
    /// A path-only action such as opening a file starts with an explicit file selector.
    pub fn paths(&self) -> &[String] {
        &self.paths
    }

    pub fn is_empty(&self) -> bool {
        self.intents.is_empty() && self.paths.is_empty()
    }

    pub(super) fn valid(&self) -> bool {
        self.paths.len() <= MAX_OPERANDS
            && self.paths.iter().all(|value| path(value))
            && self.intents.values().all(|operands| {
                operands.len() <= MAX_OPERANDS
                    && operands.iter().all(|item| {
                        let value = item.value();
                        let token = Token::new(value, true);
                        (item.kind() == OperandKind::Symbol && safe(value) && atom(value))
                            || operand(&token, false).as_ref() == Some(item)
                    })
            })
    }
}

fn push<T: PartialEq>(values: &mut Vec<T>, value: T) {
    if values.len() < MAX_OPERANDS && !values.contains(&value) {
        values.push(value);
    }
}

struct Token<'a> {
    value: &'a str,
    quoted: bool,
    normal: String,
}

impl<'a> Token<'a> {
    fn new(value: &'a str, quoted: bool) -> Self {
        Self {
            value,
            quoted,
            normal: cue::normalize(value),
        }
    }

    fn keyword(&self) -> Option<&str> {
        (!self.quoted).then_some(self.normal.as_str())
    }
}

fn tokens(clause: &str) -> Vec<Token<'_>> {
    fn bare<'a>(text: &'a str, out: &mut Vec<Token<'a>>) {
        out.extend(
            text.split(|ch: char| {
                ch.is_whitespace()
                    || matches!(
                        ch,
                        ',' | ';' | '?' | '!' | '(' | ')' | '[' | ']' | '{' | '}' | '—' | '–'
                    )
            })
            .map(|word| word.trim_end_matches(['.', ':']))
            .filter(|word| !word.is_empty())
            .map(|word| Token::new(word, false)),
        );
    }
    let mut out = Vec::new();
    let mut from = 0;
    for (start, end, value) in quoted_spans(clause) {
        bare(&clause[from..start], &mut out);
        out.push(Token::new(value, true));
        from = end;
    }
    bare(&clause[from..], &mut out);
    out
}

fn strip<'a, 's>(tokens: &'s [Token<'a>], words: &[&str]) -> Option<&'s [Token<'a>]> {
    let (prefix, remaining) = tokens.split_at_checked(words.len())?;
    prefix
        .iter()
        .zip(words)
        .all(|(token, word)| token.keyword() == Some(word))
        .then_some(remaining)
}

fn request_start<'a, 's>(mut tokens: &'s [Token<'a>]) -> &'s [Token<'a>] {
    if tokens
        .first()
        .is_some_and(|token| matches!(token.keyword(), Some("then" | "also")))
    {
        tokens = &tokens[1..];
    }
    tokens = strip(tokens, &["please"]).unwrap_or(tokens);
    for lead in [
        &["can", "you"][..],
        &["could", "you"],
        &["would", "you"],
        &["will", "you"],
        &["i", "need", "you", "to"],
        &["i", "want", "you", "to"],
        &["i'd", "like", "you", "to"],
        &["we", "need", "to"],
        &["help", "me"],
    ] {
        if let Some(rest) = strip(tokens, lead) {
            tokens = strip(rest, &["please"]).unwrap_or(rest);
            break;
        }
    }
    tokens
}

fn direct_request<'a, 's>(tokens: &'s [Token<'a>]) -> Option<(Option<Intent>, &'s [Token<'a>])> {
    let tokens = request_start(tokens);
    if let Some((intent, rest)) = opening(tokens) {
        return Some((Some(intent), rest));
    }
    [
        &["show", "me"][..],
        &["read", "through"],
        &["read"],
        &["open"],
        &["show"],
        &["view"],
    ]
    .into_iter()
    .find_map(|lead| {
        let rest = strip(tokens, lead)?;
        let object = strip(rest, &["the", "file"])
            .or_else(|| strip(rest, &["file"]))
            .or_else(|| strip(rest, &["the"]))
            .unwrap_or(rest);
        (object.first().is_some_and(|token| path(token.value)) && !statement_subject(object))
            .then_some((None, object))
    })
}

// An action word can also modify a declarative subject, as in “review notes”.
// A finite verb in the opening object phrase is evidence of that shape.
fn statement_subject(tokens: &[Token<'_>]) -> bool {
    let Some((first, rest)) = tokens.split_first() else {
        return false;
    };
    if matches!(
        first.keyword(),
        Some("whether" | "how" | "why" | "what" | "when" | "where")
    ) {
        return false;
    }
    rest.iter()
        .map(Token::keyword)
        .take_while(|word| {
            !matches!(
                word,
                Some(
                    "and"
                        | "or"
                        | "but"
                        | "in"
                        | "on"
                        | "for"
                        | "by"
                        | "to"
                        | "from"
                        | "with"
                        | "about"
                        | "after"
                        | "before"
                        | "that"
                )
            )
        })
        .any(|word| {
            matches!(
                word,
                Some(
                    "is" | "are"
                        | "was"
                        | "were"
                        | "has"
                        | "have"
                        | "had"
                        | "will"
                        | "can"
                        | "could"
                )
            )
        })
}

fn opening<'a, 's>(tokens: &'s [Token<'a>]) -> Option<(Intent, &'s [Token<'a>])> {
    let clauses = [
        (
            Intent::Review,
            &[
                "take a look at",
                "check against",
                "check whether",
                "look for regressions in",
                "give feedback on",
                "give me feedback on",
                "review",
                "re-review",
                "audit",
                "inspect",
                "fact-check",
                "check",
                "assess compatibility of",
                "which review comments still apply",
            ][..],
        ),
        (
            Intent::Document,
            &[
                "write a quickstart for",
                "write a guide for",
                "write the docs for",
                "write an example for",
                "write a runbook for",
                "draft a spec for",
                "draft a tutorial for",
                "add a glossary entry for",
                "update the docs for",
                "edit the documentation for",
                "write reference documentation for",
                "document",
                "define",
                "specify",
            ],
        ),
        (
            Intent::Plan,
            &[
                "plan an implementation for",
                "make a plan for",
                "sketch a plan for",
                "outline the work for",
                "outline the steps for",
                "estimate the scope of",
                "design a test matrix for",
                "prepare a qa strategy for",
                "sequence the work for",
                "break down the work for",
                "plan",
            ],
        ),
        (
            Intent::Upgrade,
            &[
                "write a migration guide for",
                "write an upgrade guide for",
                "what changes when upgrading",
                "how do we migrate",
                "how do i upgrade",
                "assess the upgrade from",
                "bump the dependency",
                "move from",
                "transition from",
                "upgrade",
                "migrate",
                "bump",
            ],
        ),
        (
            Intent::Fix,
            &[
                "trace the cause of",
                "get to the bottom of",
                "find the cause of",
                "find the first actionable error in",
                "figure out why",
                "why is",
                "why does",
                "reproduce the failure in",
                "write reproduction steps for",
                "troubleshoot",
                "diagnose",
                "fix",
                "repair",
                "debug",
                "triage",
            ],
        ),
        (
            Intent::Release,
            &[
                "draft release notes for",
                "write release notes for",
                "prepare release notes for",
                "write the changelog for",
                "summarize what shipped in",
                "prepare a release checklist for",
                "make a rollback plan for",
                "scope the release for",
                "what ships in",
                "what changed in",
                "release",
            ],
        ),
        (
            Intent::Handoff,
            &[
                "hand off",
                "write a handoff for",
                "prepare a handoff for",
                "draft a pr description for",
                "write a change summary for",
                "give me a status update on",
                "summarize readiness for",
                "assess release readiness for",
                "is it ready to ship",
                "what remains unverified for",
                "check release readiness for",
                "give me a go/no-go for",
                "handoff",
            ],
        ),
        (
            Intent::Explain,
            &[
                "explain how",
                "explain why",
                "how does",
                "how do",
                "what happens when",
                "what is the difference between",
                "walk me through",
                "describe the behavior of",
                "weigh the trade-offs between",
                "write a decision memo for",
                "explain",
                "compare",
            ],
        ),
        (
            Intent::Measure,
            &[
                "report what passed",
                "summarize the results for",
                "reconcile the numbers in",
                "reconcile the reports",
                "compare the benchmarks for",
                "explain the performance of",
                "assess capacity for",
                "quantify the impact of",
                "how much time does",
                "measure",
                "benchmark",
                "report",
            ],
        ),
    ];
    // A more specific phrase takes precedence over an overlapping single verb.
    clauses
        .into_iter()
        .flat_map(|(intent, phrases)| {
            phrases.iter().filter_map(move |phrase| {
                let words: Vec<_> = phrase.split_ascii_whitespace().collect();
                strip(tokens, &words).map(|rest| (words.len(), intent, rest))
            })
        })
        .max_by_key(|(size, _, _)| *size)
        .filter(|(size, _, rest)| *size > 1 || !statement_subject(rest))
        .map(|(_, intent, rest)| (intent, rest))
}

fn safe(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_OPERAND_BYTES
        && !secret_marker(value)
        && !value.chars().any(char::is_control)
}

fn path(value: &str) -> bool {
    if !safe(value) || value.contains("::") || value.starts_with("refs/") {
        return false;
    }
    let value = value
        .get(..2)
        .filter(|drive| drive.as_bytes()[0].is_ascii_alphabetic() && drive.ends_with(':'))
        .map_or(value, |_| &value[2..]);
    if value.starts_with("//") || value.starts_with(r"\\") {
        return false;
    }
    let relative = value
        .strip_prefix("./")
        .or_else(|| value.strip_prefix(r".\"))
        .unwrap_or_else(|| value.trim_start_matches(['/', '\\']));
    if relative
        .split(['/', '\\'])
        .any(|part| part.is_empty() || matches!(part, "." | ".."))
        || !relative
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b" /\\._-".contains(&byte))
    {
        return false;
    }
    let name = relative.rsplit(['/', '\\']).next().unwrap_or("");
    relative.contains(['/', '\\'])
        || matches!(
            name,
            "Dockerfile"
                | "Makefile"
                | "CODEOWNERS"
                | "LICENSE"
                | "README"
                | ".gitignore"
                | ".editorconfig"
        )
        || (!relative.contains(' ')
            && name.rsplit_once('.').is_some_and(|(_, ext)| {
                [
                    "rs", "go", "py", "rb", "md", "mdx", "rst", "txt", "toml", "lock", "json",
                    "jsonl", "yaml", "yml", "ini", "sh", "ps1", "bat", "cmd", "js", "mjs", "ts",
                    "tsx", "jsx", "css", "html", "svg", "xml", "c", "h", "cpp", "cs", "java", "kt",
                    "swift", "sql", "csv", "tsv", "log", "conf", "proto", "graphql", "snap",
                    "patch", "diff",
                ]
                .contains(&ext.to_ascii_lowercase().as_str())
            }))
}

fn atom(value: &str) -> bool {
    value
        .as_bytes()
        .first()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || *byte == b'_')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn operand(token: &Token<'_>, labelled: bool) -> Option<Operand> {
    let value = token.value.strip_suffix("()").unwrap_or(token.value);
    if !safe(value) {
        return None;
    }
    if version_tag(value)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-+".contains(&byte))
    {
        return Some(Operand::Version(value.to_owned()));
    }
    if path(value) {
        return Some(Operand::Path(value.to_owned()));
    }
    let segments = value.strip_prefix("::").unwrap_or(value);
    if ((value.contains("::") && segments.split("::").all(atom))
        || (value.contains('.') && value.split('.').all(atom))
        || (atom(value)
            && (value.contains('_')
                || value.bytes().skip(1).any(|b| b.is_ascii_uppercase())
                    && value.bytes().any(|b| b.is_ascii_lowercase())
                || token.value.ends_with("()"))))
        && !matches!(value, "I" | "API" | "URL")
    {
        return Some(Operand::Symbol(value.to_owned()));
    }
    let issue = value.split_once('-').is_some_and(|(prefix, number)| {
        !prefix.is_empty()
            && prefix.bytes().all(|b| b.is_ascii_uppercase())
            && !number.is_empty()
            && number.bytes().all(|b| b.is_ascii_digit())
    });
    let revision = (7..=40).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_hexdigit());
    let reference = value.starts_with("refs/") && super::valid_history_ref(value);
    if issue
        || revision
        || reference
        || ((token.quoted || labelled)
            && (atom(value)
                || value.starts_with("--") && value[2..].split('-').all(atom)
                || value.split('-').all(atom)))
    {
        return Some(Operand::Identifier(value.to_owned()));
    }
    None
}

#[cfg(test)]
mod tests;
