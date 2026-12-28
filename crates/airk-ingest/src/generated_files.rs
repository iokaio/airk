// SPDX-License-Identifier: Apache-2.0
//! Which files of a source folder a program wrote by itself, such as logs
//! (Decision 201). Only names, sizes and two marker files of Python
//! environments decide. The same files and settings always give the same
//! answer, whatever an earlier scan found.
//!
//! A generated file has a date and a time with seconds in its own name, and
//! also a fraction of a second or a full ID. Its folder is left out only if it
//! holds at least [`LEAST_FILES`] of them, if they are at least
//! [`LEAST_PERCENT`] of the files that take part there, and if their names
//! repeat. The highest such folder counts. Every other file stays.
mod name;

use crate::remembered_folders::RememberedFolders;
use airk_core::{
    generated_files::{
        FolderReason, GeneratedFilesDefault, GeneratedFilesSetting, JudgedFolder, KeptFolders,
    },
    source_policy::SourcePolicy,
};
use anyhow::{Context, Result};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
};

pub const LEAST_FILES: u64 = 50;
pub const LEAST_PERCENT: u64 = 95;
/// One form of name for so many files, at most.
const FILES_PER_FORM: u64 = 5;
/// So many folders of one name below one parent make a class.
const LEAST_CLASS: usize = 3;

/// What decides, beside the files themselves, which files of an index are read:
/// its source policy, and its default for generated files.
#[derive(Clone, Default)]
pub struct SourceRules<'a> {
    pub policy: Option<&'a SourcePolicy>,
    pub generated_files: Option<GeneratedFilesDefault>,
    /// The folders that its exclusions remember. Without exclusions there are none.
    pub remembered: RememberedFolders,
}

impl<'a> From<Option<&'a SourcePolicy>> for SourceRules<'a> {
    fn from(policy: Option<&'a SourcePolicy>) -> Self {
        Self {
            policy,
            generated_files: None,
            remembered: RememberedFolders::none(),
        }
    }
}

impl SourceRules<'_> {
    pub(crate) fn remembered(&self) -> RememberedFolders {
        self.remembered.clone()
    }
    pub fn setting(&self) -> GeneratedFilesSetting {
        let choices = self
            .policy
            .and_then(|policy| policy.generated_files.as_ref());
        GeneratedFilesSetting::of(self.generated_files, choices)
    }
}

type Folder = u32;
const SOURCE: Folder = 0;

#[derive(Clone, Copy, Default)]
struct Sum {
    files: u64,
    bytes: u64,
}

#[derive(Default)]
struct Node {
    parent: Folder,
    name: String,
    children: Vec<Folder>,
    /// The generated files directly in this folder, by the form of their names.
    generated: HashMap<String, Sum>,
    /// Of this folder and those below it, once the walk has ended.
    files: u64,
    generated_files: u64,
    bytes: u64,
    python_environment: bool,
}

/// Everything that one source folder holds, as the walk finds it.
pub struct SourceFiles {
    nodes: Vec<Node>,
    at: HashMap<(Folder, String), Folder>,
    kept: Vec<KeptFolders>,
}

/// How the files of a folder that is left out are recognized.
enum Members {
    /// Every file, whatever its name.
    All,
    /// Every generated file.
    Generated,
    /// The generated files whose form of name the class at this place has.
    Known(usize),
}

/// What a judgment leaves out of one source folder.
#[derive(Default)]
pub struct Judgment {
    folders: BTreeMap<String, Members>,
    classes: Vec<HashSet<String>>,
    kept: Vec<KeptFolders>,
    /// Ordered by path. They count only what indexing could have taken.
    left_out: Vec<JudgedFolder>,
}

/// Judge the files of one source folder, unless the user turned the rule off.
/// `prefix` is the length of what the index puts before their paths, and
/// `file_bytes` is the largest file that indexing reads.
pub(crate) fn judge<'a>(
    setting: &GeneratedFilesSetting,
    policy: Option<&SourcePolicy>,
    source: &Path,
    prefix: usize,
    file_bytes: u64,
    entries: impl Iterator<Item = &'a ignore::DirEntry>,
) -> Result<Judgment> {
    if setting.is_off() {
        return Ok(Judgment::default());
    }
    let mut files = SourceFiles::new(kept_in(setting, policy, source)?);
    for entry in entries.filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file())) {
        let path = entry.path().strip_prefix(source)?;
        // The scan itself reports a name that it cannot take, and a file that
        // is gone by now.
        let (Some(path), Ok(metadata)) = (path.to_str(), entry.metadata()) else {
            continue;
        };
        let path = path.replace('\\', "/");
        files.see(&path);
        if indexing_could_take(&path, prefix, metadata.len(), file_bytes) {
            files.add(&path, metadata.len());
        }
    }
    Ok(files.judge())
}

