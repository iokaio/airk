// SPDX-License-Identifier: Apache-2.0
//! The folders of an index at every level, with what each adds to it.
use super::{FolderSize, IndexedSize};
use crate::{generated_files::KeptFolders, index_catalog::relative_path};
use std::collections::HashMap;

pub(super) struct Node {
    pub(super) source: u32,
    pub(super) parent: Option<u32>,
    pub(super) depth: u32,
    pub(super) name: Box<str>,
    pub(super) size: IndexedSize,
    /// How many of its files are source code.
    pub(super) code: u64,
    /// How many are source code or documents.
    pub(super) worth: u64,
}

/// What a file is, as far as its name says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    SourceCode,
    /// An office document or a mail, which a person wrote.
    Document,
    Other,
}

/// What files add to each folder while they are counted. A folder is known only
/// if a file was counted in it.
pub struct FolderCount {
    sources: Vec<String>,
    total: IndexedSize,
    code: u64,
    nodes: Vec<Node>,
    index: HashMap<(u32, Option<u32>, Box<str>), u32>,
}

impl FolderCount {
    /// `extracted` says whether the text of each file is measured too.
    pub fn new(sources: Vec<String>, extracted: bool) -> Self {
        Self {
            sources,
            total: IndexedSize {
                extracted_bytes: extracted.then_some(0),
                ..IndexedSize::default()
            },
            code: 0,
            nodes: vec![],
            index: HashMap::new(),
        }
    }

    pub fn total(&self) -> IndexedSize {
        self.total
    }

    /// The folder of a file, or `None` for a source folder itself.
    pub fn folder<'a>(
        &mut self,
        source: usize,
        parts: impl Iterator<Item = &'a str>,
    ) -> Option<u32> {
        let source = u32::try_from(source).unwrap_or(u32::MAX);
        let mut parent = None;
        for (depth, name) in (1..).zip(parts) {
            let key = (source, parent, Box::<str>::from(name));
            parent = Some(match self.index.get(&key) {
                Some(known) => *known,
                None => {
                    let next = u32::try_from(self.nodes.len()).unwrap_or(u32::MAX);
                    self.nodes.push(Node {
                        source,
                        parent,
                        depth,
                        name: name.into(),
                        size: IndexedSize {
                            extracted_bytes: self.total.extracted_bytes.map(|_| 0),
                            ..IndexedSize::default()
                        },
                        code: 0,
                        worth: 0,
                    });
                    self.index.insert(key, next);
                    next
                }
            });
        }
        parent
    }

    pub fn add(&mut self, folder: Option<u32>, size: IndexedSize, kind: FileKind) {
        self.total = self.total.plus(size);
        let (code, worth) = counts(kind);
        self.code += code;
        if let Some(node) = folder.and_then(|folder| self.nodes.get_mut(folder as usize)) {
            node.size = node.size.plus(size);
            node.code += code;
            node.worth += worth;
        }
    }

    /// Take back a file that [`add`](Self::add) counted.
    pub fn remove(&mut self, folder: Option<u32>, size: IndexedSize, kind: FileKind) {
        self.total = self.total.minus(size);
        let (code, worth) = counts(kind);
        self.code = self.code.saturating_sub(code);
        if let Some(node) = folder.and_then(|folder| self.nodes.get_mut(folder as usize)) {
            node.size = node.size.minus(size);
            node.code = node.code.saturating_sub(code);
            node.worth = node.worth.saturating_sub(worth);
        }
    }

    /// Give every folder what lies below it.
    pub fn finish(mut self) -> FolderTree {
        // A folder always stands behind the one that holds it.
        for at in (0..self.nodes.len()).rev() {
            let Node {
                size, code, worth, ..
            } = self.nodes[at];
            if let Some(parent) = self.nodes[at].parent {
                let parent = &mut self.nodes[parent as usize];
                parent.size = parent.size.plus(size);
                parent.code += code;
                parent.worth += worth;
            }
        }
        FolderTree {
            sources: self.sources,
            total: self.total,
            code: self.code,
            nodes: self.nodes,
            kept: vec![],
        }
    }
}

