// SPDX-License-Identifier: Apache-2.0
//! One-use, process-local capability for a verified hook's background Focus read.
//! The request on the ordinary tool corridor carries only a random nonce, never prompt clues.
use airk_core::agent_assist::{CoveringTests, hook::PromptClues};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

struct Grant {
    path: String,
    publication: String,
    hash: String,
    query: String,
    expires: Instant,
}
static GRANTS: LazyLock<Mutex<HashMap<String, Grant>>> = LazyLock::new(Default::default);

pub struct Permit(String);
impl Permit {
    pub fn token(&self) -> &str {
        &self.0
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        if let Ok(mut grants) = GRANTS.lock() {
            grants.remove(&self.0);
        }
    }
}

pub fn issue(
    path: &str,
    publication: &str,
    target_hash: &str,
    clues: &PromptClues,
) -> Option<Permit> {
    if path.is_empty()
        || path.len() > 4096
        || publication.is_empty()
        || publication.len() > 512
        || target_hash.len() != 64
        || !clues.valid()
        || clues.is_empty()
    {
        return None;
    }
    let query = clues.terms().collect::<Vec<_>>().join(" ");
    if query.len() > 512 {
        return None;
    }
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).ok()?;
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let now = Instant::now();
    let mut grants = GRANTS.lock().ok()?;
    grants.retain(|_, grant| grant.expires > now);
    if grants.len() >= 32 || grants.contains_key(&token) {
        return None;
    }
    grants.insert(
        token.clone(),
        Grant {
            path: path.into(),
            publication: publication.into(),
            hash: target_hash.into(),
            query,
            expires: now + Duration::from_secs(5),
        },
    );
    Some(Permit(token))
}

pub(super) fn consume(token: &str, reply: &CoveringTests) -> Option<String> {
    take(
        token,
        &reply.target.path,
        reply.hook_publication.as_deref()?,
        reply.target_hash.as_deref()?,
    )
}

fn take(token: &str, path: &str, publication: &str, hash: &str) -> Option<String> {
    if token.len() != 64 {
        return None;
    }
    let grant = GRANTS.lock().ok()?.remove(token)?;
    (grant.expires > Instant::now()
        && grant.path == path
        && grant.publication == publication
        && grant.hash == hash)
        .then_some(grant.query)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fabricated_spent_foreign_expired_and_cancelled_hook_permits_never_score() {
        let hash = "a".repeat(64);
        let (_, clues) =
            airk_core::agent_assist::hook::extract_prompt("Fix the TimeoutError in TcpChannel");
        let make = || issue("src/a", "publication", &hash, &clues).unwrap();
        assert!(take(&"0".repeat(64), "src/a", "publication", &hash).is_none());
        let permit = make();
        assert!(take(permit.token(), "src/a", "publication", &hash).is_some());
        assert!(take(permit.token(), "src/a", "publication", &hash).is_none());
        for (path, publication, digest) in [
            ("src/b", "publication", hash.as_str()),
            ("src/a", "new", hash.as_str()),
            ("src/a", "publication", "wrong"),
        ] {
            assert!(take(make().token(), path, publication, digest).is_none());
        }
        let permit = make();
        GRANTS
            .lock()
            .unwrap()
            .get_mut(permit.token())
            .unwrap()
            .expires = Instant::now();
        assert!(take(permit.token(), "src/a", "publication", &hash).is_none());
        let token = make().token().to_owned();
        assert!(take(&token, "src/a", "publication", &hash).is_none());
    }
}