fn is_packages(folder: &str) -> bool {
    folder.eq_ignore_ascii_case("site-packages")
}

/// What the user keeps in the source folder with this canonical path.
pub(crate) fn kept_in(
    setting: &GeneratedFilesSetting,
    policy: Option<&SourcePolicy>,
    source: &Path,
) -> Result<Vec<KeptFolders>> {
    if setting.kept.is_empty() {
        return Ok(vec![]);
    }
    let source = source.to_str().context("non-UTF-8 source root")?;
    let roots = policy.into_iter().flat_map(|policy| &policy.roots);
    let id = roots
        .filter(|root| root.canonical_path == source)
        .map(|root| root.id)
        .next();
    let kept = setting.kept.iter().filter(|kept| Some(kept.root()) == id);
    Ok(kept.cloned().collect())
}

/// Whether the name and the size of a file leave open that indexing takes it.
/// `path` is relative to its source folder.
pub(crate) fn indexing_could_take(path: &str, prefix: usize, bytes: u64, file_bytes: u64) -> bool {
    use airk_core::omitted_files::{extension, is_known_binary_extension};
    path.len() + prefix <= 4096
        && !crate::documents::is_pdf_input(path)
        && bytes <= file_bytes
        && (crate::documents::is_office_input(path)
            || bytes <= crate::documents::MAX_EXTRACTED as u64
                && !is_known_binary_extension(&extension(path)))
}

impl SourceFiles {
    pub fn new(kept: Vec<KeptFolders>) -> Self {
        Self {
            nodes: vec![Node::default()],
            at: HashMap::new(),
            kept,
        }
    }

    fn folder(&mut self, path: &str) -> Folder {
        let mut folder = SOURCE;
        for name in path.split('/').filter(|name| !name.is_empty()) {
            let next = self.nodes.len() as Folder;
            let known = *self.at.entry((folder, name.to_owned())).or_insert(next);
            if known == next {
                self.nodes[folder as usize].children.push(next);
                self.nodes.push(Node {
                    parent: folder,
                    name: name.to_owned(),
                    ..Node::default()
                });
            }
            folder = known;
        }
        folder
    }

    /// A marker of a Python environment does not depend on whether its own file
    /// takes part. `path` is relative to the source folder and uses `/`.
    pub fn see(&mut self, path: &str) {
        let (above, name) = path.rsplit_once('/').unwrap_or(("", path));
        if name == "pyvenv.cfg" {
            let folder = self.folder(above);
            self.nodes[folder as usize].python_environment = true;
        } else if let Some(environment) = above
            .strip_suffix("conda-meta")
            .filter(|rest| rest.is_empty() || rest.ends_with('/'))
        {
            let folder = self.folder(environment);
            self.nodes[folder as usize].python_environment = true;
        }
    }

    /// Whether `path` lies in a folder with the name of the one that holds the
    /// installed packages of a Python environment. Only such a folder is left out
    /// as a whole, and only the end of the walk shows whether it is one.
    pub fn in_packages(&self, path: &str) -> bool {
        path.rsplit_once('/')
            .is_some_and(|(above, _)| above.split('/').any(is_packages))
            && !self.kept.iter().any(|kept| kept.covers(path))
    }

    /// Whether [`Judgment::leaves_out`] could hold for the file `path`, whatever
    /// else the walk finds.
    pub fn undecided(&self, path: &str) -> bool {
        self.in_packages(path)
            || path
                .rsplit_once('/')
                .is_some_and(|(_, name)| name::read(name).generated)
                && !self.kept.iter().any(|kept| kept.covers(path))
    }

    /// A file that indexing could take, by its name and size. One that the user
    /// keeps takes no part.
    pub fn add(&mut self, path: &str, bytes: u64) {
        if self.kept.iter().any(|kept| kept.covers(path)) {
            return;
        }
        let (above, name) = path.rsplit_once('/').unwrap_or(("", path));
        let name = name::read(name);
        if name.dated_document {
            return;
        }
        let folder = self.folder(above) as usize;
        let node = &mut self.nodes[folder];
        node.files += 1;
        node.bytes += bytes;
        if name.generated {
            node.generated_files += 1;
            let sum = node.generated.entry(name.form).or_default();
            sum.files += 1;
            sum.bytes += bytes;
        }
    }

