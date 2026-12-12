// SPDX-License-Identifier: Apache-2.0
//! Bounded, rooted Git reads for Bearing A22. The product never runs Git.

use airk_process::directory::{OpenedDirectory, identity};
use flate2::{Decompress, FlushDecompress, Status};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use tokio::time::Instant;

const MAX_METADATA: usize = 1024 * 1024;
const MAX_INDEX: usize = 4 * 1024 * 1024;
const MAX_PACK: u64 = 512 * 1024 * 1024;
const MAX_PACK_FILES: usize = 32;
const MAX_COMPRESSED: usize = 512 * 1024;
const MAX_OBJECT: usize = 256 * 1024;
const MAX_DELTAS: usize = 24;
const MAX_IO: usize = 16 * 1024 * 1024;
const MAX_DECODED: usize = 8 * 1024 * 1024;
const MAX_COMMITS: usize = 1024;
const MAX_RANGE: usize = 256;
const MAX_TAGS: usize = 128;
const MAX_TAG_DEPTH: usize = 8;
const MAX_MIGRATION_TREES: usize = 128;
const MAX_MIGRATIONS: usize = 32;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Error {
    Unsupported,
    IncompleteHistory,
    AmbiguousRef,
    MissingRef,
    NonAncestor,
    Corrupt,
    Limit,
    Late,
}

type Result<T> = std::result::Result<T, Error>;
pub(super) type Id = [u8; 20];

/// Only a decoded Git commit whose content hashes to this ID produces the proof.
#[derive(Clone, Copy)]
pub(in crate::service_runtime::agent_hooks) struct VerifiedCommitId(Id);

impl VerifiedCommitId {
    pub(in crate::service_runtime::agent_hooks) fn matches(self, text: &str) -> bool {
        text == hex(self.0)
    }
}

fn oid(text: &str) -> Result<Id> {
    if text.len() != 40 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(Error::Corrupt);
    }
    let mut id = [0; 20];
    for (i, pair) in text.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        let hex = std::str::from_utf8(pair).map_err(|_| Error::Corrupt)?;
        id[i] = u8::from_str_radix(hex, 16).map_err(|_| Error::Corrupt)?;
    }
    Ok(id)
}

pub(super) fn hex(id: Id) -> String {
    use std::fmt::Write;
    let mut result = String::with_capacity(40);
    for byte in id {
        let _ = write!(result, "{byte:02x}");
    }
    result
}

fn text(bytes: &[u8]) -> Result<&str> {
    std::str::from_utf8(bytes).map_err(|_| Error::Corrupt)
}

fn header(body: &[u8]) -> Result<&[u8]> {
    let end = body
        .windows(2)
        .position(|pair| pair == b"\n\n")
        .ok_or(Error::Corrupt)?;
    Ok(&body[..end])
}

fn optional<T>(result: io::Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Error::IncompleteHistory),
    }
}

fn file(root: &OpenedDirectory, path: &str, strict: bool) -> Result<Option<File>> {
    let mut directory = root.clone();
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            let name = OsStr::new(part);
            return optional(if strict {
                directory.open_regular_file(name)
            } else {
                directory.open_file(name)
            });
        }
        let Some(child) = optional(directory.open_child(OsStr::new(part)))? else {
            return Ok(None);
        };
        directory = child;
    }
    Err(Error::Corrupt)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Ref {
    pub(super) commit: Id,
    name: String,
    raw: Id,
}

impl Ref {
    pub(super) fn tag_name(&self) -> &str {
        self.name.strip_prefix("refs/tags/").unwrap_or(&self.name)
    }

    pub(super) fn is_annotated(&self) -> bool {
        self.raw != self.commit
    }
}

#[derive(Debug)]
pub(super) struct Range {
    pub(super) base: Id,
    pub(super) head: Id,
    pub(super) commits: Vec<Id>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Commit,
    Tag,
    Tree,
    Blob,
}

struct Object {
    kind: Kind,
    body: Vec<u8>,
}

struct TreeEntry<'a> {
    mode: &'a [u8],
    name: &'a [u8],
    id: Id,
}

pub(super) struct Migration {
    pub(super) path: String,
    pub(super) has_reverse: bool,
}

fn migration_name(name: &str) -> Option<(&str, bool)> {
    let name = name.strip_suffix(".sql")?;
    let (stem, reverse) = [".down", ".revert", "_down", "_revert"]
        .into_iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .map_or((name.strip_suffix(".up").unwrap_or(name), false), |stem| {
            (stem, true)
        });
    let (ordinal, label) = stem.split_once(['_', '-'])?;
    ((3..=16).contains(&ordinal.len())
        && ordinal.bytes().all(|byte| byte.is_ascii_digit())
        && !label.is_empty()
        && label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte)))
    .then_some((stem, reverse))
}

pub(super) struct Store<'a> {
    root: OpenedDirectory,
    #[cfg(windows)]
    root_path: std::path::PathBuf,
    git: OpenedDirectory,
    objects: OpenedDirectory,
    pack_dir: Option<OpenedDirectory>,
    pack_names: Vec<String>,
    packs: Option<Vec<Pack>>,
    cancel: &'a AtomicBool,
    deadline: Instant,
    bytes: usize,
    decoded: usize,
    // Retain parent IDs and optional proofs, never commit messages.
    parents: BTreeMap<Id, Vec<Id>>,
    verified: Option<BTreeSet<Id>>,
}

impl<'a> Store<'a> {
    pub(super) fn open(root: &Path, cancel: &'a AtomicBool, deadline: Instant) -> Result<Self> {
        Self::open_inner(root, cancel, deadline, false)
    }

    pub(super) fn open_verified(
        root: &Path,
        cancel: &'a AtomicBool,
        deadline: Instant,
    ) -> Result<Self> {
        Self::open_inner(root, cancel, deadline, true)
    }

