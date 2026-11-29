// SPDX-License-Identifier: Apache-2.0
//! The session record kept by the service for each client session
//! (`docs/arbiter/back-to-rust.md` section 6.10, "The session record and the
//! hook adapter, session-aware"). Pure decisions over an injected clock: the
//! service owns the clock, the lock and the file. Contract: `CONTRACT.md`
//! decision A5.
//!
//! Two parts with different lifetimes: working state (the files and ranges the
//! agent read and edited, in memory only, one hour after the session's last
//! event) and the supplied-facts list (identifiers of what AIRK added; no
//! prompt text and no file content; 24 hours after the last event, kept in a
//! small state file). Both end at once when the client reports the session
//! ended. Caps apply as well as time; the oldest sessions go first.
use super::hook::{HookClient, Observation, PromptClues};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const STATE_SCHEMA: &str = "airk.agent.sessions/1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    pub working_seconds: u64,
    pub supplied_seconds: u64,
    pub max_sessions: usize,
    pub max_facts: usize,
    pub max_paths: usize,
    /// Additions between two prompts of one session.
    pub request_budget: u32,
    /// Additions over one session.
    pub session_budget: u32,
}

impl From<&super::settings::AssistSettings> for Policy {
    fn from(settings: &super::settings::AssistSettings) -> Self {
        use super::settings::usize_of;
        Self {
            working_seconds: settings.session_working_seconds,
            supplied_seconds: settings.session_supplied_seconds,
            max_sessions: usize_of(settings.session_max),
            max_facts: usize_of(settings.session_max_facts),
            max_paths: usize_of(settings.session_max_paths),
            request_budget: u32::try_from(settings.budget_per_prompt).unwrap_or(u32::MAX),
            session_budget: u32::try_from(settings.budget_per_session).unwrap_or(u32::MAX),
        }
    }
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            working_seconds: 3_600,
            supplied_seconds: 86_400,
            max_sessions: 256,
            max_facts: 512,
            max_paths: 2_048,
            request_budget: 6,
            session_budget: 60,
        }
    }
}

