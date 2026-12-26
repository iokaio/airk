// SPDX-License-Identifier: Apache-2.0
//! Independent permanent-policy fence on a request-held native reader.
use super::CurrentRead;
use airk_core::{
    identity::Sha256Digest,
    source_policy::{DenyRule, SourcePolicy},
};
use anyhow::{Result, ensure};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub type NativePolicyPredicate = fn(&SourcePolicy, &str, &str, bool) -> bool;

/// Authenticated source projection frozen before this reader is exposed.
pub(super) struct ReadSources {
    pub primary_root: String,
    pub aliases: std::collections::BTreeMap<String, String>,
    pub has_configuration: bool,
}

impl ReadSources {
    fn public(&self) -> bool {
        !airk_core::source_policy::source_root_is_reserved(&self.primary_root)
            && self
                .aliases
                .values()
                .all(|root| !airk_core::source_policy::source_root_is_reserved(root))
    }
}
#[derive(Clone, Copy, Debug)]
pub struct SourcePolicyReadUnavailable;
impl std::fmt::Display for SourcePolicyReadUnavailable {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output.write_str(
            "source_policy_unavailable: permanent policy removal is pending, mismatched or revoked",
        )
    }
}
impl std::error::Error for SourcePolicyReadUnavailable {}
impl SourcePolicyReadUnavailable {
    pub fn receipt(self) -> serde_json::Value {
        serde_json::json!({"error":{"code":"source_policy_unavailable","retryable":false,"message":self.to_string()}})
    }
}
pub(super) struct ReadPolicy {
    pub policy: Arc<SourcePolicy>,
    pub restricts: bool,
    /// Whether anything but the size of the index restricts it.
    pub withholds: bool,
    primary_root: String,
    aliases: std::collections::BTreeMap<String, String>,
    predicate: NativePolicyPredicate,
    revoked: Arc<AtomicBool>,
}

impl CurrentRead {
    pub fn attach_source_policy_fence(&self, fence: Arc<AtomicBool>) -> Result<()> {
        if let Err(fence) = self.source_policy_fence.set(fence) {
            ensure!(
                self.source_policy_fence
                    .get()
                    .is_some_and(|existing| Arc::ptr_eq(existing, &fence)),
                "source policy reader fence changed"
            );
        }
        self.require_source_policy_live()
    }
    /// Native host predicate is separate from Project scope and remains active
    /// for direct CLI/admin reads. An attached reader can never change policies.
    pub fn attach_source_policy(
        &self,
        policy: Arc<SourcePolicy>,
        predicate: NativePolicyPredicate,
        revoked: Arc<AtomicBool>,
    ) -> Result<()> {
        policy.validate()?;
        self.require_source_policy_live()?;
        let sources = self
            .frozen_sources
            .get()
            .ok_or(SourcePolicyReadUnavailable)?;
        ensure!(sources.has_configuration, SourcePolicyReadUnavailable);
        let primary_root = sources.primary_root.clone();
        let aliases = sources.aliases.clone();
        let withholds = policy.denies.iter().any(|rule| rule.size.is_none())
            || policy.positive_includes.is_some()
            || !predicate(&policy, &primary_root, "", true)
            || !aliases
                .values()
                .all(|root| predicate(&policy, root, "", true));
        let restricts = withholds || !policy.denies.is_empty();
        let candidate = ReadPolicy {
            policy,
            predicate,
            revoked,
            restricts,
            withholds,
            primary_root,
            aliases,
        };
        if let Err(candidate) = self.source_policy.set(candidate) {
            let current = self.source_policy.get().expect("initialized source policy");
            ensure!(
                current.policy == candidate.policy
                    && current.primary_root == candidate.primary_root
                    && current.aliases == candidate.aliases
                    && Arc::ptr_eq(&current.revoked, &candidate.revoked),
                "source policy reader cannot be rebound"
            );
        }
        self.require_source_policy_live()
    }