    fn open_inner(
        root: &Path,
        cancel: &'a AtomicBool,
        deadline: Instant,
        strict: bool,
    ) -> Result<Self> {
        if cancel.load(Ordering::Relaxed) || Instant::now() >= deadline {
            return Err(Error::Late);
        }
        #[cfg(windows)]
        let root_path = root.to_owned();
        let root = OpenedDirectory::open(root).map_err(|_| Error::Unsupported)?;
        let git = root
            .open_child(OsStr::new(".git"))
            .map_err(|_| Error::Unsupported)?;
        let objects = git
            .open_child(OsStr::new("objects"))
            .map_err(|_| Error::IncompleteHistory)?;
        let pack_dir = optional(objects.open_child(OsStr::new("pack")))?;
        let mut store = Self {
            root,
            #[cfg(windows)]
            root_path,
            git,
            objects,
            pack_dir,
            pack_names: Vec::new(),
            packs: None,
            cancel,
            deadline,
            bytes: 0,
            decoded: 0,
            parents: BTreeMap::new(),
            verified: strict.then(BTreeSet::new),
        };
        for path in [
            "commondir",
            "shallow",
            "info/grafts",
            "objects/info/alternates",
            "objects/info/http-alternates",
            "objects/info/commit-graph",
            "objects/pack/multi-pack-index",
        ] {
            store.tick()?;
            if file(&store.git, path, strict)?.is_some() {
                return Err(Error::Unsupported);
            }
        }
        if let Some(info) = optional(store.objects.open_child(OsStr::new("info")))?
            && optional(info.open_child(OsStr::new("commit-graphs")))?.is_some()
        {
            return Err(Error::Unsupported);
        }
        if let Some(refs) = optional(store.git.open_child(OsStr::new("refs")))?
            && optional(refs.open_child(OsStr::new("replace")))?.is_some()
        {
            return Err(Error::Unsupported);
        }
        let config = store.git_bytes("config")?.ok_or(Error::IncompleteHistory)?;
        let config = text(&config)?.to_ascii_lowercase();
        if config.lines().any(|line| {
            let line = line.trim();
            line.starts_with("[extensions")
                || line.starts_with("[include")
                || line.starts_with("promisor")
        }) {
            return Err(Error::Unsupported);
        }
        if let Some(dir) = &store.pack_dir {
            store.pack_names = pack_names(dir, &store)?;
        }
        Ok(store)
    }

    pub(super) fn tick(&self) -> Result<()> {
        if self.cancel.load(Ordering::Relaxed) || Instant::now() >= self.deadline {
            return Err(Error::Late);
        }
        Ok(())
    }

    pub(super) fn same_root(&self, path: &Path) -> Result<bool> {
        self.tick()?;
        let current = OpenedDirectory::open(path).map_err(|_| Error::IncompleteHistory)?;
        let git = current
            .open_child(OsStr::new(".git"))
            .map_err(|_| Error::IncompleteHistory)?;
        Ok(current
            .identity()
            .ok()
            .zip(self.root.identity().ok())
            .is_some_and(|(a, b)| a == b)
            && git
                .identity()
                .ok()
                .zip(self.git.identity().ok())
                .is_some_and(|(a, b)| a == b))
    }

    fn read(&mut self, mut file: File, limit: usize) -> Result<Vec<u8>> {
        let metadata = file.metadata().map_err(|_| Error::IncompleteHistory)?;
        let len = usize::try_from(metadata.len()).map_err(|_| Error::Limit)?;
        if len > limit {
            return Err(Error::Limit);
        }
        let data = self.region(&mut file, 0, len)?;
        let after = file.metadata().map_err(|_| Error::IncompleteHistory)?;
        if metadata.len() != after.len()
            || metadata
                .modified()
                .ok()
                .zip(after.modified().ok())
                .is_none_or(|(before, after)| before != after)
        {
            return Err(Error::IncompleteHistory);
        }
        Ok(data)
    }

    fn region(&mut self, file: &mut File, start: u64, count: usize) -> Result<Vec<u8>> {
        self.tick()?;
        self.bytes = self
            .bytes
            .checked_add(count)
            .filter(|n| *n <= MAX_IO)
            .ok_or(Error::Limit)?;
        file.seek(SeekFrom::Start(start))
            .map_err(|_| Error::IncompleteHistory)?;
        let mut data = vec![0; count];
        for chunk in data.chunks_mut(8192) {
            self.tick()?;
            file.read_exact(chunk)
                .map_err(|_| Error::IncompleteHistory)?;
        }
        Ok(data)
    }

    fn git_bytes(&mut self, path: &str) -> Result<Option<Vec<u8>>> {
        self.tick()?;
        file(&self.git, path, self.verified.is_some())?
            .map(|f| self.read(f, MAX_METADATA))
            .transpose()
    }

    fn commit_tree(&mut self, commit: Id) -> Result<Id> {
        let commit = self.object(commit, &mut Vec::new())?;
        if commit.kind != Kind::Commit {
            return Err(Error::Corrupt);
        }
        let first = commit
            .body
            .split(|byte| *byte == b'\n')
            .next()
            .ok_or(Error::Corrupt)?;
        oid(text(first.strip_prefix(b"tree ").ok_or(Error::Corrupt)?)?)
    }

    fn tree_body(&mut self, id: Id) -> Result<Vec<u8>> {
        let tree = self.object(id, &mut Vec::new())?;
        if tree.kind != Kind::Tree {
            return Err(Error::Corrupt);
        }
        Ok(tree.body)
    }