/// A session, or a sub-agent under its parent session.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionKey {
    pub client: HookClient,
    pub session: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Working {
    pub read: BTreeSet<String>,
    pub edited: BTreeSet<String>,
    /// Returned filenames and ranges qualified by working tree. Never serialized.
    observations: BTreeMap<(String, String), BTreeMap<u32, String>>,
    observation_lines: usize,
    /// Names and paths from the session's prompts (`hooks.prompt.useNames`).
    pub names: BTreeSet<String>,
    /// Bounded clues from the current prompt, kept in working memory only.
    pub clues: PromptClues,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Supplied {
    pub fact: String,
    pub at: u64,
    /// Marked before a compaction: the conversation may have lost it, so it may be given once more.
    #[serde(default)]
    pub possibly_forgotten: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub cwd: String,
    pub last_event: u64,
    pub working: Option<Working>,
    pub supplied: Vec<Supplied>,
    pub request_additions: u32,
    pub session_additions: u32,
    /// Bytes added since the last prompt, the map excluded.
    pub request_bytes: usize,
    /// The working state expired (or did not survive a restart) since the session began.
    pub expired: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Supply,
    AlreadySupplied,
    BudgetSpent,
}

#[derive(Clone, Debug, Default)]
pub struct Sessions {
    records: BTreeMap<SessionKey, Record>,
}

impl Sessions {
    /// Note an event of this session at `now`, creating its record; expired and excess records go first.
    pub fn observe(
        &mut self,
        policy: &Policy,
        key: &SessionKey,
        cwd: &str,
        now: u64,
    ) -> &mut Record {
        self.prune(policy, now);
        if !self.records.contains_key(key)
            && self.records.len() >= policy.max_sessions
            && let Some(oldest) = self
                .records
                .iter()
                .min_by_key(|(k, r)| (r.last_event, (*k).clone()))
                .map(|(k, _)| k.clone())
        {
            self.records.remove(&oldest);
        }
        let record = self.records.entry(key.clone()).or_insert_with(|| Record {
            cwd: cwd.to_owned(),
            last_event: now,
            working: None,
            supplied: Vec::new(),
            request_additions: 0,
            session_additions: 0,
            request_bytes: 0,
            expired: false,
        });
        record.last_event = record.last_event.max(now);
        record.cwd = cwd.to_owned();
        record.working.get_or_insert_with(Working::default);
        record
    }

    /// A new user prompt resets the per-request budget.
    pub fn prompt(&mut self, key: &SessionKey) {
        if let Some(record) = self.records.get_mut(key) {
            record.request_additions = 0;
            record.request_bytes = 0;
            if let Some(working) = record.working.as_mut() {
                working.clues = PromptClues::default();
            }
        }
    }

    pub fn note_paths(
        &mut self,
        policy: &Policy,
        key: &SessionKey,
        read: &[String],
        edited: &[String],
    ) {
        let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) else {
            return;
        };
        for (set, paths) in [(&mut working.read, read), (&mut working.edited, edited)] {
            for path in paths {
                if set.len() < policy.max_paths {
                    set.insert(path.clone());
                }
            }
        }
    }

    /// Returned paths and line fingerprints are independently bounded by the working path cap.
    pub fn note_observation(
        &mut self,
        policy: &Policy,
        key: &SessionKey,
        root: &str,
        new: Observation,
    ) {
        let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) else {
            return;
        };
        if !new.valid() {
            return;
        }
        let id = (root.to_owned(), new.path);
        if working.observations.len() >= policy.max_paths && !working.observations.contains_key(&id)
        {
            return;
        }
        let lines = working.observations.entry(id).or_default();
        if let Some(first) = new.first_line {
            for (offset, digest) in new.line_sha256.into_iter().enumerate() {
                let line = first + offset as u32;
                if let Some(old) = lines.get_mut(&line) {
                    *old = digest;
                } else if working.observation_lines < policy.max_paths {
                    lines.insert(line, digest);
                    working.observation_lines += 1;
                }
            }
        }
    }

    pub fn observed_live_range(
        &self,
        key: &SessionKey,
        root: &str,
        path: &str,
        first: u32,
        last: u32,
        source: &str,
    ) -> bool {
        if first == 0 || last < first {
            return false;
        }
        let Some(lines) = self
            .records
            .get(key)
            .and_then(|r| r.working.as_ref())
            .and_then(|w| w.observations.get(&(root.to_owned(), path.to_owned())))
        else {
            return false;
        };
        let count = (last - first) as usize + 1;
        if count > lines.len() {
            return false;
        }
        let mut source = source.split('\n').skip(first as usize - 1);
        (first..=last).all(|line| {
            lines.get(&line).is_some_and(|digest| {
                source
                    .next()
                    .is_some_and(|text| *digest == super::hook::line_sha256(text))
            })
        })
    }

    pub fn observed_path(&self, key: &SessionKey, root: &str, path: &str) -> bool {
        self.records
            .get(key)
            .and_then(|r| r.working.as_ref())
            .is_some_and(|w| {
                w.observations
                    .contains_key(&(root.to_owned(), path.to_owned()))
            })
    }

    pub fn forget_observations(&mut self, key: &SessionKey) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.observations.clear();
            working.observation_lines = 0;
        }
    }

    pub fn forget_edited_ranges(&mut self, root: &str, paths: &[String]) {
        for record in self.records.values_mut() {
            if let Some(working) = &mut record.working {
                for path in paths {
                    if let Some(lines) = working
                        .observations
                        .remove(&(root.to_owned(), path.clone()))
                    {
                        working.observation_lines -= lines.len();
                    }
                }
            }
        }
    }

    pub fn set_clues(&mut self, key: &SessionKey, clues: &PromptClues) {
        if let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) {
            working.clues.clone_from(clues);
        }
    }

    /// Keep names from a prompt in the working state, within the path cap.
    pub fn note_names(&mut self, policy: &Policy, key: &SessionKey, names: &[String]) {
        let Some(working) = self.records.get_mut(key).and_then(|r| r.working.as_mut()) else {
            return;
        };
        for name in names {
            if working.names.len() < policy.max_paths {
                working.names.insert(name.clone());
            }
        }
    }

    /// Whether `fact` was ever added in this session, forgotten or not.
    pub fn was_supplied(&self, key: &SessionKey, fact: &str) -> bool {
        self.records.get(key).is_some_and(|r| r.supplied.iter().any(|s| s.fact == fact))
    }

    /// Count bytes added since the last prompt.
    pub fn add_bytes(&mut self, key: &SessionKey, bytes: usize) {
        if let Some(record) = self.records.get_mut(key) {
            record.request_bytes = record.request_bytes.saturating_add(bytes);
        }
    }

    pub fn has_read(&self, key: &SessionKey, path: &str) -> bool {
        self.records
            .get(key)
            .and_then(|r| r.working.as_ref())
            .is_some_and(|w| w.read.contains(path))
    }

    /// Whether a fact may be added now: never twice (unless marked possibly forgotten), within budgets.
    pub fn decide(&self, policy: &Policy, key: &SessionKey, fact: &str) -> Decision {
        let Some(record) = self.records.get(key) else {
            return Decision::Supply;
        };
        if record
            .supplied
            .iter()
            .any(|s| s.fact == fact && !s.possibly_forgotten)
        {
            return Decision::AlreadySupplied;
        }
        if record.request_additions >= policy.request_budget
            || record.session_additions >= policy.session_budget
        {
            return Decision::BudgetSpent;
        }
        Decision::Supply
    }

    /// Record one delivery containing any number of fact IDs. Charge the budget once.
    pub fn supplied_batch(
        &mut self,
        policy: &Policy,
        key: &SessionKey,
        facts: &[String],
        now: u64,
    ) {
        self.record_delivery(policy, key, facts.iter().map(String::as_str), now);
    }

    pub fn supplied(&mut self, policy: &Policy, key: &SessionKey, fact: &str, now: u64) {
        self.record_delivery(policy, key, std::iter::once(fact), now);
    }

    fn record_delivery<'a>(
        &mut self,
        policy: &Policy,
        key: &SessionKey,
        facts: impl ExactSizeIterator<Item = &'a str>,
        now: u64,
    ) {
        if facts.len() == 0 {
            return;
        }
        let Some(record) = self.records.get_mut(key) else {
            return;
        };
        record.request_additions += 1;
        record.session_additions += 1;
        for fact in facts {
            if let Some(existing) = record.supplied.iter_mut().find(|s| s.fact == fact) {
                existing.at = now;
                existing.possibly_forgotten = false;
            } else if record.supplied.len() < policy.max_facts {
                record.supplied.push(Supplied {
                    fact: fact.to_owned(),
                    at: now,
                    possibly_forgotten: false,
                });
            }
        }
    }

    /// Before a compaction: earlier additions may be forgotten by the conversation, though the record keeps them.
    pub fn compacting(&mut self, key: &SessionKey) {
        if let Some(record) = self.records.get_mut(key) {
            for supplied in &mut record.supplied {
                supplied.possibly_forgotten = true;
            }
        }
    }

    /// The client reported the session ended: its record and its sub-agents' records end now.
    pub fn end(&mut self, key: &SessionKey) {
        self.records.retain(|k, _| {
            !(k.client == key.client
                && k.session == key.session
                && (key.agent.is_none() || k.agent == key.agent))
        });
    }

    /// Clear one session (all its sub-agents) or, with `None`, every session.
    pub fn clear(&mut self, which: Option<(&HookClient, &str)>) -> usize {
        let before = self.records.len();
        match which {
            Some((client, session)) => self
                .records
                .retain(|k, _| !(&k.client == client && k.session == session)),
            None => self.records.clear(),
        }
        before - self.records.len()
    }

    /// Working state ends an hour after the last event; the whole record a day after it.
    pub fn prune(&mut self, policy: &Policy, now: u64) {
        self.records
            .retain(|_, record| now.saturating_sub(record.last_event) < policy.supplied_seconds);
        for record in self.records.values_mut() {
            if now.saturating_sub(record.last_event) >= policy.working_seconds && record.working.is_some() {
                record.working = None;
                record.expired = true;
            }
        }
    }

    pub fn get(&self, key: &SessionKey) -> Option<&Record> {
        self.records.get(key)
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// What may be written to the state file: keys, times and fact identifiers only.
    pub fn persisted(&self) -> PersistedSessions {
        PersistedSessions {
            schema: STATE_SCHEMA.into(),
            sessions: self
                .records
                .iter()
                .map(|(key, record)| PersistedSession {
                    key: key.clone(),
                    last_event: record.last_event,
                    supplied: record.supplied.clone(),
                })
                .collect(),
        }
    }

    /// Restore the supplied-facts lists after a restart. Working state is never restored.
    pub fn restore(policy: &Policy, state: PersistedSessions, now: u64) -> anyhow::Result<Self> {
        anyhow::ensure!(
            state.schema == STATE_SCHEMA,
            "agent session state schema must be {STATE_SCHEMA}"
        );
        let mut sessions = Self::default();
        for session in state.sessions.into_iter().take(policy.max_sessions) {
            let mut supplied = session.supplied;
            supplied.truncate(policy.max_facts);
            sessions.records.insert(
                session.key,
                Record {
                    cwd: String::new(),
                    last_event: session.last_event,
                    working: None,
                    supplied,
                    request_additions: 0,
                    session_additions: 0,
                    request_bytes: 0,
                    expired: true,
                },
            );
        }
        sessions.prune(policy, now);
        Ok(sessions)
    }

    pub fn summaries(&self) -> Vec<SessionSummary> {
        self.records
            .iter()
            .map(|(key, record)| SessionSummary {
                key: key.clone(),
                cwd: record.cwd.clone(),
                last_event: record.last_event,
                working_state: record.working.is_some(),
                supplied: record.supplied.iter().map(|s| s.fact.clone()).collect(),
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersistedSessions {
    pub schema: String,
    pub sessions: Vec<PersistedSession>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersistedSession {
    pub key: SessionKey,
    pub last_event: u64,
    pub supplied: Vec<Supplied>,
}

/// What `airkctl agents sessions` shows for one session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionSummary {
    pub key: SessionKey,
    pub cwd: String,
    pub last_event: u64,
    pub working_state: bool,
    pub supplied: Vec<String>,
}
