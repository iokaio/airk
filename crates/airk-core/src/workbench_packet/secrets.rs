// SPDX-License-Identifier: Apache-2.0
//! Conservative, bounded tests over the bytes that an evidence item would disclose.

use super::{EvidenceOrigin, SecretRule};
use std::{borrow::Cow, ops::Range, sync::LazyLock};

const SENSITIVE_NAMES: &[&str] = &[".env", ".netrc", ".npmrc", "id_rsa", "id_ed25519"];
const KEYS: &[&str] = &[
    "password",
    "passwd",
    "passphrase",
    "secret",
    "api_key",
    "api-key",
    "apikey",
    "access_key",
    "access_token",
    "refresh_token",
    "auth_token",
    "client_secret",
    "private_key",
    "authorization",
    "x-api-key",
];

const KEY_PARTS: &[&str] = &[
    "credential",
    "credentials",
    "token",
    "tokens",
    "cookie",
    "cookies",
    "session",
    "sessions",
    "password",
    "passwords",
    "key",
    "keys",
    "secret",
    "secrets",
    "passwd",
    "passphrase",
    "authorization",
];
const COMPOUND_KEYS: &[&str] = &[
    "apikey",
    "accesstoken",
    "refreshtoken",
    "authtoken",
    "clientsecret",
    "privatekey",
    "sessionid",
    "sessionkey",
    "sessiontoken",
    "sessioncookie",
    "setcookie",
    "credentialid",
];
const PREFIXES: &[&str] = &[
    "github_pat_",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "sk-",
    "sk_live_",
    "sk_test_",
    "rk_live_",
    "rk_test_",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "xapp-",
    "akia",
];

pub(super) fn detect(origin: &EvidenceOrigin, text: &str) -> Option<SecretRule> {
    let EvidenceOrigin::Source(origin) = origin else {
        return detect_secret_text(text);
    };
    let path = origin.source_relative_path.to_ascii_lowercase();
    if sensitive_path(&path) {
        return Some(SecretRule::SensitivePath);
    }
    let fields = [
        text.to_ascii_lowercase(),
        path,
        origin.publication.collection.to_ascii_lowercase(),
    ];
    detect_fields(&fields)
}

fn sensitive_path(path: &str) -> bool {
    let filename = path.rsplit('/').next().unwrap_or_default();
    SENSITIVE_NAMES.contains(&filename)
        || filename.starts_with(".env.")
        || filename.ends_with(".pem")
        || filename.ends_with(".key")
}

/// Screen a retained excerpt when its record has a source-relative locator.
pub fn detect_secret_source(path: &str, text: &str) -> Option<SecretRule> {
    let path = path.to_ascii_lowercase();
    if sensitive_path(&path) {
        return Some(SecretRule::SensitivePath);
    }
    detect_fields(&[text.to_ascii_lowercase(), path])
}

/// Apply the 1B text rules to already bounded text without an indexed origin.
pub fn detect_secret_text(text: &str) -> Option<SecretRule> {
    detect_fields(&[text.to_ascii_lowercase()])
}

const REDACTED: &str = "[redacted]";

static DIAGNOSTIC_URL: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r#"(?i)[a-z][a-z0-9+.-]*://[^\s<>"'\x60]+"#).expect("URL pattern")
});

/// Keep path separators only within ordinary HTTP(S) links in retained decision text.
pub(crate) fn decision_text_has_local_path(text: &str) -> bool {
    if text.contains('\\') {
        return true;
    }
    let mut start = 0;
    for url in DIAGNOSTIC_URL.find_iter(text) {
        let (scheme, rest) = url.as_str().split_once("://").expect("matched URL");
        if text[start..url.start()].contains('/')
            || !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
            || rest.split(['/', '?', '#']).next().is_none_or(str::is_empty)
        {
            return true;
        }
        start = url.end();
    }
    text[start..].contains('/')
}

