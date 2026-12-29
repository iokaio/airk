// SPDX-License-Identifier: Apache-2.0
//! What indexing would count against its size limits, per folder.
//!
//! The walk is the scan's own, so it applies the same ignore rules, exclusions
//! and permanent limits. Names and sizes give an upper bound. Only if that
//! bound is over a limit are files opened, to leave out those that are not
//! text. A file is judged by its start, so the result can be too high, for
//! example for a file that stops being text later. It is never too low for the
//! files that the walk saw.
use crate::{
    generated_files::{self, SourceFiles, SourceRules},
    repository_discovery as discovery, source_read,
};
use airk_core::{
    generated_files::{GeneratedFilesSetting, JudgedFiles},
    size_exclusions::{AllowedSize, FileKind, FolderCount, FolderTree, IndexedSize},
};
use anyhow::{Context, Result, ensure};
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{RecvTimeoutError, sync_channel},
    },
    time::{Duration, Instant},
};

/// How much of a file decides whether it is text.
const START_BYTES: usize = 64 * 1024;
/// Opening files waits for the disk and for virus scanners, not for the CPU.
const READERS: usize = 8;
/// How long the measurement can miss that nobody waits for it.
const NOTICE: Duration = Duration::from_millis(50);

/// One source folder under its canonical path.
#[derive(Clone, Debug)]
pub struct SizeRoot {
    pub path: PathBuf,
    /// The alias of an additional source folder.
    pub alias: Option<String>,
}

pub struct SizeRequest<'a> {
    pub roots: &'a [SizeRoot],
    pub data_dir: &'a Path,
    pub source_rules: SourceRules<'a>,
    /// The largest file that indexing reads.
    pub file_bytes: u64,
    pub allowed: AllowedSize,
    /// Directory entries of all source folders together.
    pub entries: usize,
    pub deadline: Instant,
}

/// How far a measurement came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measured {
    /// Not every name was seen. The sizes are only what was seen.
    SomeNames,
    /// Every name was seen, but not every file that had to be opened was. The
    /// sizes are upper bounds.
    UpperBounds,
    /// The sizes decide whether the folder is within its limits. A size within
    /// them can still be an upper bound.
    Decided,
}

pub struct FolderSizes {
    pub measured: Measured,
    /// Without the generated files that the index leaves out.
    pub folders: FolderTree,
    /// The generated files of each source folder, left out or only suggested, in
    /// the order of the request. Empty unless every name was seen.
    pub generated_files: Vec<Option<JudgedFiles>>,
}

struct Candidate {
    root: usize,
    path: PathBuf,
    folder: Option<u32>,
    bytes: u64,
    kind: FileKind,
}

impl Candidate {
    fn size(&self) -> IndexedSize {
        IndexedSize {
            source_bytes: self.bytes,
            files: 1,
            extracted_bytes: None,
        }
    }
}

/// Measure all source folders together. `checkpoint` ends the measurement with
/// its error. It runs on the calling thread, and it gets the number of entries
/// and files that were looked at so far. The number stands still while the
/// measurement waits for a file.
pub fn measure(
    request: &SizeRequest<'_>,
    checkpoint: &dyn Fn(u64) -> Result<()>,
) -> Result<FolderSizes> {
    let remembered = request.source_rules.remembered();
    measure_with(request, checkpoint, &|root, path| {
        source_read::starts_as_text(root, path, START_BYTES, &remembered)
    })
}

type StartsAsText<'a> = dyn Fn(&Path, &Path) -> Result<bool> + Sync + 'a;