    fn path(&self, mut folder: Folder) -> String {
        let mut names = Vec::new();
        while folder != SOURCE {
            let node = &self.nodes[folder as usize];
            names.push(node.name.as_str());
            folder = node.parent;
        }
        names.reverse();
        names.join("/")
    }

    /// Whether `folder` holds the packages that a tool installed into a Python
    /// environment: `Lib/site-packages` on Windows, and
    /// `lib/python3.12/site-packages` elsewhere.
    fn holds_packages(&self, folder: Folder) -> bool {
        let node = &self.nodes[folder as usize];
        if folder == SOURCE || !is_packages(&node.name) {
            return false;
        }
        let mut above = &self.nodes[node.parent as usize];
        if node.parent != SOURCE && above.name.to_ascii_lowercase().starts_with("python") {
            above = &self.nodes[above.parent as usize];
        }
        above.name.eq_ignore_ascii_case("lib")
            && self.nodes[above.parent as usize].python_environment
    }

    pub fn judge(mut self) -> Judgment {
        let count = self.nodes.len() as Folder;
        let mut settled = vec![false; count as usize];
        let mut result = Judgment {
            kept: std::mem::take(&mut self.kept),
            ..Judgment::default()
        };
        for folder in 1..count {
            settled[folder as usize] = settled[self.nodes[folder as usize].parent as usize];
            if !settled[folder as usize] && self.holds_packages(folder) {
                settled[folder as usize] = true;
                self.leave_out_packages(folder, &mut result);
            }
        }
        // A folder is made after the one above it, so its number is higher.
        for folder in (1..count as usize).rev() {
            let node = &self.nodes[folder];
            let (files, generated, bytes) = (node.files, node.generated_files, node.bytes);
            let above = node.parent as usize;
            let above = &mut self.nodes[above];
            above.files += files;
            above.generated_files += generated;
            above.bytes += bytes;
        }
        let mut classes: BTreeMap<(Folder, &str), Vec<HashSet<String>>> = BTreeMap::new();
        for folder in 1..count {
            let node = &self.nodes[folder as usize];
            settled[folder as usize] |= settled[node.parent as usize];
            if settled[folder as usize]
                || node.generated_files < LEAST_FILES
                || !self.mostly_generated(folder)
            {
                continue;
            }
            let Some(forms) = self.repeating_forms(folder) else {
                continue;
            };
            settled[folder as usize] = true;
            let (files, bytes) = self.generated_below(folder, None);
            result.add(self.path(folder), Members::Generated, files, bytes);
            if node.parent != SOURCE {
                let above = self.nodes[node.parent as usize].parent;
                classes
                    .entry((above, node.name.as_str()))
                    .or_default()
                    .push(forms);
            }
        }
        for ((above, name), members) in classes {
            if members.len() < LEAST_CLASS {
                continue;
            }
            let known: HashSet<String> = members.into_iter().flatten().collect();
            let class = result.classes.len();
            for middle in &self.nodes[above as usize].children {
                let Some(&folder) = self.at.get(&(*middle, name.to_owned())) else {
                    continue;
                };
                // A folder of one class can lie in a folder of another.
                if self.any_above(folder, &settled)
                    || !self.mostly_generated(folder)
                    || self.any_below(folder, &settled)
                {
                    continue;
                }
                let (files, bytes) = self.generated_below(folder, Some(&known));
                if files > 0 {
                    settled[folder as usize] = true;
                    result.add(self.path(folder), Members::Known(class), files, bytes);
                }
            }
            result.classes.push(known);
        }
        result
            .left_out
            .sort_by(|left, right| left.path.cmp(&right.path));
        result
    }

    /// Take the packages out of the judgment of every other folder.
    fn leave_out_packages(&mut self, folder: Folder, result: &mut Judgment) {
        let (mut files, mut bytes) = (0, 0);
        let mut left = vec![folder];
        while let Some(folder) = left.pop() {
            let node = &mut self.nodes[folder as usize];
            files += std::mem::take(&mut node.files);
            bytes += std::mem::take(&mut node.bytes);
            node.generated_files = 0;
            node.generated.clear();
            left.extend(&node.children);
        }
        if files > 0 {
            result.add(self.path(folder), Members::All, files, bytes);
        }
    }