/// Mask credential values in bounded diagnostics and preserve their guidance.
pub fn redact_agent_diagnostic(text: &str) -> Cow<'_, str> {
    let invisible = |c: char| {
        (c.is_control() && !c.is_whitespace())
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let text = if text.chars().any(invisible) {
        Cow::Owned(text.chars().filter(|&c| !invisible(c)).collect())
    } else {
        Cow::Borrowed(text)
    };
    let lower = text.to_ascii_lowercase();
    let mut ranges = Vec::new();
    let mut urls = DIAGNOSTIC_URL.find_iter(&text).peekable();
    for (at, delimiter) in lower.match_indices(['=', ':']) {
        while urls.peek().is_some_and(|url| at >= url.end()) {
            let url = urls.next().expect("peeked URL");
            url_credentials(url.as_str(), url.start(), &mut ranges);
        }
        if urls.peek().is_some_and(|url| at >= url.start()) {
            continue;
        }
        if diagnostic_assignment(&lower[..at]).is_some() {
            ranges.extend(value_range(&text, at + delimiter.len(), true));
        }
    }
    for url in urls {
        url_credentials(url.as_str(), url.start(), &mut ranges);
    }
    recognizable_credentials(&text, &lower, &mut ranges);
    if ranges.is_empty() {
        return text;
    }

    ranges.sort_unstable_by_key(|range| range.start);
    let mut output = String::new();
    let mut copied = 0;
    for range in ranges {
        if range.start >= copied {
            output.push_str(&text[copied..range.start]);
            output.push_str(REDACTED);
        }
        copied = copied.max(range.end);
    }
    output.push_str(&text[copied..]);
    if output == text {
        text
    } else {
        Cow::Owned(output)
    }
}

fn value_range(text: &str, from: usize, assignment: bool) -> Option<Range<usize>> {
    let line = text[from..].split(['\r', '\n']).next().unwrap_or_default();
    let value = line.trim_start();
    let start = from + line.len() - value.len();
    let first = value.chars().next()?;
    if matches!(first, '"' | '\'') {
        let quoted = &text[start..];
        let mut escaped = false;
        for (offset, c) in quoted.char_indices().skip(1) {
            if c == first && !escaped {
                return (offset > 1).then_some(start + 1..start + offset);
            }
            escaped = c == '\\' && !escaped;
        }
        return (quoted.len() > 1).then_some(start + 1..text.len());
    }
    let marker_len = if value.starts_with(REDACTED) {
        REDACTED.len()
    } else {
        0
    };
    let json_field = assignment
        && text[..from]
            .strip_suffix(':')
            .is_some_and(|key| key.trim_end().ends_with('"'));
    let size = if json_field && marker_len > 0 {
        marker_len
    } else if json_field || marker_len == 0 && matches!(first, '{' | '[') {
        let mut json =
            serde_json::Deserializer::from_str(&text[start..]).into_iter::<serde::de::IgnoredAny>();
        if json.next().is_some_and(|item| item.is_ok()) {
            json.byte_offset()
        } else {
            value.len()
        }
    } else if assignment {
        field_value_end(value)
    } else {
        value[marker_len..]
            .find([',', ';', ')', ']', '}', '!'])
            .map_or(value.len(), |end| marker_len + end)
    };
    let size = text[start..start + size]
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace())
        .len();
    (size > 0).then_some(start..start + size)
}

fn field_value_end(line: &str) -> usize {
    static PARAMETER_LIST: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"^(?:[A-Za-z][\w-]*[ \t]+)?[A-Za-z_][\w.-]*[ \t]*=")
            .expect("credential parameter list pattern")
    });
    static NEXT_FIELD: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"^[A-Za-z_][\w.-]*[ \t]*([=:])").expect("diagnostic field pattern")
    });
    // Equals assignments in a parameter list or after a comma can belong to
    // the credential payload. Keep masking through those ambiguous boundaries.
    let parameter_list = PARAMETER_LIST.is_match(line);
    let mut quote = None;
    let mut escaped = false;
    for (at, c) in line.char_indices() {
        if let Some(open) = quote {
            if c == open && !escaped {
                quote = None;
            }
            escaped = c == '\\' && !escaped;
        } else if matches!(c, '"' | '\'') {
            quote = Some(c);
        } else if at > 0 && matches!(c, ' ' | '\t' | ',' | ';') {
            let tail = &line[at + c.len_utf8()..];
            let next = tail.trim_start();
            if c == ','
                && ["then ", "and then ", "please "].iter().any(|prefix| {
                    next.get(..prefix.len())
                        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
                })
            {
                return at;
            }
            if let Some(field) = NEXT_FIELD.captures(next)
                && let Some(delimiter) = field.get(1)
                && (delimiter.as_str() == ":"
                    || !parameter_list && c != ',' && !line[..at].trim_end().ends_with(','))
                && !next[delimiter.end()..].starts_with("//")
            {
                return at;
            }
        }
    }
    line.len()
}