fn counts(kind: FileKind) -> (u64, u64) {
    match kind {
        FileKind::SourceCode => (1, 1),
        FileKind::Document => (0, 1),
        FileKind::Other => (0, 0),
    }
}

/// The measured size of an index and of every folder in it.
pub struct FolderTree {
    sources: Vec<String>,
    pub(super) total: IndexedSize,
    pub(super) code: u64,
    pub(super) nodes: Vec<Node>,
    kept: Vec<(String, KeptFolders)>,
}

impl FolderTree {
    /// Never leave out these folders, a folder in them or a folder that holds
    /// one of them, below the source folder with this canonical path.
    pub fn keep(&mut self, source: &str, kept: KeptFolders) {
        self.kept.push((source.into(), kept));
    }

    pub fn total(&self) -> IndexedSize {
        self.total
    }

    /// The path of a folder below its source folder.
    fn path(&self, folder: u32) -> String {
        let mut parts = vec![];
        let mut next = Some(folder);
        while let Some(at) = next {
            let node = &self.nodes[at as usize];
            parts.push(&*node.name);
            next = node.parent;
        }
        parts.reverse();
        parts.join("/")
    }

    /// The position of each folder by source folder and path, which settles
    /// equal choices. It does not depend on the order of the count.
    pub(super) fn order(&self) -> Vec<u32> {
        let mut below = vec![Vec::new(); self.nodes.len()];
        let mut waiting = Vec::new();
        for (at, node) in (0..).zip(&self.nodes) {
            match node.parent {
                Some(parent) => below[parent as usize].push(at),
                None => waiting.push(at),
            }
        }
        let name = |at: &u32| &*self.nodes[*at as usize].name;
        let source = |at: &u32| &*self.sources[self.nodes[*at as usize].source as usize];
        // The last one is taken first.
        waiting.sort_by(|a, b| (source(b), name(b)).cmp(&(source(a), name(a))));
        let mut order = vec![0; self.nodes.len()];
        for position in 0.. {
            let Some(at) = waiting.pop() else { break };
            order[at as usize] = position;
            let mut below = std::mem::take(&mut below[at as usize]);
            below.sort_by(|a, b| name(b).cmp(name(a)));
            waiting.extend(below);
        }
        order
    }

    pub(super) fn named(&self, folder: u32) -> FolderSize {
        let node = &self.nodes[folder as usize];
        FolderSize {
            source: self.sources[node.source as usize].clone(),
            path: self.path(folder),
            size: node.size,
        }
    }

    /// Whether an exclusion can name each folder.
    pub(super) fn nameable(&self) -> Vec<bool> {
        let mut nameable = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            let above = node.parent.is_none_or(|parent| nameable[parent as usize]);
            nameable.push(above && node.size.files > 0 && relative_path(&node.name, false).is_ok());
        }
        nameable
    }

    /// Whether each folder may be left out: an exclusion can name it, and it has
    /// nothing in common with a kept folder.
    pub(super) fn open(&self) -> Vec<bool> {
        let mut open = self.nameable();
        if self.kept.is_empty() {
            return open;
        }
        for (at, node) in (0..).zip(&self.nodes) {
            let source = &self.sources[node.source as usize];
            let path = self.path(at);
            open[at as usize] &= !self
                .kept
                .iter()
                .any(|(root, kept)| root == source && kept.meets(&path));
        }
        open
    }

    /// The first-level folders that hold something to index and that an
    /// exclusion can name, by source folder and path.
    pub fn first_level(&self) -> Vec<FolderSize> {
        let nameable = self.nameable();
        let mut folders = (0..)
            .zip(&self.nodes)
            .filter(|(at, node)| node.parent.is_none() && nameable[*at as usize])
            .map(|(at, _)| self.named(at))
            .collect::<Vec<_>>();
        folders.sort_by(|a, b| (&a.source, &a.path).cmp(&(&b.source, &b.path)));
        folders
    }
}
