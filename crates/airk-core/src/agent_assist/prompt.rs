// SPDX-License-Identifier: Apache-2.0
//! Extract bounded ranking evidence locally before sending a hook event.
use super::hook::{MAX_PROMPT_NAME_BYTES, MAX_PROMPT_NAMES};
use serde::{Deserialize, Serialize};

const MAX_PROMPT_BYTES: usize = 8192;
const MAX_CLUES: usize = 8;
const SYMPTOMS: &[&str] = &[
    "access",
    "async",
    "bookmark",
    "cache",
    "cancel",
    "channel",
    "close",
    "connect",
    "connection",
    "crash",
    "cursor",
    "deadlock",
    "deadline",
    "decode",
    "disconnect",
    "dispose",
    "duplicate",
    "empty",
    "encode",
    "error",
    "exception",
    "failure",
    "freeze",
    "hang",
    "index",
    "invalid",
    "latency",
    "leak",
    "margin",
    "memory",
    "mismatch",
    "missing",
    "network",
    "overflow",
    "packet",
    "parse",
    "permission",
    "race",
    "rank",
    "read",
    "reconnect",
    "recover",
    "refused",
    "render",
    "request",
    "reset",
    "response",
    "restart",
    "restore",
    "retry",
    "save",
    "serialize",
    "shutdown",
    "slow",
    "socket",
    "stale",
    "stream",
    "timeout",
    "truncated",
    "unexpected",
    "write",
];
const ERRORS: &[&str] = &[
    "access denied",
    "connection refused",
    "connection reset",
    "not found",
    "out of memory",
    "permission denied",
    "timed out",
    "unexpected end",
    "invalid argument",
    "broken pipe",
];
const CONSTRAINTS: &[(&str, &str)] = &[
    ("offline", "offline"),
    ("read only", "read only"),
    ("read-only", "read only"),
    ("no network", "offline"),
    ("without network", "offline"),
    ("backward compatible", "compatibility"),
    ("backwards compatible", "compatibility"),
    ("no new dependencies", "no dependencies"),
    ("without new dependencies", "no dependencies"),
    ("public api", "public api"),
    ("windows", "windows"),
    ("linux", "linux"),
    ("macos", "macos"),
];
const INTENTS: &[&str] = &[
    "fix",
    "trace",
    "test",
    "explain",
    "implement",
    "investigate",
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PromptClues {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub identifiers: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub symptoms: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intent: Option<String>,
}

impl PromptClues {
    pub fn is_empty(&self) -> bool {
        self.terms().next().is_none()
    }

    pub fn terms(&self) -> impl Iterator<Item = &str> {
        self.identifiers
            .iter()
            .chain(&self.errors)
            .chain(&self.symptoms)
            .chain(&self.constraints)
            .chain(self.intent.iter())
            .map(String::as_str)
    }

    pub fn valid(&self) -> bool {
        [
            &self.identifiers,
            &self.errors,
            &self.symptoms,
            &self.constraints,
        ]
        .into_iter()
        .all(|group| group.len() <= MAX_CLUES)
            && self
                .identifiers
                .iter()
                .all(|s| code_name(s) && !secret_marker(s))
            && self
                .errors
                .iter()
                .all(|s| error_code(s) || ERRORS.contains(&s.as_str()))
            && self.symptoms.iter().all(|s| SYMPTOMS.contains(&s.as_str()))
            && self
                .constraints
                .iter()
                .all(|s| CONSTRAINTS.iter().any(|(_, clue)| s == clue))
            && self
                .intent
                .as_deref()
                .is_none_or(|intent| INTENTS.contains(&intent))
    }
}

fn add(group: &mut Vec<String>, word: &str, max: usize) {
    if group.len() < max && !group.iter().any(|existing| existing == word) {
        group.push(word.to_owned());
    }
}

fn secret_marker(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "password",
        "passwd",
        "passphrase",
        "secret",
        "credential",
        "api key",
        "api-key",
        "api_key",
        "apikey",
        "access key",
        "access_key",
        "private key",
        "privatekey",
        "private_key",
        "client_id",
        "bearer",
        "access token",
        "refresh token",
        "auth token",
        "token:",
        "authorization:",
        "bearer ",
        "token=",
        "token:",
        "token is",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "sk_live_",
        "sk_test_",
        "rk_live_",
        "rk_test_",
        "xoxp-",
        "xoxa-",
        "xapp-",
        "akia",
        "sk-",
        "xoxb-",
        "-----begin",
        "ssh-rsa ",
        "://",
        "eyj",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

pub(super) fn code_name(word: &str) -> bool {
    let bytes = word.as_bytes();
    (3..=MAX_PROMPT_NAME_BYTES.min(80)).contains(&bytes.len())
        && !secret_marker(word)
        && (!word.contains(':')
            || word
                .split("::")
                .all(|part| !part.is_empty() && !part.contains(':')))
        && bytes.first().is_some_and(u8::is_ascii_alphabetic)
        && bytes.iter().filter(|b| b.is_ascii_digit()).count() <= 4
        && !(word.len() >= 16 && word.bytes().all(|b| b.is_ascii_hexdigit()))
        && !(word.len() >= 24
            && word.bytes().all(|b| b.is_ascii_alphanumeric())
            && word.bytes().any(|b| b.is_ascii_digit()))
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || b"/._:-".contains(b))
        && !word.contains("..")
        && !word.contains("//")
        && !word.contains(":\\")
        && (word.contains(['/', '.', '_'])
            || word.contains("::")
            || bytes.iter().skip(1).any(u8::is_ascii_uppercase)
                && bytes.iter().any(u8::is_ascii_lowercase))
}

fn error_code(word: &str) -> bool {
    let digits = word.trim_start_matches(|c: char| c.is_ascii_uppercase());
    ["E", "CS", "MSB", "NETSDK", "NU", "TS", "HTTP", "ORA"]
        .iter()
        .any(|prefix| word.strip_prefix(prefix) == Some(digits))
        && (2..=6).contains(&digits.len())
        && digits.bytes().all(|b| b.is_ascii_digit())
        || word
            .strip_prefix("0x")
            .is_some_and(|s| s.len() == 8 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Preserve client spelling of safe code identifiers and relative paths; error phrases, symptoms,
/// constraints and intent use a closed vocabulary. A credential-bearing prompt gives no clues.
pub fn extract_prompt(prompt: &str) -> (Vec<String>, PromptClues) {
    let mut names = Vec::new();
    let mut clues = PromptClues::default();
    if prompt.len() > MAX_PROMPT_BYTES
        || secret_marker(prompt)
        || prompt.contains("```")
        || prompt.contains("~~~")
    {
        return (names, clues);
    }
    let lower = prompt.to_ascii_lowercase();
    let normalized = lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let searchable = format!(" {normalized} ");
    for error in ERRORS {
        if searchable.contains(&format!(" {error} ")) {
            add(&mut clues.errors, error, MAX_CLUES);
        }
    }
    for (phrase, clue) in CONSTRAINTS {
        if searchable.contains(&format!(" {phrase} ")) {
            add(&mut clues.constraints, clue, MAX_CLUES);
        }
    }
    for word in normalized.split_whitespace() {
        if SYMPTOMS.contains(&word) {
            add(&mut clues.symptoms, word, MAX_CLUES);
        }
    }
    // Infer a task kind only from a leading direction, rather than from a code name or quoted text.
    let mut first = normalized.split_whitespace();
    let mut verb = first.next();
    if verb == Some("please") {
        verb = first.next();
    }
    clues.intent = verb.filter(|v| INTENTS.contains(v)).map(str::to_owned);

    let mut quote = None;
    for token in prompt.split_whitespace() {
        // Quoted arbitrary payloads are not identifiers. Approved error vocabulary
        // above is still recognized inside quotes, without copying the quotation.
        if let Some(end) = quote {
            if token.contains(end) {
                quote = None
            }
            continue;
        }
        if let Some(code) = token
            .strip_prefix('`')
            .and_then(|rest| rest.strip_suffix('`'))
        {
            if code_name(code) {
                add(&mut names, code, MAX_PROMPT_NAMES);
                add(&mut clues.identifiers, code, MAX_CLUES);
            }
            continue;
        }
        if let Some((start, mark)) = token.char_indices().find(|(i, c)| {
            matches!(c, '\'' | '"' | '`' | '“' | '‘')
                && (*i == 0 || !token[..*i].ends_with(char::is_alphanumeric))
        }) {
            let end = match mark {
                '“' => '”',
                '‘' => '’',
                _ => mark,
            };
            if !token[start + mark.len_utf8()..].contains(end) {
                quote = Some(end)
            }
            continue;
        }
        if token.contains(['@', '=', '\\', '$']) {
            continue;
        }
        let word = token.trim_matches(|c: char| "`'\"()[]{}<>,;!?.".contains(c));
        let word = word.trim_end_matches(':');
        if error_code(word) {
            add(&mut clues.errors, word, MAX_CLUES);
        }
        if code_name(word) {
            add(&mut names, word, MAX_PROMPT_NAMES);
            add(&mut clues.identifiers, word, MAX_CLUES);
        }
    }
    (names, clues)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_assist::{
        hook::HookClient,
        session::{Policy, SessionKey, Sessions},
    };

    #[test]
    fn prompt_clues_are_bounded_and_exclude_sensitive_values() {
        let (_, clues) = extract_prompt(
            "Fix TcpChannel.cs: fetch Header_Builder offline after CS1234 and 'connection refused'; restore margin.",
        );
        assert!(clues.valid());
        assert_eq!(clues.intent.as_deref(), Some("fix"));
        assert!(clues.identifiers.iter().any(|s| s == "Header_Builder"));
        assert!(clues.errors.iter().any(|s| s == "connection refused"));
        assert!(clues.errors.iter().any(|s| s == "CS1234"));
        assert_eq!(clues.constraints, ["offline"]);
        assert!(clues.symptoms.iter().any(|s| s == "restore"));
        let encoded = serde_json::to_string(&clues).unwrap();
        assert!(!encoded.contains("fetch"));
        for prompt in [
            "Token is Foo_Bar",
            "password:\nMySuperToken",
            "Authorization: Bearer foo.Bar",
            "See https://internal.local/?key=abc",
            "explicit api key is MyValue",
            "identifier from \"the arbitrary Confidential_Value payload\"",
            "field=NeverShareThis",
            "contact person@example.org",
            "issue at C:\\Users\\alice\\Foo_Bar",
            "aCD3398d390f2c339074bfe152e0",
        ] {
            let (names, clues) = extract_prompt(prompt);
            assert!(names.is_empty(), "{prompt}");
            assert!(clues.identifiers.is_empty(), "{prompt}");
        }
        for value in [
            "C:/Users/private.name",
            "/etc/account_info",
            "gho_AbCdEf",
            "xoxp-FooBar",
            "sk_live_TestValue",
            "aCD3398d390f2c339074bfe152e0",
            "J2k9PsF0e3Q8v4M267dB32rZ",
        ] {
            assert!(!code_name(value), "{value}");
            assert!(extract_prompt(value).0.is_empty(), "{value}");
            assert!(
                !PromptClues {
                    identifiers: vec![value.into()],
                    ..Default::default()
                }
                .valid()
            );
        }
        for text in [
            "'prose HiddenValue here'",
            "`prose HiddenValue here`",
            "“prose HiddenValue here”",
        ] {
            assert!(extract_prompt(text).0.is_empty(), "{text}");
        }
        assert_eq!(extract_prompt("Don't retry WriteQueue").0, ["WriteQueue"]);
        assert_eq!(
            extract_prompt("Read `src/Net/SocketFactory.cs`").0,
            ["src/Net/SocketFactory.cs"]
        );
        let big = "SomeName ".repeat(1200);
        assert_eq!(extract_prompt(&big), (vec![], PromptClues::default()));
        let many = (0..100)
            .map(|i| format!("Type_{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        let (names, clues) = extract_prompt(&many);
        assert_eq!(names.len(), MAX_PROMPT_NAMES);
        assert_eq!(clues.identifiers.len(), MAX_CLUES);
        let mut invalid = clues;
        invalid.symptoms.push("arbitrary free form text".into());
        assert!(!invalid.valid());
    }

    #[test]
    fn a_new_turn_clears_previous_clues_and_the_saved_record_omits_them() {
        let key = SessionKey {
            client: HookClient::ClaudeCode,
            session: "turns".into(),
            agent: None,
        };
        let mut sessions = Sessions::default();
        sessions.observe(&Policy::default(), &key, "/work", 100);
        let (_, first) = extract_prompt("Fix SocketFactory timeout");
        sessions.set_clues(&key, &first);
        let saved = serde_json::to_string(&sessions.persisted()).unwrap();
        assert!(!saved.contains("SocketFactory") && !saved.contains("timeout"));
        sessions.prompt(&key);
        assert!(
            sessions
                .get(&key)
                .unwrap()
                .working
                .as_ref()
                .unwrap()
                .clues
                .is_empty()
        );
        let (_, second) = extract_prompt("Trace FileWriter failure");
        sessions.set_clues(&key, &second);
        let latest = &sessions.get(&key).unwrap().working.as_ref().unwrap().clues;
        assert_eq!(latest.identifiers, ["FileWriter"]);
    }
}

#[cfg(test)]
mod source_grounding_study;