fn url_credentials(url: &str, offset: usize, ranges: &mut Vec<Range<usize>>) {
    let url = url.trim_end_matches([',', '.', ';', '!', ')']);
    let Some((scheme, rest)) = url.split_once("://") else {
        return;
    };
    let host_at = scheme.len() + 3;
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    if let Some(at) = rest[..authority_end].rfind('@')
        && at > 0
    {
        ranges.push(offset + host_at..offset + host_at + at);
    }
    let suffix = &rest[authority_end..];
    let Some(query_at) = suffix.find(['?', '#']) else {
        return;
    };
    let mut cursor = host_at + authority_end + query_at + 1;
    for field in url[cursor..].split(['&', ';', '#']) {
        if let Some((key, value)) = field.split_once('=')
            && !value.is_empty()
            && url_credential_key(key)
        {
            let value_at = offset + cursor + key.len() + 1;
            ranges.push(value_at..value_at + value.len());
        }
        cursor += field.len() + 1;
    }
}

fn url_credential_key(key: &str) -> bool {
    let mut decoded = String::with_capacity(key.len());
    let mut index = 0;
    while index < key.len() {
        let current = key.as_bytes()[index];
        if current == b'%'
            && let Some(hex) = key.get(index + 1..index + 3)
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            decoded.push(char::from(byte).to_ascii_lowercase());
            index += 3;
        } else {
            decoded.push(
                char::from(if current == b'+' { b' ' } else { current }).to_ascii_lowercase(),
            );
            index += 1;
        }
    }
    diagnostic_assignment(&decoded).is_some()
        || matches!(
            decoded.as_str(),
            "code" | "sig" | "signature" | "x-amz-signature"
        )
}

fn recognizable_credentials(text: &str, lower: &str, ranges: &mut Vec<Range<usize>>) {
    for marker in [
        "access token ",
        "refresh token ",
        "session token ",
        "token ",
        "api key ",
        "password ",
        "credential ",
        "credentials ",
        "secret ",
        "client secret ",
        "passphrase ",
        "pin ",
        "auth code ",
    ] {
        for (at, _) in lower.match_indices(marker) {
            let start = at + marker.len();
            let tail = lower[start..]
                .trim_start_matches(|c: char| c.is_whitespace() && !matches!(c, '\r' | '\n'));
            let value = tail.strip_prefix("is ").unwrap_or(tail);
            let value_at = lower.len() - value.len();
            if (at == 0 || !identifier(lower.as_bytes()[at - 1]))
                && !tail.starts_with(['=', ':'])
                && let Some(range) = value_range(text, value_at, false)
            {
                let first = lower[range.clone()]
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
                    .next()
                    .unwrap_or_default();
                if !matches!(
                    first,
                    "manager"
                        | "reset"
                        | "policy"
                        | "field"
                        | "required"
                        | "expired"
                        | "invalid"
                        | "missing"
                        | "in"
                        | "from"
                        | "to"
                        | "for"
                        | "is"
                ) {
                    ranges.push(range);
                }
            }
        }
    }
    static OPAQUE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"[A-Za-z0-9_-]{40,}").expect("opaque identifier pattern")
    });
    for token in OPAQUE.find_iter(text) {
        if token.as_str().bytes().any(|byte| byte.is_ascii_digit()) {
            ranges.push(token.range());
        }
    }

    for marker in [
        "device code ",
        "verification code ",
        "one-time code ",
        "authorization code ",
        "bearer ",
    ] {
        for (at, _) in lower.match_indices(marker) {
            if (at == 0 || !identifier(lower.as_bytes()[at - 1]))
                && let Some(range) = value_range(text, at + marker.len(), false)
                && text[range.clone()]
                    .bytes()
                    .any(|b| b.is_ascii_digit() || b == b'-')
            {
                ranges.push(range);
            }
        }
    }
    for prefix in PREFIXES
        .iter()
        .copied()
        .chain(["eyj", "aiza", "xai-", "ya29."])
    {
        for (at, _) in lower.match_indices(prefix) {
            if at == 0 || !identifier(lower.as_bytes()[at - 1]) {
                let after = at + prefix.len();
                let length = text[after..]
                    .bytes()
                    .take_while(|&byte| identifier(byte) || byte == b'.')
                    .count();
                let token = text[after..after + length].trim_end_matches('.');
                if token.len() >= 16 {
                    ranges.push(at..after + token.len());
                }
            }
        }
    }

    static PRIVATE_KEY: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?is)-----BEGIN [A-Z ]*PRIVATE KEY-----(.*?)(?:-----END [A-Z ]*PRIVATE KEY-----|\z)",
        )
        .expect("private key pattern")
    });
    for matched in PRIVATE_KEY.captures_iter(text) {
        if let Some(payload) = matched.get(1) {
            let inner = payload.as_str().trim();
            if !inner.is_empty() {
                let start =
                    payload.start() + payload.as_str().len() - payload.as_str().trim_start().len();
                ranges.push(start..start + inner.len());
            }
        }
    }
}