fn measure_with(
    request: &SizeRequest<'_>,
    checkpoint: &dyn Fn(u64) -> Result<()>,
    starts_as_text: &StartsAsText<'_>,
) -> Result<FolderSizes> {
    checkpoint(0)?;
    if let Some(policy) = request.source_rules.policy {
        policy.validate()?;
    }
    let setting = request.source_rules.setting();
    let sources = request.roots.iter().map(|root| {
        let path = root.path.to_str().context("non-UTF-8 source root")?;
        Ok(path.to_owned())
    });
    let mut tally = FolderCount::new(sources.collect::<Result<_>>()?, false);
    let mut doubtful = Vec::new();
    let mut entries = 0;
    let mut generated_files = Vec::new();
    let mut complete = true;
    let mut held = Vec::new();
    for (index, root) in request.roots.iter().enumerate() {
        let before = discovery::identity(&root.path, &root.path)?;
        if complete {
            let found = names(request, &setting, index, &mut entries, checkpoint)?;
            complete = found.complete;
            let judged = if complete && !setting.is_off() {
                found.files.judge()
            } else {
                Default::default()
            };
            for file in found.candidates {
                let path = file.path.to_str().unwrap_or_default();
                if setting.is_on() && judged.leaves_out(&path.replace('\\', "/")) {
                    continue;
                }
                let above = file.path.parent().into_iter().flat_map(Path::components);
                let folder =
                    tally.folder(index, above.filter_map(|part| part.as_os_str().to_str()));
                tally.add(folder, file.size(), file.kind);
                if !crate::documents::is_office_input(path) && file.bytes > 0 {
                    doubtful.push(Candidate { folder, ..file });
                }
            }
            generated_files.push(JudgedFiles::of(setting.digest()?, judged.into_folders()));
        }
        held.push((root, before));
    }
    let measured = if !complete {
        Measured::SomeNames
    } else if request.allowed.exceeded(&tally.total()).is_empty() {
        Measured::Decided
    } else {
        let walked = entries as u64;
        let checkpoint = |read| checkpoint(walked + read);
        contents(request, doubtful, &checkpoint, starts_as_text, &mut tally)?
    };
    for (root, before) in held {
        ensure!(
            before.same(&discovery::identity(&root.path, &root.path)?),
            "source root changed while it was measured"
        );
    }
    if !complete {
        generated_files.clear();
    }
    Ok(FolderSizes {
        measured,
        folders: finish(tally, &request.source_rules),
        generated_files,
    })
}

/// The counted folders. A choice by size may not name one that the user keeps,
/// one inside it or one above it.
pub fn finish(count: FolderCount, rules: &SourceRules<'_>) -> FolderTree {
    let mut folders = count.finish();
    for kept in rules.setting().kept {
        let mut roots = rules.policy.into_iter().flat_map(|policy| &policy.roots);
        if let Some(root) = roots.find(|root| root.id == kept.root()) {
            folders.keep(&root.canonical_path, kept);
        }
    }
    folders
}

/// What the names and sizes of one source folder say.
struct Found {
    /// False if a limit ended the walk or a part of it could not be read.
    complete: bool,
    /// Every file that its name and size do not rule out.
    candidates: Vec<Candidate>,
    files: SourceFiles,
}

