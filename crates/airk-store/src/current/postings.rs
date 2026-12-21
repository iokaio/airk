// SPDX-License-Identifier: Apache-2.0
//! Authenticated path postings, updated only for changed artifact selectors.
//! Posting entries are candidates; retained objects remain the evidence authority.
use super::{CapturedInput, CurrentRead, CurrentScope, journal::valid_current_path, map};
use crate::FileStore;
use airk_core::{
    Artifact,
    identity::{Sha256Digest, framed_digest},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const MAX_PATHS_PER_SHARD: usize = 4096;
const MAX_SELECTORS_PER_ARTIFACT: usize = 65_536;
const MAX_CHANGED_BYTES: usize = super::MAX_PENDING_MAP_BYTES;
const MAX_CHANGED_KEYS: usize = super::MAX_PENDING_MAP_CHANGES;
const TERMINAL_NAMES: &[u8] = b"terminal-call-postings/1";

/// Exact names include written names, qualified names and bound symbol IDs.
/// Substring queries use another selective filter or the complete file roster.
#[derive(Clone, Copy, Debug)]
pub enum Lookup<'a> {
    Files,
    FactName(&'a str),
    FactKind(&'a str),
    Language(&'a str),
    EdgeSource(&'a str),
    EdgeTarget(&'a str),
}

impl Lookup<'_> {
    pub(crate) fn identity(self) -> Sha256Digest {
        let (kind, value) = match self {
            Self::Files => (b"files".as_slice(), ""),
            Self::FactName(value) => (b"fact-name".as_slice(), value),
            Self::FactKind(value) => (b"fact-kind".as_slice(), value),
            Self::Language(value) => (b"language".as_slice(), value),
            Self::EdgeSource(value) => (b"edge-source".as_slice(), value),
            Self::EdgeTarget(value) => (b"edge-target".as_slice(), value),
        };
        framed_digest(b"current-posting-selector/1", &[kind, value.as_bytes()])
    }

    fn engine(self) -> crate::index::PathLookup {
        use crate::index::{PathLookup, Selector, SelectorKind};
        let (kind, value) = match self {
            Self::Files => return PathLookup::Files,
            Self::Language(value) => return PathLookup::Language(value.to_owned()),
            Self::FactName(value) => (SelectorKind::FactName, value),
            Self::FactKind(value) => (SelectorKind::FactKind, value),
            Self::EdgeSource(value) => (SelectorKind::EdgeSource, value),
            Self::EdgeTarget(value) => (SelectorKind::EdgeTarget, value),
        };
        PathLookup::Selector(Selector {
            kind,
            value: value.to_owned(),
        })
    }
}

fn shard(path: &str) -> u8 {
    framed_digest(b"current-posting-path/1", &[path.as_bytes()]).as_bytes()[0]
}
fn identity(selector: Sha256Digest, shard: u8) -> [u8; 33] {
    let mut key = [0; 33];
    key[..32].copy_from_slice(selector.as_bytes());
    key[32] = shard;
    key
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Posting {
    version: u32,
    selector: Sha256Digest,
    shard: u8,
    paths: BTreeSet<String>,
}
impl Posting {
    fn bytes(&self) -> Result<Vec<u8>> {
        ensure!(
            self.version == 1 && !self.paths.is_empty() && self.paths.len() <= MAX_PATHS_PER_SHARD,
            "invalid current posting count or version"
        );
        ensure!(
            self.paths
                .iter()
                .all(|path| valid_current_path(path) && shard(path) == self.shard),
            "invalid current posting path or shard"
        );
        let bytes = serde_json::to_vec(self)?;
        ensure!(
            bytes.len() <= map::MAX_VALUE_BYTES,
            "current posting byte limit exceeded"
        );
        Ok(bytes)
    }
    fn decode(bytes: &[u8], selector: Sha256Digest, shard: u8) -> Result<Self> {
        ensure!(
            bytes.len() <= map::MAX_VALUE_BYTES,
            "oversized current posting"
        );
        let posting: Self = serde_json::from_slice(bytes)?;
        ensure!(
            posting.selector == selector && posting.shard == shard && posting.bytes()? == bytes,
            "current posting identity or encoding differs"
        );
        Ok(posting)
    }
}

fn selectors(
    store: &FileStore,
    compact: &Artifact,
    version: u32,
) -> Result<BTreeSet<Sha256Digest>> {
    let _stage = airk_core::stage_timing::scope("postings.selectors");
    let artifact = store.load_retained(compact)?;

    let mut selectors = BTreeSet::from([
        Lookup::Files.identity(),
        Lookup::Language(&artifact.language).identity(),
    ]);
    visit_selectors(&artifact, version, &mut |lookup| {
        selectors.insert(lookup.identity());
        ensure!(
            selectors.len() <= MAX_SELECTORS_PER_ARTIFACT,
            "current artifact selector limit exceeded"
        );
        Ok(())
    })?;
    Ok(selectors)
}

/// The fact and edge selectors of one materialized artifact (everything but
/// `Files` and `Language`), with the terminal-call rule of posting version 1.
fn visit_selectors(
    artifact: &Artifact,
    version: u32,
    visit: &mut dyn FnMut(Lookup<'_>) -> Result<()>,
) -> Result<()> {
    for fact in &artifact.facts {
        visit(Lookup::FactName(&fact.name))?;
        visit(Lookup::FactKind(&fact.kind))?;
        if let Some(code) = &fact.code {
            if version == 1
                && let Some(name) = airk_core::code::terminal_call_name(code, &fact.kind)
            {
                visit(Lookup::FactName(name))?;
            }
            visit(Lookup::FactName(&code.qualified_name))?;
            visit(Lookup::FactName(&code.symbol_id))?;
            if let Some(owner) = &code.owner_id {
                visit(Lookup::EdgeSource(owner))?;
                visit(Lookup::EdgeTarget(&code.symbol_id))?;
            }
            if let Some(target) = &code.target {
                let source = code
                    .owner_id
                    .clone()
                    .unwrap_or_else(|| format!("file:{}", artifact.path));
                visit(Lookup::EdgeSource(&source))?;
                visit(Lookup::EdgeTarget(target))?;
            }
        }
    }
    Ok(())
}

/// The plain index selectors of a materialized artifact: exactly the posting
/// selectors except `Files` and `Language`, which the `files` table answers.
pub(crate) fn plain_selectors(
    artifact: &Artifact,
    version: u32,
) -> Result<Vec<crate::index::Selector>> {
    use crate::index::{Selector, SelectorKind};
    let mut selectors = BTreeSet::new();
    visit_selectors(artifact, version, &mut |lookup| {
        let (kind, value) = match lookup {
            Lookup::FactName(value) => (SelectorKind::FactName, value),
            Lookup::FactKind(value) => (SelectorKind::FactKind, value),
            Lookup::EdgeSource(value) => (SelectorKind::EdgeSource, value),
            Lookup::EdgeTarget(value) => (SelectorKind::EdgeTarget, value),
            Lookup::Files | Lookup::Language(_) => return Ok(()),
        };
        selectors.insert(Selector {
            kind,
            value: value.to_owned(),
        });
        ensure!(
            selectors.len() <= MAX_SELECTORS_PER_ARTIFACT,
            "current artifact selector limit exceeded"
        );
        Ok(())
    })?;
    Ok(selectors.into_iter().collect())
}

/// Accumulates final afterimages and charges them before they can grow beyond
/// the journal's admission ceiling. Missing retained evidence can require a
/// bounded authenticated base-map traversal to retire old path memberships.
#[derive(Default)]
pub(crate) struct PostingChanges {
    values: BTreeMap<Sha256Digest, map::MapChange>,
    bytes: usize,
    missing: BTreeMap<String, MissingPosting>,
    recovery_selectors: usize,
    recovery_bytes: usize,
    complete: bool,
}

struct MissingPosting {
    language: String,
    previous: BTreeSet<Sha256Digest>,
    next: BTreeSet<Sha256Digest>,
}

impl PostingChanges {
    pub(crate) fn new(complete: bool) -> Self {
        Self {
            complete,
            ..Default::default()
        }
    }
    fn defer_missing(&mut self, previous: &Artifact, next: BTreeSet<Sha256Digest>) -> Result<()> {
        ensure!(
            self.missing.len() < super::MAX_PENDING_INPUTS
                && !self.missing.contains_key(&previous.path),
            "current posting recovery path bound or uniqueness exceeded"
        );
        let bytes = previous
            .path
            .len()
            .checked_add(previous.language.len())
            .and_then(|bytes| {
                next.len()
                    .checked_mul(32)
                    .and_then(|selectors| bytes.checked_add(selectors))
            })
            .context("current posting recovery byte overflow")?;
        self.charge_recovery(next.len(), bytes)?;
        self.missing.insert(
            previous.path.clone(),
            MissingPosting {
                language: previous.language.clone(),
                previous: BTreeSet::new(),
                next,
            },
        );
        Ok(())
    }

    fn charge_recovery(&mut self, selectors: usize, bytes: usize) -> Result<()> {
        self.recovery_selectors = self
            .recovery_selectors
            .checked_add(selectors)
            .context("current posting recovery selector overflow")?;
        self.recovery_bytes = self
            .recovery_bytes
            .checked_add(bytes)
            .context("current posting recovery byte overflow")?;
        ensure!(
            self.recovery_selectors <= MAX_CHANGED_KEYS && self.recovery_bytes <= MAX_CHANGED_BYTES,
            "current posting recovery membership budget exceeded"
        );
        Ok(())
    }

    fn recover_missing(&mut self, plan: &mut map::MapPlan<'_>, scope: &CurrentScope) -> Result<()> {
        if self.missing.is_empty() {
            return Ok(());
        }
        #[derive(Deserialize)]
        struct PostingIdentity {
            selector: Sha256Digest,
            shard: u8,
        }
        // Traverse the base once for the complete affected-path set, even
        // when healthy artifacts have already changed the planned afterimages.
        plan.visit_base(map::MapVisitLimits::default(), &mut |key, bytes| {
            // Other map domains may contain binary values or JSON with the
            // same field names. Only a matching scoped Posting key establishes
            // this domain; canonical decoding is mandatory once it matches.
            let Ok(candidate) = serde_json::from_slice::<PostingIdentity>(bytes) else {
                return Ok(());
            };
            if map::key(
                scope,
                map::MapDomain::Posting,
                &identity(candidate.selector, candidate.shard),
            )? != key
            {
                return Ok(());
            }
            let posting = Posting::decode(bytes, candidate.selector, candidate.shard)?;
            for path in posting.paths {
                if let Some(missing) = self.missing.get_mut(&path)
                    && missing.previous.insert(posting.selector)
                {
                    ensure!(
                        missing.previous.len() <= MAX_SELECTORS_PER_ARTIFACT,
                        "current artifact selector limit exceeded"
                    );
                    self.charge_recovery(1, 32)?;
                }
            }
            Ok(())
        })?;
        // Do not apply any recovered membership until the complete traversal
        // and every affected artifact's mandatory memberships verify.
        for missing in self.missing.values() {
            ensure!(
                missing.previous.contains(&Lookup::Files.identity())
                    && missing
                        .previous
                        .contains(&Lookup::Language(&missing.language).identity()),
                "current posting recovery lacks required prior artifact membership"
            );
        }
        for (path, missing) in std::mem::take(&mut self.missing) {
            self.apply(plan, scope, &path, &missing.previous, &missing.next)?;
        }
        Ok(())
    }

    pub(crate) fn update(
        &mut self,
        plan: &mut map::MapPlan<'_>,
        scope: &CurrentScope,
        store: &FileStore,
        previous: Option<&CapturedInput>,
        next: Option<&CapturedInput>,
    ) -> Result<()> {
        let _stage = airk_core::stage_timing::scope("postings.update");
        if plan
            .get(map::key(scope, map::MapDomain::Metadata, TERMINAL_NAMES)?)?
            .is_some()
        {
            ensure!(
                next.is_none_or(|input| input.postings_version == 1),
                "legacy postings require a current-version capture"
            );
        }
        let previous_version = previous.map_or(0, |input| input.postings_version);
        let next_version = next.map_or(0, |input| input.postings_version);
        let previous = previous.map(|input| &input.artifact);
        let next = next.map(|input| &input.artifact);
        let path = &next
            .or(previous)
            .context("posting change has no artifact")?
            .path;
        ensure!(
            valid_current_path(path) && previous.is_none_or(|old| &old.path == path),
            "posting artifact path mismatch"
        );
        let new = next
            .map(|a| selectors(store, a, next_version))
            .transpose()?
            .unwrap_or_default();
        let old = match previous
            .map(|a| selectors(store, a, previous_version))
            .transpose()
        {
            Ok(old) => old.unwrap_or_default(),
            Err(error)
                if error
                    .downcast_ref::<crate::blobs::MissingRetainedObject>()
                    .is_some() =>
            {
                return self.defer_missing(previous.expect("missing previous selectors"), new);
            }
            Err(error) => return Err(error),
        };
        self.apply(plan, scope, path, &old, &new)
    }

    fn apply(
        &mut self,
        plan: &mut map::MapPlan<'_>,
        scope: &CurrentScope,
        path: &str,
        old: &BTreeSet<Sha256Digest>,
        new: &BTreeSet<Sha256Digest>,
    ) -> Result<()> {
        let shard = shard(path);
        for (selector, insert) in old
            .difference(new)
            .map(|id| (*id, false))
            .chain(new.difference(old).map(|id| (*id, true)))
        {
            let id = identity(selector, shard);
            let key = map::key(scope, map::MapDomain::Posting, &id)?;
            let mut posting = match plan.get(key)? {
                Some(bytes) => Posting::decode(&bytes, selector, shard)?,
                None => Posting {
                    version: 1,
                    selector,
                    shard,
                    paths: BTreeSet::new(),
                },
            };
            let changed = if insert {
                posting.paths.insert(path.to_owned())
            } else {
                posting.paths.remove(path)
            };
            ensure!(
                changed,
                "current posting differs from prior artifact membership"
            );
            let value = if posting.paths.is_empty() {
                None
            } else {
                Some(posting.bytes()?)
            };
            let old_bytes = self
                .values
                .get(&key)
                .and_then(|v| v.value())
                .map_or(0, <[u8]>::len);
            let next_bytes = self
                .bytes
                .checked_sub(old_bytes)
                .and_then(|n| n.checked_add(value.as_ref().map_or(0, Vec::len)))
                .context("current posting change byte overflow")?;
            ensure!(
                next_bytes <= MAX_CHANGED_BYTES
                    && (self.values.contains_key(&key) || self.values.len() < MAX_CHANGED_KEYS),
                "current posting transaction limit exceeded"
            );
            let change = map::MapChange::new(scope, map::MapDomain::Posting, &id, value)?;
            plan.put(key, change.value())?;
            self.bytes = next_bytes;
            self.values.insert(key, change);
        }
        Ok(())
    }
    pub(crate) fn finish(
        mut self,
        plan: &mut map::MapPlan<'_>,
        scope: &CurrentScope,
    ) -> Result<impl Iterator<Item = map::MapChange>> {
        let _stage = airk_core::stage_timing::scope("postings.finish");
        self.recover_missing(plan, scope)?;
        if self.complete {
            let change = map::MapChange::new(
                scope,
                map::MapDomain::Metadata,
                TERMINAL_NAMES,
                Some(b"1".to_vec()),
            )?;
            plan.put(change.key(), change.value())?;
            self.values.insert(change.key(), change);
        }
        Ok(self.values.into_values())
    }
}

pub struct PathPage {
    pub paths: Vec<String>,
    /// Exclusive path key for the next page, only when additional paths exist.
    pub next_after: Option<String>,
}

/// Up to this many selected files are each asked for a name. A larger selection
/// goes through the files that carry the name, and past as many of them as the
/// selection has files it asks each file as well.
const ASKED_ONE_BY_ONE: usize = 4096;

/// The files that one read may use, decided once for the publication.
#[derive(Default)]
pub struct AdmittedFiles {
    /// Row and path, in path order.
    files: Vec<(i64, String)>,
    /// The places in `files`, in row order.
    by_row: Vec<usize>,
}

impl AdmittedFiles {
    /// In path order.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.files.iter().map(|(_, path)| path.as_str())
    }

    fn place(&self, row: i64) -> Option<usize> {
        (self.by_row)
            .binary_search_by_key(&row, |at| self.files[*at].0)
            .ok()
            .map(|at| self.by_row[at])
    }
}

/// How a visit of the files that carry a name ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NamedVisit {
    /// Whether the last one was reached.
    pub finished: bool,
    /// Entries of the index that were looked at. Files that are not admitted
    /// never add more than there are admitted ones, and none to a selection of
    /// up to [`ASKED_ONE_BY_ONE`] files.
    pub looked_at: u64,
}

fn carried(lookup: Lookup<'_>) -> Result<crate::index::Selector> {
    match lookup.engine() {
        crate::index::PathLookup::Selector(selector) => Ok(selector),
        _ => anyhow::bail!("only a name is carried by files"),
    }
}

impl CurrentRead {
    /// The files of this publication that this reader and `admits` both accept.
    /// `admits` runs while the index is held and must not reenter this reader.
    pub fn admitted_files(
        &self,
        admits: impl Fn(&str) -> bool,
        stopped: impl Fn() -> bool + Clone + Send + 'static,
    ) -> Result<AdmittedFiles> {
        let mut files = Vec::new();
        self.interruptible(stopped, |index| {
            index.each_file(|row, path, _| {
                if self.accepts_path(path) && admits(path) {
                    files.push((row, path.to_owned()));
                }
                Ok(())
            })
        })?;
        self.token()?;
        files.sort_unstable_by(|one, two| one.1.cmp(&two.1));
        let mut by_row: Vec<usize> = (0..files.len()).collect();
        by_row.sort_unstable_by_key(|at| files[*at].0);
        Ok(AdmittedFiles { files, by_row })
    }

    /// Visit the admitted files that carry the name of `lookup`, in path order,
    /// until `visit` returns false. What the selection leaves out does not add
    /// to the work, so it can neither end nor shorten the answer.
    pub fn visit_named(
        &self,
        lookup: Lookup<'_>,
        admitted: &AdmittedFiles,
        stopped: impl Fn() -> bool + Clone + Send + 'static,
        mut visit: impl FnMut(&str) -> Result<bool>,
    ) -> Result<NamedVisit> {
        let selector = carried(lookup)?;
        let ended = self.interruptible(stopped.clone(), |index| {
            let live = || -> Result<()> {
                ensure!(!stopped(), "the visit of a name ran out of time");
                Ok(())
            };
            let mut looked_at = 0u64;
            let most = admitted.files.len();
            let mut places = (most > ASKED_ONE_BY_ONE).then(Vec::new);
            if places.is_some() {
                index.carriers(&selector, |row| {
                    if looked_at == most as u64 {
                        places = None;
                        return Ok(false);
                    }
                    live()?;
                    looked_at += 1;
                    if let Some(places) = &mut places {
                        places.extend(admitted.place(row));
                    }
                    Ok(true)
                })?;
            }
            if let Some(mut places) = places {
                places.sort_unstable();
                for at in places {
                    live()?;
                    if !visit(&admitted.files[at].1)? {
                        return Ok(NamedVisit {
                            finished: false,
                            looked_at,
                        });
                    }
                }
                return Ok(NamedVisit {
                    finished: true,
                    looked_at,
                });
            }
            for (row, path) in &admitted.files {
                live()?;
                looked_at += 1;
                if index.carries(&selector, *row)? && !visit(path)? {
                    return Ok(NamedVisit {
                        finished: false,
                        looked_at,
                    });
                }
            }
            Ok(NamedVisit {
                finished: true,
                looked_at,
            })
        })?;
        self.token()?;
        Ok(ended)
    }

    /// The files that carry the name of `lookup`, that this reader accepts and
    /// that `admitted` does not hold, or nothing when there are more than
    /// `most`.
    pub fn named_elsewhere(
        &self,
        lookup: Lookup<'_>,
        admitted: &AdmittedFiles,
        most: usize,
        stopped: impl Fn() -> bool + Clone + Send + 'static,
    ) -> Result<Option<Vec<String>>> {
        let selector = carried(lookup)?;
        let mut found = Some(Vec::new());
        self.interruptible(stopped, |index| {
            index.carriers(&selector, |row| {
                if admitted.place(row).is_some() {
                    return Ok(true);
                }
                let path = index.path_of(row)?;
                if !self.accepts_path(&path) {
                    return Ok(true);
                }
                if let Some(paths) = &mut found {
                    if paths.len() == most {
                        found = None;
                        return Ok(false);
                    }
                    paths.push(path);
                }
                Ok(true)
            })
        })?;
        self.token()?;
        Ok(found)
    }

    /// The plain index always stores terminal-call selectors (index CONTRACT.md).
    pub fn terminal_call_postings_complete(&self) -> Result<bool> {
        self.live()?;
        Ok(true)
    }
    /// Visit the files that `lookup` names under `prefix`, in path order and
    /// with their languages, until `visit` returns false.
    /// Returns whether the last one was reached. Only files that this reader's
    /// scope and source policy admit are visited, and nothing is collected or
    /// counted here, so a file that the caller passes over uses up no bound.
    /// `visit` runs while the index is held and must not reenter this reader.
    /// `stopped` ends the walk with an error, before each file and also inside
    /// SQLite.
    pub fn walk_paths(
        &self,
        lookup: Lookup<'_>,
        prefix: &str,
        stopped: impl Fn() -> bool + Clone + Send + 'static,
        mut visit: impl FnMut(&str, &str) -> Result<bool>,
    ) -> Result<bool> {
        let engine = lookup.engine();
        let finished = self.interruptible(stopped.clone(), |index| {
            index.walk(&engine, prefix, |path, language| {
                ensure!(!stopped(), "the path walk ran out of time");
                if self.accepts_path(path) {
                    visit(path, language)
                } else {
                    Ok(true)
                }
            })
        })?;
        self.token()?;
        Ok(finished)
    }
    /// Authenticates all fixed shards before deciding absence or pagination.
    /// Only at most limit+1 matching paths are retained in memory. A caller's
    /// continuation must additionally bind the exact current token and filters.
    pub fn lookup_paths(
        &self,
        lookup: Lookup<'_>,
        prefix: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<PathPage> {
        self.lookup_paths_filtered(lookup, prefix, after, limit, |_| Ok(true))
    }
    /// Additional immutable candidate selection, after existing read/policy
    /// authority and before bounded pagination. Predicate errors refuse the
    /// lookup; they never establish an empty result. The predicate must not
    /// reenter this reader or read live sources.
    pub fn lookup_paths_filtered(
        &self,
        lookup: Lookup<'_>,
        prefix: &str,
        after: Option<&str>,
        limit: usize,
        select: impl FnMut(&str) -> Result<bool>,
    ) -> Result<PathPage> {
        self.lookup_paths_filtered_checked(lookup, prefix, after, limit, select, || Ok(()))
    }
    /// Cooperative work checks run before every shard, candidate and final
    /// artifact validation, including candidates rejected by scope or selection.
    /// The checkpoint receives no indexed data and errors refuse the whole lookup.
    /// Selection still runs only after existing read/policy authority.
    pub fn lookup_paths_filtered_checked(
        &self,
        lookup: Lookup<'_>,
        prefix: &str,
        after: Option<&str>,
        limit: usize,
        mut select: impl FnMut(&str) -> Result<bool>,
        mut checkpoint: impl FnMut() -> Result<()>,
    ) -> Result<PathPage> {
        ensure!(
            prefix.len() <= 8192
                && after.is_none_or(valid_current_path)
                && (1..=100_000).contains(&limit),
            "invalid current path lookup bounds"
        );
        let engine = lookup.engine();
        // Pages arrive in path order; filters run before the caller's limit.
        let mut paths = Vec::new();
        let mut bytes = 0usize;
        let mut cursor = after.map(str::to_owned);
        let mut truncated = false;
        'pages: loop {
            checkpoint()?;
            let page = self.with_index(|index| {
                index.lookup(&engine, prefix, cursor.as_deref(), crate::index::MAX_PAGE)
            })?;
            for path in page.paths {
                checkpoint()?;
                if self.accepts_path(&path) && select(&path)? {
                    if paths.len() == limit {
                        truncated = true;
                        break 'pages;
                    }
                    bytes = bytes
                        .checked_add(path.len())
                        .context("current path page byte overflow")?;
                    ensure!(
                        bytes <= MAX_CHANGED_BYTES,
                        "current path page byte limit exceeded"
                    );
                    paths.push(path);
                }
            }
            match page.next_after {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        checkpoint()?;
        self.live()?;
        let next_after = truncated.then(|| paths.last().expect("nonempty page").clone());
        Ok(PathPage { paths, next_after })
    }
}