    fn mostly_generated(&self, folder: Folder) -> bool {
        let node = &self.nodes[folder as usize];
        node.generated_files > 0
            && node.generated_files.saturating_mul(100) >= node.files.saturating_mul(LEAST_PERCENT)
    }

    /// Whether `folder` or one above it is settled.
    fn any_above(&self, mut folder: Folder, settled: &[bool]) -> bool {
        while !settled[folder as usize] && folder != SOURCE {
            folder = self.nodes[folder as usize].parent;
        }
        settled[folder as usize]
    }

    fn any_below(&self, folder: Folder, settled: &[bool]) -> bool {
        let mut left = self.nodes[folder as usize].children.clone();
        while let Some(folder) = left.pop() {
            if settled[folder as usize] {
                return true;
            }
            left.extend(&self.nodes[folder as usize].children);
        }
        false
    }

    /// Call `visit` with the form of the generated files below `folder`, seen
    /// from there, and their sum, until it returns false. A form can come more
    /// than once.
    fn each_form(&self, folder: Folder, visit: &mut dyn FnMut(String, Sum) -> bool) {
        let mut left = vec![(folder, String::new())];
        while let Some((folder, prefix)) = left.pop() {
            let node = &self.nodes[folder as usize];
            for (form, sum) in &node.generated {
                if !visit(format!("{prefix}{form}"), *sum) {
                    return;
                }
            }
            for child in &node.children {
                let form = name::folder_form(&self.nodes[*child as usize].name);
                left.push((*child, format!("{prefix}{form}/")));
            }
        }
    }

    /// The forms of the names below `folder`, if there are few enough.
    fn repeating_forms(&self, folder: Folder) -> Option<HashSet<String>> {
        let most = self.nodes[folder as usize].generated_files / FILES_PER_FORM;
        let mut forms = HashSet::new();
        self.each_form(folder, &mut |form, _| {
            forms.insert(form);
            forms.len() as u64 <= most
        });
        (forms.len() as u64 <= most).then_some(forms)
    }

    fn generated_below(&self, folder: Folder, known: Option<&HashSet<String>>) -> (u64, u64) {
        let (mut files, mut bytes) = (0, 0);
        self.each_form(folder, &mut |form, sum| {
            if known.is_none_or(|known| known.contains(&form)) {
                files += sum.files;
                bytes += sum.bytes;
            }
            true
        });
        (files, bytes)
    }
}

impl Judgment {
    fn add(&mut self, path: String, members: Members, files: u64, source_bytes: u64) {
        self.left_out.push(JudgedFolder {
            path: path.clone(),
            reason: match members {
                Members::All => FolderReason::PythonPackages,
                Members::Generated | Members::Known(_) => FolderReason::GeneratedFiles,
            },
            files,
            source_bytes,
        });
        self.folders.insert(path, members);
    }

    pub fn into_folders(self) -> Vec<JudgedFolder> {
        self.left_out
    }

    fn keeps(&self, path: &str) -> bool {
        self.kept.iter().any(|kept| kept.covers(path))
    }

    /// Whether the file `path` is one of those that are left out.
    pub fn leaves_out(&self, path: &str) -> bool {
        if self.folders.is_empty() || self.keeps(path) {
            return false;
        }
        let Some((above, name)) = path.rsplit_once('/') else {
            return false;
        };
        let Some((folder, members)) = std::iter::successors(Some(above), |folder| {
            folder.rsplit_once('/').map(|(above, _)| above)
        })
        .find_map(|folder| Some((folder, self.folders.get(folder)?))) else {
            return false;
        };
        let known = match members {
            Members::All => return true,
            Members::Generated => return name::read(name).generated,
            Members::Known(class) => &self.classes[*class],
        };
        let name = name::read(name);
        let between = above[folder.len()..].split('/').skip(1);
        let mut form = String::new();
        for part in between {
            form.push_str(&name::folder_form(part));
            form.push('/');
        }
        form.push_str(&name.form);
        name.generated && known.contains(&form)
    }

    /// Whether everything in the folder that holds `path` is left out.
    pub fn leaves_out_all_beside(&self, path: &str) -> bool {
        !self.keeps(path)
            && path.rsplit_once('/').is_some_and(|(above, _)| {
                std::iter::successors(Some(above), |folder| {
                    folder.rsplit_once('/').map(|(above, _)| above)
                })
                .any(|folder| matches!(self.folders.get(folder), Some(Members::All)))
            })
    }
}

#[cfg(test)]
mod tests;