    pub(super) fn require_source_policy_live(&self) -> Result<()> {
        // Sources not frozen yet is the typed policy-unavailable state; a
        // reserved source root is a refusal (change-log entry 67).
        let sources = self
            .frozen_sources
            .get()
            .ok_or(SourcePolicyReadUnavailable)?;
        ensure!(sources.public(), airk_core::scoped_reads::ScopeReadRefused);
        ensure!(
            self.source_policy_fence
                .get()
                .is_none_or(|fence| !fence.load(Ordering::Acquire)),
            SourcePolicyReadUnavailable
        );
        ensure!(
            self.source_policy
                .get()
                .is_none_or(|policy| !policy.revoked.load(Ordering::Acquire)),
            SourcePolicyReadUnavailable
        );
        Ok(())
    }

    pub fn source_policy_digest(&self) -> Result<Option<Sha256Digest>> {
        self.require_source_policy_live()?;
        self.source_policy
            .get()
            .map(|policy| policy.policy.identity())
            .transpose()
    }

    /// The folders that AIRK left out of this index because it was over a size
    /// limit, in the order of the policy.
    pub fn left_out_for_size(&self) -> Result<Vec<&DenyRule>> {
        self.require_source_policy_live()?;
        Ok(self.source_policy.get().map_or_else(Vec::new, |policy| {
            policy
                .policy
                .denies
                .iter()
                .filter(|rule| rule.size.is_some())
                .collect()
        }))
    }

    pub fn source_policy_allows_source(&self, root: &str, path: &str) -> bool {
        self.require_source_policy_live().is_ok()
            && !airk_core::source_policy::source_root_is_reserved(root)
            && !airk_core::source_policy::source_root_is_reserved(path)
            && self
                .source_policy
                .get()
                .is_none_or(|policy| (policy.predicate)(&policy.policy, root, path, false))
    }

    /// Whether the permanent source policy lets a reader learn that the directory
    /// `path` exists: it and every directory above it are allowed. `path` is the
    /// indexed spelling that a tree row uses, `.` or `@alias` for a root. Used
    /// for names that come from a roster rather than from a published file.
    pub fn accepts_directory(&self, path: &str) -> bool {
        if self.require_source_policy_live().is_err()
            || airk_core::source_policy::source_root_is_reserved(path)
        {
            return false;
        }
        let Some(policy) = self.source_policy.get().filter(|policy| policy.restricts) else {
            return true;
        };
        let (root, relative) = if path == "." {
            (policy.primary_root.clone(), String::new())
        } else if let Some(root) = path
            .strip_prefix('@')
            .filter(|alias| !alias.contains('/'))
            .and_then(|alias| policy.aliases.get(alias))
        {
            (root.clone(), String::new())
        } else {
            match crate::roots::source_location(&policy.primary_root, &policy.aliases, path) {
                Ok(source) => (source.root, source.relative_path),
                Err(_) => return false,
            }
        };
        if airk_core::source_policy::source_root_is_reserved(&root) {
            return false;
        }
        let parts: Vec<&str> = relative
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
        (0..=parts.len()).all(|length| {
            (policy.predicate)(&policy.policy, &root, &parts[..length].join("/"), true)
        })
    }

    pub(super) fn source_policy_allows_path(&self, path: &str) -> bool {
        if airk_core::source_policy::source_root_is_reserved(path) {
            return false;
        }
        let Some(policy) = self.source_policy.get() else {
            return true;
        };
        if !policy.restricts {
            return true;
        }
        // Posting/lexical selectors may invoke this while holding their SQLite
        // connection mutex. Source projection is frozen at attachment; never
        // reenter collection_state or issue another database read per candidate.
        let Ok(source) = crate::roots::source_location(&policy.primary_root, &policy.aliases, path)
        else {
            return false;
        };
        (policy.predicate)(&policy.policy, &source.root, &source.relative_path, false)
    }
}