    fn tree_entries<'b>(&self, body: &'b [u8]) -> Result<Vec<TreeEntry<'b>>> {
        let mut bytes = Cursor(body);
        let mut entries = Vec::new();
        while !bytes.0.is_empty() {
            self.tick()?;
            if entries.len() >= 256 {
                return Err(Error::Limit);
            }
            let end = bytes
                .0
                .iter()
                .position(|byte| *byte == 0)
                .ok_or(Error::Corrupt)?;
            let entry = bytes.take(end + 1)?;
            let split = entry
                .iter()
                .position(|byte| *byte == b' ')
                .ok_or(Error::Corrupt)?;
            entries.push(TreeEntry {
                mode: &entry[..split],
                name: entry.get(split + 1..end).ok_or(Error::Corrupt)?,
                id: bytes.take(20)?.try_into().map_err(|_| Error::Corrupt)?,
            });
        }
        Ok(entries)
    }

    fn tree_child(&mut self, tree: Id, component: &str, blob: bool) -> Result<Option<Id>> {
        let body = self.tree_body(tree)?;
        let mut selected = None;
        for entry in self.tree_entries(&body)? {
            if entry.name == component.as_bytes() {
                if selected.is_some() {
                    return Err(Error::Corrupt);
                }
                match (blob, entry.mode) {
                    (true, b"100644" | b"100755") | (false, b"40000") => selected = Some(entry.id),
                    _ => return Err(Error::Unsupported),
                }
            }
        }
        Ok(selected)
    }

    /// Follow one authorized handoff path. Sibling trees are never opened.
    pub(super) fn handoff_blob(&mut self, head: Id, path: &str) -> Result<Option<Vec<u8>>> {
        if !airk_core::agent_assist::valid_history_path(path) {
            return Err(Error::Unsupported);
        }
        self.blob_at(head, path)
    }

    pub(super) fn observed_blob(&mut self, head: Id, path: &str) -> Result<Option<Vec<u8>>> {
        if path.starts_with("refs/") || !airk_core::agent_assist::valid_history_ref(path) {
            return Err(Error::Unsupported);
        }
        self.blob_at(head, path)
    }

    pub(super) fn codeowners_blob(&mut self, head: Id) -> Result<Option<(&'static str, Vec<u8>)>> {
        for path in [".github/CODEOWNERS", "CODEOWNERS", "docs/CODEOWNERS"] {
            if let Some(blob) = self.blob_at(head, path)? {
                return Ok(Some((path, blob)));
            }
        }
        Ok(None)
    }

    fn blob_at(&mut self, head: Id, path: &str) -> Result<Option<Vec<u8>>> {
        let mut components = path.split('/').peekable();
        if components.clone().count() > 8 {
            return Err(Error::Limit);
        }
        let mut id = self.commit_tree(head)?;
        while let Some(component) = components.next() {
            let Some(next) = self.tree_child(id, component, components.peek().is_none())? else {
                return Ok(None);
            };
            id = next;
        }
        let blob = self.object(id, &mut Vec::new())?;
        if blob.kind != Kind::Blob {
            return Err(Error::Corrupt);
        }
        Ok(Some(blob.body))
    }

    fn scoped_tree(&mut self, commit: Id, scope: &str) -> Result<Option<Id>> {
        let mut tree = self.commit_tree(commit)?;
        if !scope.is_empty() {
            if !airk_core::agent_assist::valid_history_ref(scope) || scope.split('/').count() >= 8 {
                return Err(Error::Unsupported);
            }
            for component in scope.split('/') {
                let Some(child) = self.tree_child(tree, component, false)? else {
                    return Ok(None);
                };
                tree = child;
            }
        }
        Ok(Some(tree))
    }

    /// Compare candidate trees against the release tree. No migration blob is read.
    pub(super) fn added_migrations(
        &mut self,
        base: Id,
        head: Id,
        scope: &str,
    ) -> Result<Vec<Migration>> {
        let old = self.scoped_tree(base, scope)?;
        let new = self
            .scoped_tree(head, scope)?
            .ok_or(Error::IncompleteHistory)?;
        let mut pending = vec![(scope.to_owned(), old, new)];
        let mut visited = 0;
        let mut added = Vec::new();
        while let Some((path, old, new)) = pending.pop() {
            self.tick()?;
            if old == Some(new) {
                continue;
            }
            visited += 1;
            if visited > MAX_MIGRATION_TREES || path.split('/').count() >= 8 {
                return Err(Error::Limit);
            }
            let before = old
                .map(|id| self.tree_body(id))
                .transpose()?
                .unwrap_or_default();
            let after = self.tree_body(new)?;
            let before = self.tree_entries(&before)?;
            let after = self.tree_entries(&after)?;
            let by_name: BTreeMap<_, _> = before.iter().map(|entry| (entry.name, entry)).collect();
            if by_name.len() != before.len()
                || after
                    .iter()
                    .map(|entry| entry.name)
                    .collect::<BTreeSet<_>>()
                    .len()
                    != after.len()
            {
                return Err(Error::Corrupt);
            }

            let in_migrations = path.rsplit('/').next().is_some_and(|path| {
                matches!(
                    path,
                    "migrations" | "schema-migrations" | "schema_migrations"
                )
            });
            let mut reverse_files = BTreeSet::new();
            if in_migrations {
                for entry in &after {
                    if matches!(entry.mode, b"100644" | b"100755")
                        && let Some((stem, true)) = migration_name(text(entry.name)?)
                    {
                        reverse_files.insert(stem);
                    }
                }
            }

            for entry in &after {
                self.tick()?;
                let old = by_name.get(entry.name).copied();
                if entry.mode == b"40000" {
                    let old = old
                        .filter(|entry| entry.mode == b"40000")
                        .map(|entry| entry.id);
                    if old != Some(entry.id) {
                        let name = text(entry.name)?;
                        if !airk_core::agent_assist::valid_history_ref(name) || name.contains('/') {
                            return Err(Error::Unsupported);
                        }
                        let child = if path.is_empty() {
                            name.to_owned()
                        } else {
                            format!("{path}/{name}")
                        };
                        if pending.len() >= MAX_MIGRATION_TREES {
                            return Err(Error::Limit);
                        }
                        pending.push((child, old, entry.id));
                    }
                } else if in_migrations
                    && matches!(entry.mode, b"100644" | b"100755")
                    && old.is_none_or(|entry| !matches!(entry.mode, b"100644" | b"100755"))
                    && let Some((stem, false)) = migration_name(text(entry.name)?)
                {
                    let path = format!("{path}/{}", text(entry.name)?);
                    if !airk_core::agent_assist::valid_history_path(&path)
                        || added.len() >= MAX_MIGRATIONS
                    {
                        return Err(Error::Limit);
                    }
                    added.push(Migration {
                        path,
                        has_reverse: reverse_files.contains(stem),
                    });
                }
            }
        }
        added.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        Ok(added)
    }

    fn packed_refs(&mut self) -> Result<BTreeMap<String, Id>> {
        let bytes = self.git_bytes("packed-refs")?.unwrap_or_default();
        let mut result = BTreeMap::new();
        for line in text(&bytes)?.lines() {
            self.tick()?;
            if line.is_empty() || line.starts_with(['#', '^']) {
                continue;
            }
            let (hash, name) = line.split_once(' ').ok_or(Error::Corrupt)?;
            if name.starts_with("refs/replace/") {
                return Err(Error::Unsupported);
            }
            // Match Git ref names literally. Unrelated names never become opens.
            if name.starts_with("refs/") && result.insert(name.to_owned(), oid(hash)?).is_some() {
                return Err(Error::Corrupt);
            }
        }
        Ok(result)
    }

    fn raw_ref(&mut self, name: &str, packed: &BTreeMap<String, Id>) -> Result<Option<Id>> {
        let mut name = name.to_owned();
        for _ in 0..4 {
            self.tick()?;
            let Some(bytes) = self.git_bytes(&name)? else {
                return Ok(packed.get(&name).copied());
            };
            let value = text(&bytes)?.trim_end_matches(['\r', '\n']);
            if let Some(target) = value.strip_prefix("ref: ") {
                if !target.starts_with("refs/")
                    || !airk_core::agent_assist::valid_history_ref(target)
                {
                    return Err(Error::Unsupported);
                }
                name = target.to_owned();
            } else {
                return oid(value).map(Some);
            }
        }
        Err(Error::Unsupported)
    }

    pub(super) fn resolve(&mut self, selector: &str) -> Result<Ref> {
        if !airk_core::agent_assist::valid_history_ref(selector) {
            return Err(Error::Unsupported);
        }
        let packed = self.packed_refs()?;
        let (name, raw) = if let Ok(id) = oid(selector) {
            (hex(id), id)
        } else if selector == "HEAD" || selector.starts_with("refs/") {
            (
                selector.to_owned(),
                self.raw_ref(selector, &packed)?.ok_or(Error::MissingRef)?,
            )
        } else {
            let branch = format!("refs/heads/{selector}");
            let tag = format!("refs/tags/{selector}");
            match (
                self.raw_ref(&branch, &packed)?,
                self.raw_ref(&tag, &packed)?,
            ) {
                (Some(_), Some(_)) => return Err(Error::AmbiguousRef),
                (Some(id), None) => (branch, id),
                (None, Some(id)) => (tag, id),
                (None, None) => return Err(Error::MissingRef),
            }
        };
        self.peel(name, raw)
    }

    fn peel(&mut self, name: String, raw: Id) -> Result<Ref> {
        let mut commit = raw;
        let mut expected = None;
        for _ in 0..8 {
            let object = self.object(commit, &mut Vec::new())?;
            if expected.is_some_and(|kind| kind != object.kind) {
                return Err(Error::Corrupt);
            }
            match object.kind {
                Kind::Tree | Kind::Blob => return Err(Error::Unsupported),
                Kind::Commit => {
                    self.remember(commit, &object.body)?;
                    return Ok(Ref { commit, name, raw });
                }
                Kind::Tag => {
                    let mut lines = text(&object.body)?.lines();
                    commit = oid(lines
                        .next()
                        .and_then(|l| l.strip_prefix("object "))
                        .ok_or(Error::Corrupt)?)?;
                    expected = match lines.next() {
                        Some("type commit") => Some(Kind::Commit),
                        Some("type tag") => Some(Kind::Tag),
                        _ => return Err(Error::Unsupported),
                    };
                }
            }
        }
        Err(Error::Limit)
    }

    pub(super) fn tags(&mut self) -> Result<BTreeMap<String, Id>> {
        let packed = self.packed_refs()?;
        let mut tags = BTreeMap::new();
        for (name, id) in &packed {
            self.tick()?;
            if let Some(tag) = name.strip_prefix("refs/tags/") {
                if !airk_core::agent_assist::valid_release_tag(tag) {
                    return Err(Error::Unsupported);
                }
                if tags.len() == MAX_TAGS {
                    return Err(Error::Limit);
                }
                tags.insert(tag.to_owned(), *id);
            }
        }
        if let Some(refs) = optional(self.git.open_child(OsStr::new("refs")))?
            && let Some(loose_tags) = optional(refs.open_child(OsStr::new("tags")))?
        {
            let mut names = Vec::new();
            let mut visited = 0;
            self.collect_tag_names(&loose_tags, "", 1, &mut visited, &mut names)?;
            for tag in names {
                self.tick()?;
                let id = self
                    .raw_ref(&format!("refs/tags/{tag}"), &packed)?
                    .ok_or(Error::IncompleteHistory)?;
                tags.insert(tag, id);
                if tags.len() > MAX_TAGS {
                    return Err(Error::Limit);
                }
            }
        }
        Ok(tags)
    }

    fn collect_tag_names(
        &self,
        dir: &OpenedDirectory,
        prefix: &str,
        depth: usize,
        visited: &mut usize,
        names: &mut Vec<String>,
    ) -> Result<()> {
        if depth > MAX_TAG_DEPTH {
            return Err(Error::Limit);
        }
        let relative = format!(".git/refs/tags/{prefix}");
        for name in directory_names(dir, &relative, self)? {
            self.tick()?;
            *visited += 1;
            if *visited > MAX_TAGS {
                return Err(Error::Limit);
            }
            let tag = format!("{prefix}{}", name.to_str().ok_or(Error::Unsupported)?);
            if !airk_core::agent_assist::valid_release_tag(&tag) {
                return Err(Error::Unsupported);
            }
            if let Ok(child) = dir.open_child(&name) {
                self.collect_tag_names(&child, &format!("{tag}/"), depth + 1, visited, names)?;
            } else {
                names.push(tag);
            }
        }
        Ok(())
    }

    pub(super) fn release_tag(&mut self, tag: &str, tags: &BTreeMap<String, Id>) -> Result<Ref> {
        let raw = *tags.get(tag).ok_or(Error::MissingRef)?;
        self.peel(format!("refs/tags/{tag}"), raw)
    }

    pub(super) fn previous_tag_matching(
        &mut self,
        release: &Ref,
        tags: &BTreeMap<String, Id>,
        include: impl Fn(&str) -> bool,
    ) -> Result<Ref> {
        let mut tagged = BTreeMap::new();
        for tag in tags
            .keys()
            .filter(|tag| tag.as_str() != release.tag_name() && include(tag))
        {
            self.tick()?;
            let candidate = self.release_tag(tag, tags)?;
            if candidate.commit != release.commit {
                tagged
                    .entry(candidate.commit)
                    .or_insert_with(Vec::new)
                    .push(candidate);
            }
        }
        let mut seen = BTreeSet::from([release.commit]);
        let mut pending = self.parents(release.commit)?.to_vec();
        while !pending.is_empty() {
            let mut nearest = None;
            let mut next = Vec::new();
            for id in pending {
                self.tick()?;
                if seen.insert(id) {
                    if let Some(candidates) = tagged.get(&id) {
                        if candidates.len() != 1 || nearest.is_some() {
                            return Err(Error::AmbiguousRef);
                        }
                        nearest = candidates.first();
                    }
                    next.extend_from_slice(self.parents(id)?);
                }
            }
            if let Some(previous) = nearest {
                return Ok(previous.clone());
            }
            pending = next;
        }
        Err(Error::MissingRef)
    }

    pub(super) fn release_date(&mut self, release: &Ref) -> Result<time::Date> {
        let object = self.object(release.raw, &mut Vec::new())?;
        let field = match object.kind {
            Kind::Tag => b"tagger ".as_slice(),
            Kind::Commit if release.raw == release.commit => b"committer ".as_slice(),
            _ => return Err(Error::Corrupt),
        };
        let data = header(&object.body)?
            .split(|&byte| byte == b'\n')
            .find_map(|line| line.strip_prefix(field))
            .ok_or(Error::Corrupt)?;
        let (_, timestamp) = text(data)?.rsplit_once("> ").ok_or(Error::Corrupt)?;
        let (seconds, zone) = timestamp.split_once(' ').ok_or(Error::Corrupt)?;
        if zone.len() != 5
            || !zone.starts_with(['-', '+'])
            || !zone.as_bytes()[1..].iter().all(u8::is_ascii_digit)
        {
            return Err(Error::Corrupt);
        }
        let seconds = seconds.parse().map_err(|_| Error::Corrupt)?;
        time::OffsetDateTime::from_unix_timestamp(seconds)
            .map(|instant| instant.date())
            .map_err(|_| Error::Corrupt)
    }

    /// A bounded commit record on one linear segment. Merge histories are outside C10.
    pub(super) fn linear_revision(&mut self, id: Id) -> Result<(Option<Id>, String)> {
        const MAX_MESSAGE: usize = 16 * 1024;
        let object = self.object(id, &mut Vec::new())?;
        if object.kind != Kind::Commit {
            return Err(Error::Corrupt);
        }
        self.remember(id, &object.body)?;
        let parent = match self.parents[&id].as_slice() {
            [] => None,
            [parent] => Some(*parent),
            _ => return Err(Error::Unsupported),
        };
        let offset = header(&object.body)?.len() + 2;
        let message = &object.body[offset..];
        if message.len() > MAX_MESSAGE {
            return Err(Error::Limit);
        }
        Ok((parent, text(message)?.to_owned()))
    }

    fn remember(&mut self, id: Id, body: &[u8]) -> Result<()> {
        if self.parents.contains_key(&id) {
            return Ok(());
        }
        if self.parents.len() >= MAX_COMMITS {
            return Err(Error::Limit);
        }
        let mut lines = body.split(|byte| *byte == b'\n').peekable();
        let tree = lines
            .next()
            .and_then(|line| line.strip_prefix(b"tree "))
            .ok_or(Error::Corrupt)?;
        oid(text(tree)?)?;
        let mut parents = Vec::new();
        while let Some(parent) = lines.peek().and_then(|line| line.strip_prefix(b"parent ")) {
            if parents.len() >= 32 {
                return Err(Error::Limit);
            }
            parents.push(oid(text(parent)?)?);
            lines.next();
        }
        if !lines
            .next()
            .is_some_and(|line| line.starts_with(b"author "))
            || !lines
                .next()
                .is_some_and(|line| line.starts_with(b"committer "))
        {
            return Err(Error::Corrupt);
        }
        self.parents.insert(id, parents);
        Ok(())
    }

    fn parents(&mut self, id: Id) -> Result<&[Id]> {
        if !self.parents.contains_key(&id) {
            let object = self.object(id, &mut Vec::new())?;
            if object.kind != Kind::Commit {
                return Err(Error::Corrupt);
            }
            self.remember(id, &object.body)?;
        }
        Ok(&self.parents[&id])
    }

    /// Prove before/after wording along one bounded history path.
    pub(super) fn on_first_parent(&mut self, base: Id, mut head: Id) -> Result<bool> {
        for _ in 0..MAX_RANGE {
            self.tick()?;
            if head == base {
                return Ok(true);
            }
            let Some(&parent) = self.parents(head)?.first() else {
                return Ok(false);
            };
            head = parent;
        }
        Ok(head == base)
    }

    pub(super) fn range(&mut self, base: &Ref, head: &Ref) -> Result<Range> {
        Ok(Range {
            base: base.commit,
            head: head.commit,
            commits: self.walk_range(base.commit, head.commit, MAX_RANGE)?,
        })
    }

    pub(super) fn count_after(&mut self, base: &Ref, head: &Ref) -> Result<usize> {
        self.walk_range(base.commit, head.commit, MAX_COMMITS)
            .map(|range| range.len())
    }

    fn walk_range(&mut self, base: Id, head: Id, limit: usize) -> Result<Vec<Id>> {
        let mut excluded = BTreeSet::new();
        let mut pending = vec![base];
        while let Some(id) = pending.pop() {
            self.tick()?;
            if excluded.insert(id) {
                pending.extend_from_slice(self.parents(id)?);
            }
        }
        let mut found_base = false;
        let mut seen = BTreeSet::new();
        let mut commits = Vec::new();
        pending.push(head);
        while let Some(id) = pending.pop() {
            self.tick()?;
            if excluded.contains(&id) {
                found_base |= id == base;
            } else if seen.insert(id) {
                if commits.len() >= limit {
                    return Err(Error::Limit);
                }
                commits.push(id);
                pending.extend(self.parents(id)?.iter().rev().copied());
            }
        }
        if !found_base {
            return Err(Error::NonAncestor);
        }
        Ok(commits)
    }

    fn inflate(&mut self, input: &[u8], expected: Option<usize>) -> Result<Vec<u8>> {
        let limit = expected.unwrap_or(MAX_OBJECT + 48);
        if limit > MAX_OBJECT + 48 {
            return Err(Error::Limit);
        }
        let mut inflated = Vec::new();
        let mut zlib = Decompress::new(true);
        let mut buffer = [0; 8192];
        loop {
            self.tick()?;
            let before_in = zlib.total_in() as usize;
            let before_out = zlib.total_out() as usize;
            let status = zlib
                .decompress(&input[before_in..], &mut buffer, FlushDecompress::None)
                .map_err(|_| Error::Corrupt)?;
            let count = zlib.total_out() as usize - before_out;
            self.charge_decoded(count)?;
            if before_out + count > limit {
                return Err(Error::Limit);
            }
            inflated.extend_from_slice(&buffer[..count]);
            if status == Status::StreamEnd {
                if zlib.total_in() as usize != input.len()
                    || expected.is_some_and(|n| n != inflated.len())
                {
                    return Err(Error::Corrupt);
                }
                return Ok(inflated);
            }
            if before_in == zlib.total_in() as usize && count == 0 {
                return Err(Error::Corrupt);
            }
        }
    }

    fn charge_decoded(&mut self, count: usize) -> Result<()> {
        self.decoded = self
            .decoded
            .checked_add(count)
            .filter(|n| *n <= MAX_DECODED)
            .ok_or(Error::Limit)?;
        Ok(())
    }

    fn object(&mut self, id: Id, active: &mut Vec<(usize, u64)>) -> Result<Object> {
        self.tick()?;
        let hash = hex(id);
        let path = format!("{}/{}", &hash[..2], &hash[2..]);
        if let Some(file) = file(&self.objects, &path, self.verified.is_some())? {
            let data = self.read(file, MAX_COMPRESSED)?;
            let object = self.inflate(&data, None)?;
            let n = object.iter().position(|b| *b == 0).ok_or(Error::Corrupt)?;
            let (kind, size) = text(&object[..n])?.split_once(' ').ok_or(Error::Corrupt)?;
            let body = &object[n + 1..];
            if size.parse::<usize>().ok() != Some(body.len()) || body.len() > MAX_OBJECT {
                return Err(Error::Corrupt);
            }
            let kind = match kind {
                "commit" => Kind::Commit,
                "tag" => Kind::Tag,
                "tree" => Kind::Tree,
                "blob" => Kind::Blob,
                _ => return Err(Error::Unsupported),
            };
            return self.verify_object(
                id,
                Object {
                    kind,
                    body: body.to_vec(),
                },
            );
        }
        if self.packs.is_none() {
            self.load_packs()?;
        }
        let location = self.packs.as_ref().and_then(|packs| {
            packs
                .iter()
                .enumerate()
                .find_map(|(i, p)| p.by_id.get(&id).map(|offset| (i, *offset)))
        });
        let (pack, offset) = location.ok_or(Error::IncompleteHistory)?;
        let object = self.packed_object(pack, offset, active)?;
        self.verify_object(id, object)
    }

    fn verify_object(&mut self, id: Id, object: Object) -> Result<Object> {
        if let Some(verified) = &mut self.verified {
            let kind = match object.kind {
                Kind::Commit => "commit",
                Kind::Tag => "tag",
                Kind::Tree => "tree",
                Kind::Blob => "blob",
            };
            let header = format!("{kind} {}\0", object.body.len());
            let mut hash = ring::digest::Context::new(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY);
            hash.update(header.as_bytes());
            hash.update(&object.body);
            if hash.finish().as_ref() != id {
                return Err(Error::Corrupt);
            }
            if object.kind == Kind::Commit {
                verified.insert(id);
            }
        }
        self.tick()?;
        Ok(object)
    }

    pub(super) fn commit_proof(&self, id: Id) -> Option<VerifiedCommitId> {
        self.verified
            .as_ref()?
            .contains(&id)
            .then_some(VerifiedCommitId(id))
    }

    fn load_packs(&mut self) -> Result<()> {
        let mut packs = Vec::new();
        for name in self.pack_names.clone() {
            self.tick()?;
            let dir = self.pack_dir.as_ref().ok_or(Error::Corrupt)?;
            let strict = self.verified.is_some();
            let idx = file(dir, &format!("{name}.idx"), strict)?.ok_or(Error::IncompleteHistory)?;
            let mut pack =
                file(dir, &format!("{name}.pack"), strict)?.ok_or(Error::IncompleteHistory)?;
            identity(&pack).map_err(|_| Error::IncompleteHistory)?;
            let len = pack.metadata().map_err(|_| Error::IncompleteHistory)?.len();
            if !(32..=MAX_PACK).contains(&len) {
                return Err(Error::Limit);
            }
            let index = self.read(idx, MAX_INDEX)?;
            let header = self.region(&mut pack, 0, 12)?;
            let trailer = self.region(&mut pack, len - 20, 20)?;
            packs.push(Pack::parse(
                pack,
                len - 20,
                &index,
                &header,
                &trailer,
                self,
            )?);
        }
        self.packs = Some(packs);
        Ok(())
    }

    fn packed_object(
        &mut self,
        index: usize,
        offset: u64,
        active: &mut Vec<(usize, u64)>,
    ) -> Result<Object> {
        self.tick()?;
        if active.len() >= MAX_DELTAS {
            return Err(Error::Limit);
        }
        if active.contains(&(index, offset)) {
            return Err(Error::Corrupt);
        }
        active.push((index, offset));
        let result = self.packed_entry(index, offset, active);
        active.pop();
        result
    }

    fn packed_entry(
        &mut self,
        index: usize,
        offset: u64,
        active: &mut Vec<(usize, u64)>,
    ) -> Result<Object> {
        let pack = &self.packs.as_ref().ok_or(Error::Corrupt)?[index];
        let end = *pack.ends.get(&offset).ok_or(Error::Corrupt)?;
        let size = usize::try_from(end - offset).map_err(|_| Error::Limit)?;
        if size > MAX_COMPRESSED {
            return Err(Error::Limit);
        }
        let mut file = pack
            .file
            .try_clone()
            .map_err(|_| Error::IncompleteHistory)?;
        let data = self.region(&mut file, offset, size)?;
        let mut cursor = Cursor(&data);
        let first = cursor.byte()?;
        let mut shift = 4;
        let length = cursor.varint(first, u64::from(first & 15), &mut shift)?;
        let length = usize::try_from(length)
            .ok()
            .filter(|n| *n <= MAX_OBJECT)
            .ok_or(Error::Limit)?;
        let kind = (first >> 4) & 7;
        let base = match kind {
            1..=4 => None,
            6 => {
                let mut part = cursor.byte()?;
                let mut distance = u64::from(part & 127);
                while part & 128 != 0 {
                    part = cursor.byte()?;
                    distance = distance
                        .checked_add(1)
                        .and_then(|n| n.checked_mul(128))
                        .and_then(|n| n.checked_add(u64::from(part & 127)))
                        .ok_or(Error::Corrupt)?;
                }
                let prior = offset
                    .checked_sub(distance)
                    .filter(|p| *p < offset)
                    .ok_or(Error::Corrupt)?;
                Some(self.packed_object(index, prior, active)?)
            }
            7 => {
                let id = cursor.take(20)?.try_into().map_err(|_| Error::Corrupt)?;
                Some(self.object(id, active)?)
            }
            _ => return Err(Error::Unsupported),
        };
        let body = self.inflate(cursor.0, Some(length))?;
        match base {
            Some(base) => Ok(Object {
                kind: base.kind,
                body: self.delta(&base.body, &body)?,
            }),
            None => Ok(Object {
                kind: match kind {
                    1 => Kind::Commit,
                    2 => Kind::Tree,
                    3 => Kind::Blob,
                    4 => Kind::Tag,
                    _ => return Err(Error::Corrupt),
                },
                body,
            }),
        }
    }

    fn delta(&mut self, base: &[u8], code: &[u8]) -> Result<Vec<u8>> {
        let mut operations = Cursor(code);
        let source_len = operations.number()?;
        let result_len = usize::try_from(operations.number()?).map_err(|_| Error::Limit)?;
        if source_len != base.len() as u64 || result_len > MAX_OBJECT {
            return Err(Error::Corrupt);
        }
        self.charge_decoded(result_len)?;
        let mut result = Vec::with_capacity(result_len);
        while !operations.0.is_empty() {
            self.tick()?;
            let op = operations.byte()?;
            let data = if op & 128 != 0 {
                let mut offset = 0usize;
                let mut size = 0usize;
                for i in 0..4 {
                    if op & (1 << i) != 0 {
                        offset |= usize::from(operations.byte()?) << (8 * i);
                    }
                }
                for i in 0..3 {
                    if op & (16 << i) != 0 {
                        size |= usize::from(operations.byte()?) << (8 * i);
                    }
                }
                let size = if size == 0 { 0x10000 } else { size };
                base.get(offset..offset.checked_add(size).ok_or(Error::Corrupt)?)
                    .ok_or(Error::Corrupt)?
            } else {
                if op == 0 {
                    return Err(Error::Corrupt);
                }
                operations.take(usize::from(op))?
            };
            if data.len() > result_len - result.len() {
                return Err(Error::Corrupt);
            }
            result.extend_from_slice(data);
        }
        if result.len() != result_len {
            return Err(Error::Corrupt);
        }
        Ok(result)
    }
}

struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let (front, rest) = self.0.split_at_checked(count).ok_or(Error::Corrupt)?;
        self.0 = rest;
        Ok(front)
    }

    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn varint(&mut self, mut byte: u8, mut value: u64, shift: &mut u32) -> Result<u64> {
        while byte & 128 != 0 {
            byte = self.byte()?;
            let part = u64::from(byte & 127);
            if *shift >= 64 || part > (u64::MAX >> *shift) {
                return Err(Error::Corrupt);
            }
            value |= part << *shift;
            *shift += 7;
        }
        Ok(value)
    }

    fn number(&mut self) -> Result<u64> {
        let first = self.byte()?;
        self.varint(first, u64::from(first & 127), &mut 7)
    }
}

fn be32(data: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_be_bytes(
        data.get(at..at + 4)
            .ok_or(Error::Corrupt)?
            .try_into()
            .map_err(|_| Error::Corrupt)?,
    ))
}

struct Pack {
    file: File,
    by_id: BTreeMap<Id, u64>,
    ends: BTreeMap<u64, u64>,
}

impl Pack {
    fn parse(
        file: File,
        end: u64,
        idx: &[u8],
        header: &[u8],
        trailer: &[u8],
        store: &Store<'_>,
    ) -> Result<Self> {
        const FANOUT_END: usize = 8 + 256 * 4;
        if idx.get(..8) != Some(b"\xfftOc\0\0\0\x02")
            || header.get(..4) != Some(b"PACK")
            || !matches!(be32(header, 4)?, 2 | 3)
            || idx.len() < FANOUT_END + 40
            || &idx[idx.len() - 40..idx.len() - 20] != trailer
        {
            return Err(Error::Corrupt);
        }
        let count = be32(idx, FANOUT_END - 4)? as usize;
        if count != be32(header, 8)? as usize || count > (idx.len() - FANOUT_END - 40) / 28 {
            return Err(Error::Corrupt);
        }
        let offsets = FANOUT_END + 24 * count;
        let large = offsets + 4 * count;
        let large_bytes = idx.len() - large - 40;
        if !large_bytes.is_multiple_of(8) {
            return Err(Error::Corrupt);
        }
        let mut by_id = BTreeMap::new();
        let mut seen_offsets = BTreeSet::new();
        let mut fanout = [0u32; 256];
        let mut previous = None;
        for i in 0..count {
            store.tick()?;
            let id: Id = idx[FANOUT_END + 20 * i..FANOUT_END + 20 * (i + 1)]
                .try_into()
                .map_err(|_| Error::Corrupt)?;
            if previous.is_some_and(|p| p >= id) {
                return Err(Error::Corrupt);
            }
            previous = Some(id);
            fanout[usize::from(id[0])] += 1;
            let raw = be32(idx, offsets + 4 * i)?;
            let offset = if raw & (1 << 31) != 0 {
                let n = (raw & !(1 << 31)) as usize;
                if n >= large_bytes / 8 {
                    return Err(Error::Corrupt);
                }
                u64::from_be_bytes(
                    idx[large + 8 * n..large + 8 * (n + 1)]
                        .try_into()
                        .map_err(|_| Error::Corrupt)?,
                )
            } else {
                u64::from(raw)
            };
            if !(12..end).contains(&offset) || !seen_offsets.insert(offset) {
                return Err(Error::Corrupt);
            }
            by_id.insert(id, offset);
        }
        let mut total = 0;
        for (i, count) in fanout.into_iter().enumerate() {
            total += count;
            if total != be32(idx, 8 + 4 * i)? {
                return Err(Error::Corrupt);
            }
        }
        let ends = seen_offsets
            .iter()
            .copied()
            .zip(seen_offsets.iter().copied().skip(1).chain([end]))
            .collect();
        Ok(Self { file, by_id, ends })
    }
}