fn detect_fields(fields: &[String]) -> Option<SecretRule> {
    if fields
        .iter()
        .any(|field| field.contains("private key-----"))
    {
        return Some(SecretRule::PrivateKeyMarker);
    }
    if fields.iter().any(|field| credential_key(field)) {
        return Some(SecretRule::CredentialKey);
    }
    fields
        .iter()
        .any(|field| {
            PREFIXES.iter().any(|prefix| {
                matches_after(field, prefix, |tail| {
                    tail.as_bytes()
                        .get(..16)
                        .is_some_and(|bytes| bytes.iter().copied().all(identifier))
                })
            })
        })
        .then_some(SecretRule::CredentialPrefix)
}

fn matches_after(text: &str, marker: &str, test: impl Fn(&str) -> bool) -> bool {
    text.match_indices(marker).any(|(position, _)| {
        (position == 0 || !identifier(text.as_bytes()[position - 1]))
            && test(&text[position + marker.len()..])
    })
}

fn identifier(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
}

fn credential_key(text: &str) -> bool {
    const SUFFIXES: &[&str] = &["_api_key", "_token", "_secret", "_password", "_private_key"];
    text.match_indices(['=', ':']).any(|(at, _)| {
        let end = text[..at].trim_end_matches([' ', '\t']);
        let end = end.strip_suffix(['"', '\'']).unwrap_or(end);
        let name = end
            .rsplit(|c: char| !c.is_ascii() || !identifier(c as u8))
            .next()
            .unwrap_or_default();
        KEYS.contains(&name) || SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
    })
}

fn assignment_words(before: &str) -> (&str, &str) {
    let end = before.trim_end();
    let end = end.strip_suffix(['"', '\'']).unwrap_or(end);
    let name = last_identifier(end);
    let previous = last_identifier(end[..end.len() - name.len()].trim_end());
    (previous, name)
}

fn diagnostic_credential_assignment(before: &str) -> Option<&str> {
    let (previous, name) = assignment_words(before);
    (name
        .split(['_', '-'])
        .any(|part| KEY_PARTS.contains(&part) || COMPOUND_KEYS.contains(&part))
        || (matches!(name, "id" | "identifier") && matches!(previous, "session" | "credential")))
    .then_some(name)
}

fn diagnostic_assignment(before: &str) -> Option<&str> {
    diagnostic_credential_assignment(before).or_else(|| {
        let (previous, name) = assignment_words(before);
        (matches!(
            name,
            "device_code"
                | "verification_code"
                | "authorization_code"
                | "one_time_code"
                | "auth_code"
                | "auth-code"
                | "authcode"
                | "pin"
        ) || (name == "code"
            && matches!(
                previous,
                "device" | "verification" | "authorization" | "one-time" | "auth"
            )))
        .then_some(name)
    })
}

fn last_identifier(text: &str) -> &str {
    text.rsplit(|c: char| !c.is_ascii() || !identifier(c as u8))
        .next()
        .unwrap_or_default()
}