fn names(
    request: &SizeRequest<'_>,
    setting: &GeneratedFilesSetting,
    index: usize,
    entries: &mut usize,
    checkpoint: &dyn Fn(u64) -> Result<()>,
) -> Result<Found> {
    let root = &request.roots[index];
    crate::source_scope::require_source_root(&root.path)?;
    ensure!(root.path.is_dir(), "source root is not a directory");
    // Before the folder is approved, its index directory need not exist yet.
    let data_dir = match request.data_dir.canonicalize() {
        Err(error) if error.kind() == ErrorKind::NotFound => request.data_dir.to_path_buf(),
        resolved => resolved.context("resolve index directory")?,
    };
    let prefix = root.alias.as_ref().map_or(0, |alias| alias.len() + 2);
    let kept = generated_files::kept_in(setting, request.source_rules.policy, &root.path)?;
    let mut found = Found {
        complete: true,
        candidates: Vec::new(),
        files: SourceFiles::new(kept),
    };
    for entry in crate::discovery_selected_with_controls(
        &root.path,
        &data_dir,
        None,
        request.source_rules.policy.cloned(),
        &request.source_rules.remembered(),
        None,
        Some(discovery::Examiner::branches(&root.path)),
    ) {
        checkpoint(*entries as u64)?;
        if *entries >= request.entries || Instant::now() >= request.deadline {
            found.complete = false;
            return Ok(found);
        }
        *entries += 1;
        let entry = match entry {
            Ok(entry) => entry,
            Err(error)
                if error.is::<crate::native_name_boundary::NativeNameBoundaryUnavailable>() =>
            {
                return Err(error);
            }
            Err(_) => {
                found.complete = false;
                continue;
            }
        };
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let path = entry.path().strip_prefix(&root.path)?;
        let (Some(name), Ok(metadata)) = (path.to_str(), entry.metadata()) else {
            found.complete = false;
            continue;
        };
        let bytes = metadata.len();
        let office = crate::documents::is_office_input(name);
        let ruled_out = name.len() + prefix > 4096
            || crate::documents::is_pdf_input(name)
            || bytes > request.file_bytes
            || !office && bytes > crate::documents::MAX_EXTRACTED as u64;
        let spelled = name.replace('\\', "/");
        found.files.see(&spelled);
        if generated_files::indexing_could_take(&spelled, prefix, bytes, request.file_bytes) {
            found.files.add(&spelled, bytes);
        }
        if ruled_out {
            continue;
        }
        found.candidates.push(Candidate {
            root: index,
            path: path.to_path_buf(),
            folder: None,
            bytes,
            kind: crate::file_kind::of(name),
        });
    }
    Ok(found)
}

fn never_text(path: &Path) -> bool {
    use airk_core::omitted_files::{extension, is_known_binary_extension};
    path.to_str()
        .is_some_and(|path| is_known_binary_extension(&extension(path)))
}

/// Take out the files that do not start as text, the largest first. It ends as
/// soon as the rest is within the limits.
fn contents(
    request: &SizeRequest<'_>,
    mut files: Vec<Candidate>,
    checkpoint: &dyn Fn(u64) -> Result<()>,
    starts_as_text: &StartsAsText<'_>,
    tally: &mut FolderCount,
) -> Result<Measured> {
    files.sort_by_key(|file| std::cmp::Reverse(file.bytes));
    let files = &files;
    let next = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let (send, receive) = sync_channel(1024);
    std::thread::scope(|scope| {
        for _ in 0..READERS.min(files.len()) {
            let send = send.clone();
            let (next, stop) = (&next, &stop);
            scope.spawn(move || {
                while !stop.load(Ordering::Acquire) {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(file) = files.get(index) else { break };
                    let root = &request.roots[file.root].path;
                    // A file that cannot be read keeps its place in the bound,
                    // unless its name says that it is never text. A database in
                    // use is one.
                    let text = starts_as_text(root, &root.join(&file.path))
                        .unwrap_or_else(|_| !never_text(&file.path));
                    if send.send((index, text)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(send);
        // Leaving this closure drops the receiver only after the readers are
        // told to stop, so that none of them waits for a full channel.
        let receive = receive;
        let mut seen = 0;
        let outcome = loop {
            if let Err(error) = checkpoint(seen as u64) {
                break Err(error);
            }
            if seen == files.len() {
                break Ok(Measured::Decided);
            }
            if Instant::now() >= request.deadline {
                break Ok(Measured::UpperBounds);
            }
            match receive.recv_timeout(NOTICE) {
                Ok((index, text)) => {
                    seen += 1;
                    if !text {
                        let file = &files[index];
                        tally.remove(file.folder, file.size(), file.kind);
                        if request.allowed.exceeded(&tally.total()).is_empty() {
                            break Ok(Measured::Decided);
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    break Err(anyhow::anyhow!("a reader of the measurement stopped"));
                }
            }
        };
        stop.store(true, Ordering::Release);
        drop(receive);
        outcome
    })
}

#[cfg(test)]
mod tests;