fn pack_names(dir: &OpenedDirectory, store: &Store<'_>) -> Result<Vec<String>> {
    let names = directory_names(dir, ".git/objects/pack", store)?;
    let mut packs = Vec::new();
    for name in names {
        let Some(name) = name.to_str() else {
            return Err(Error::Unsupported);
        };
        if name.ends_with(".promisor") || name.starts_with("multi-pack-index") {
            return Err(Error::Unsupported);
        }
        if let Some(stem) = name.strip_suffix(".idx") {
            let hash = stem.strip_prefix("pack-").ok_or(Error::Unsupported)?;
            oid(hash)?;
            if packs.len() >= MAX_PACK_FILES {
                return Err(Error::Limit);
            }
            packs.push(stem.to_owned());
        }
    }
    packs.sort_unstable();
    Ok(packs)
}

#[cfg(windows)]
fn directory_names(
    _dir: &OpenedDirectory,
    relative: &str,
    store: &Store<'_>,
) -> Result<Vec<OsString>> {
    // Use the configured pathname only while every ancestor and the directory
    // are pinned without delete sharing. Files are opened through the directory owner.
    let path = store.root_path.join(relative);
    std::fs::read_dir(path)
        .map_err(|_| Error::IncompleteHistory)?
        .take(129)
        .map(|entry| {
            store.tick()?;
            entry
                .map(|entry| entry.file_name())
                .map_err(|_| Error::IncompleteHistory)
        })
        .collect::<Result<Vec<_>>>()
        .and_then(|names| {
            if names.len() <= 128 {
                Ok(names)
            } else {
                Err(Error::Limit)
            }
        })
}

