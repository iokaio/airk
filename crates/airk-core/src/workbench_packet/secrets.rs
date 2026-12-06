// SPDX-License-Identifier: Apache-2.0
//! Conservative, bounded tests over the bytes that an evidence item would disclose.

use super::{EvidenceOrigin, SecretRule};

const SENSITIVE_NAMES: &[&str] = &[".env", ".netrc", ".npmrc", "id_rsa", "id_ed25519"];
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

/// Withhold a complete bounded diagnostic that may disclose credentials.
/// A value can include escaped JSON, a cookie list, or adjacent opaque values.
pub fn redact_agent_diagnostic(text: &str) -> Option<&'static str> {
    // Check for spellings assembled with invisible formatting before display
    // strips those characters. Whitespace remains a delimiter between words.
    let lower: String = text
        .chars()
        .filter(|&c| (!c.is_control() || c.is_whitespace())
            && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'))
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let sensitive = detect_secret_text(text).is_some()
        || detect_fields(std::slice::from_ref(&lower)).is_some()
        || lower.contains("://")
        || [
            "bearer ",
            "device code",
            "verification code",
            "one-time code",
            "authorization code",
            "api key",
            "access token",
            "refresh token",
            "session token",
            "password",
            "device_code",
            "verification_code",
            "authorization_code",
            "eyj",
            "aiza",
            "xai-",
            "ya29.",
        ]
        .iter()
        .any(|marker| lower.contains(marker))
        || lower
            .split(|c: char| !(c.is_ascii_alphanumeric() || "-_".contains(c)))
            .any(|part| part.len() >= 40 && part.bytes().any(|byte| byte.is_ascii_digit()));
    sensitive.then_some("[Sensitive diagnostic withheld]")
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
    text.match_indices(['=', ':']).any(|(at, _)| {
        let end = text[..at].trim_end();
        let end = end.strip_suffix(['"', '\'']).unwrap_or(end);
        let name = last_identifier(end);
        name.split(['_', '-'])
            .any(|part| KEY_PARTS.contains(&part) || COMPOUND_KEYS.contains(&part))
            || (matches!(name, "id" | "identifier")
                && matches!(
                    last_identifier(end[..end.len() - name.len()].trim_end()),
                    "session" | "credential"
                ))
    })
}

fn last_identifier(text: &str) -> &str {
    text.rsplit(|c: char| !c.is_ascii() || !identifier(c as u8))
        .next()
        .unwrap_or_default()
}