#[cfg(unix)]
fn directory_names(
    dir: &OpenedDirectory,
    _relative: &str,
    store: &Store<'_>,
) -> Result<Vec<OsString>> {
    use std::{
        ffi::CStr,
        os::{fd::IntoRawFd, unix::ffi::OsStrExt},
    };
    struct Stream(*mut libc::DIR);
    impl Drop for Stream {
        fn drop(&mut self) {
            // SAFETY: this stream owns a successful fdopendir result.
            unsafe {
                libc::closedir(self.0);
            }
        }
    }
    let duplicate = dir
        .as_file()
        .try_clone()
        .map_err(|_| Error::IncompleteHistory)?
        .into_raw_fd();
    // SAFETY: duplicate is an owned directory fd. fdopendir takes ownership on success.
    let raw = unsafe { libc::fdopendir(duplicate) };
    if raw.is_null() {
        // SAFETY: fdopendir failed without taking ownership.
        unsafe {
            libc::close(duplicate);
        }
        return Err(Error::IncompleteHistory);
    }
    let stream = Stream(raw);
    let mut names = Vec::new();
    loop {
        store.tick()?;
        // SAFETY: errno belongs to this thread and the directory stream is live and exclusive.
        let entry = unsafe {
            #[cfg(target_os = "macos")]
            let errno = libc::__error();
            #[cfg(not(target_os = "macos"))]
            let errno = libc::__errno_location();
            *errno = 0;
            let entry = libc::readdir(stream.0);
            if entry.is_null() && *errno != 0 {
                return Err(Error::IncompleteHistory);
            }
            entry
        };
        if entry.is_null() {
            break;
        }
        // SAFETY: readdir provides a NUL-terminated name valid until the next iteration.
        let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) }.to_bytes();
        if name != b"." && name != b".." {
            if names.len() >= 128 {
                return Err(Error::Limit);
            }
            names.push(OsStr::from_bytes(name).to_owned());
        }
    }
    Ok(names)
}
