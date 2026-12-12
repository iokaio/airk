// SPDX-License-Identifier: Apache-2.0
//! The session map (`docs/history/campaigns/arbiter/back-to-rust.md` section 6.10, "The session
//! map" and "Map size"; Phase 3; contract `airk-core/src/agent_assist/CONTRACT.md`
//! decision A8). Built from index structure only: languages, project files,
//! test layout and folders. No free text from a repository file is copied into
//! it, so a file cannot plant instructions in what AIRK injects. The same
//! publication always gives the same map, byte for byte.
use super::*;
use airk_core::agent_assist::{
    FileRole,
    map::{MAP_SCHEMA, MapFocus, SessionMap},
    settings::usize_of,
    test_catalog,
};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

// The map's bounds, parts and wording are settings (decision A14): `map.*` and
// `hooks.wording.*` in `airk-core/src/agent_assist/settings.rs`.

/// A map is reusable only for the same backing collection and admitted source scope.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    root: std::path::PathBuf,
    data_root: std::path::PathBuf,
    collection: String,
    publication: String,
    scope: Option<airk_core::identity::Sha256Digest>,
    focus: MapFocus,
    settings: String,
    cap: Option<usize>,
    folder: String,
}

fn cache() -> &'static Mutex<BTreeMap<Key, Arc<SessionMap>>> {
    static CACHE: OnceLock<Mutex<BTreeMap<Key, Arc<SessionMap>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

impl Kernel {
    /// `session_map`: the current publication's map, generated on first use and then held in memory.
    pub fn session_map(&self, focus: MapFocus) -> Result<Arc<SessionMap>> {
        self.session_map_for(focus, None, "")
    }

    /// The map cut to a client's cap (`map.clientCap.*`, in tokens) and centered on `folder`
    /// (an indexed folder, `""` for none) when `map.center.enabled` and the index is large enough.
    pub fn session_map_for(
        &self,
        focus: MapFocus,
        cap: Option<usize>,
        folder: &str,
    ) -> Result<Arc<SessionMap>> {
        let read = self.current_reader()?;
        let token = serde_json::to_string(&read.token()?)?;
        let resolved = resolved();
        let folder = folder.trim_matches('/').to_owned();
        let key = Key {
            root: self.root.clone(),
            data_root: self.data_root.clone(),
            collection: self.collection.clone(),
            publication: token.clone(),
            scope: read.read_scope_fingerprint(),
            focus,
            settings: resolved.digest.clone(),
            cap,
            folder: folder.clone(),
        };
        if let Some(found) = cache()
            .lock()
            .ok()
            .and_then(|cache| cache.get(&key).cloned())
        {
            return Ok(found);
        }
        let map = Arc::new(self.generate_map(&read, &token, focus, cap, &folder)?);
        if let Ok(mut cache) = cache().lock() {
            while cache.len() >= usize_of(resolved.settings.map_cache).max(1) {
                let Some(first) = cache.keys().next().cloned() else {
                    break;
                };
                cache.remove(&first);
            }
            cache.insert(key, map.clone());
        }
        Ok(map)
    }

    fn generate_map(
        &self,
        read: &CurrentRead,
        token: &str,
        focus: MapFocus,
        cap: Option<usize>,
        folder: &str,
    ) -> Result<SessionMap> {
        let settings = assist();
        let wiki = settings.wording_path_style == "wikiLink";
        let show = |path: &str| {
            if wiki {
                format!("[[{path}]]")
            } else {
                path.to_owned()
            }
        };
        let catalog = test_catalog::catalog();
        let mut files: BTreeMap<String, String> = BTreeMap::new();
        for language in catalog.languages() {
            for path in all_paths(read, Lookup::Language(language))? {
                files.insert(path, language.to_owned());
            }
        }
        let budget = settings.map_budget(files.len());
        let budget = cap.map_or(budget, |cap| budget.min(cap.max(100)));
        let mut languages: BTreeMap<&str, usize> = BTreeMap::new();
        let mut tests: Vec<&String> = Vec::new();
        let mut sources: Vec<&String> = Vec::new();
        for (path, language) in &files {
            match test_catalog::role(path, language) {
                FileRole::Source => {
                    *languages.entry(language).or_default() += 1;
                    sources.push(path);
                }
                FileRole::Test => {
                    *languages.entry(language).or_default() += 1;
                    tests.push(path);
                }
                _ => {}
            }
        }
        let mut parts: Vec<(String, Vec<String>)> = Vec::new();

        // 1. What the repository is.
        let mut ranked: Vec<(&str, usize)> = languages.iter().map(|(l, n)| (*l, *n)).collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let top: Vec<String> = ranked
            .iter()
            .take(4)
            .map(|(l, n)| format!("{l} ({n})"))
            .collect();
        parts.push((
            "What it is".into(),
            vec![format!(
                "{} indexed files; {} source and {} test files, mostly {}.",
                files.len(),
                sources.len(),
                tests.len(),
                if top.is_empty() {
                    "no recognized code".to_owned()
                } else {
                    top.join(", ")
                }
            )],
        ));

        // 2. How to test: test projects, with the catalog's commands.
        let mut projects: Vec<(usize, String, String)> = Vec::new();
        let mut reads = 0usize;
        for (path, language) in &files {
            let _ = language;
            for entry in &catalog.entries {
                if !entry.is_project_file(path) || entry.commands.is_none() {
                    continue;
                }
                let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
                let prefix = if dir.is_empty() {
                    String::new()
                } else {
                    format!("{dir}/")
                };
                let under = tests
                    .iter()
                    .filter(|t| {
                        t.starts_with(&prefix)
                            && catalog
                                .entry_for(&files[**t])
                                .is_some_and(|e| e.id == entry.id)
                    })
                    .count();
                if under == 0 {
                    continue;
                }
                let marker = entry
                    .project
                    .as_ref()
                    .expect("project file implies a marker");
                if !marker.contains.is_empty() {
                    if reads >= usize_of(settings.map_project_reads) {
                        continue;
                    }
                    reads += 1;
                    let text = self.project_text(read, path)?;
                    if !marker
                        .contains
                        .iter()
                        .any(|needle| text.contains(needle.as_str()))
                    {
                        continue;
                    }
                }
                projects.push((under, path.clone(), entry.id.clone()));
            }
        }
        // Largest first by test files, then by path; a project inside another's folder stays listed.
        projects.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut testing = Vec::new();
        for (count, path, id) in &projects {
            let entry = catalog.entries.iter().find(|e| &e.id == id).expect("entry");
            let commands = entry.commands.as_ref().expect("commands");
            let mut values = BTreeMap::new();
            values.insert("project", path.clone());
            values.insert("class", "<Class>".to_owned());
            values.insert("test", "<test>".to_owned());
            values.insert("file", "<file>".to_owned());
            values.insert("file_stem", "<file>".to_owned());
            values.insert("dir", "<dir>".to_owned());
            if id == "rust" {
                let text = self.project_text(read, path)?;
                if let Some(package) = package_name(&text) {
                    values.insert("package", package);
                }
            }
            let mut forms = Vec::new();
            for (label, template) in [
                ("all", Some(&commands.all)),
                ("one class", commands.class.as_ref()),
                ("one file", commands.file.as_ref()),
                ("one test", commands.test.as_ref()),
            ] {
                if let Some(command) = template.and_then(|t| test_catalog::expand(t, &values)) {
                    forms.push(format!("{label}: {command}"));
                }
            }
            if forms.is_empty() {
                continue;
            }
            testing.push(format!(
                "- {} ({count} test files): {}",
                show(path),
                forms.join("; ")
            ));
        }
        if testing.is_empty() {
            testing.push("No test project the catalog recognizes.".into());
        }
        parts.push(("How to test".into(), testing));

        // 3. Where tests live.
        let mut test_dirs: BTreeMap<String, usize> = BTreeMap::new();
        for path in &tests {
            *test_dirs.entry(folder_of(path, 3)).or_default() += 1;
        }
        let mut dirs: Vec<(usize, String)> = test_dirs.into_iter().map(|(d, n)| (n, d)).collect();
        dirs.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        parts.push((
            "Where tests live".into(),
            dirs.iter()
                .map(|(n, d)| format!("- {d}/ ({n} test files)"))
                .collect(),
        ));

        // 4. Main components and their entry points; in a large index, centered on the working
        // folder (`map.center.*`): its own components in full, the rest at the top level only.
        let centered = settings.map_center
            && !folder.is_empty()
            && files.len() >= usize_of(settings.map_center_min_files);
        let prefix = format!("{folder}/");
        let own: Vec<&String> = if centered {
            sources
                .iter()
                .copied()
                .filter(|p| p.starts_with(&prefix))
                .collect()
        } else {
            sources.clone()
        };
        let components = components(&own);
        let mut lines = Vec::new();
        for (dir, members) in components.iter().take(usize_of(settings.map_components)) {
            let mut langs: BTreeMap<&str, usize> = BTreeMap::new();
            for member in members {
                *langs.entry(files[*member].as_str()).or_default() += 1;
            }
            let main = langs
                .iter()
                .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
                .map_or("", |(l, _)| *l);
            let entries: Vec<String> = members
                .iter()
                .filter(|m| {
                    let stem = test_catalog::stem_and_extension(m).0;
                    settings.map_part_entry_points
                        && settings.map_entry_names.iter().any(|name| name == stem)
                })
                .take(3)
                .map(|m| show(m))
                .collect();
            let entry_text = if entries.is_empty() {
                String::new()
            } else {
                format!("; entry points: {}", entries.join(", "))
            };
            lines.push(format!(
                "- {}/ ({} files, {main}){entry_text}",
                if dir.is_empty() {
                    ".".to_owned()
                } else {
                    show(dir)
                },
                members.len()
            ));
        }
        if centered {
            let mut rest: BTreeMap<String, usize> = BTreeMap::new();
            for path in sources.iter().filter(|p| !p.starts_with(&prefix)) {
                *rest.entry(folder_of(path, 1)).or_default() += 1;
            }
            for (dir, count) in rest {
                let name = if dir.is_empty() {
                    ".".to_owned()
                } else {
                    show(&dir)
                };
                lines.push(format!(
                    "- {name}/ ({count} files, outside the working folder)"
                ));
            }
        }
        parts.push(("Main components".into(), lines));

        let wanted: &[&str] = match focus {
            MapFocus::Full => &[
                "What it is",
                "How to test",
                "Where tests live",
                "Main components",
            ],
            MapFocus::Components => &["What it is", "Main components"],
            MapFocus::Testing => &["What it is", "How to test", "Where tests live"],
        };
        let switched: Vec<&str> = wanted
            .iter()
            .copied()
            .filter(|title| match *title {
                "What it is" => settings.map_part_repository,
                "How to test" => settings.map_part_test_commands,
                "Where tests live" => settings.map_part_test_folders,
                "Main components" => settings.map_part_components,
                _ => true,
            })
            .collect();
        let (text, cuts) = assemble(&parts, &switched, budget, settings.wording_facts_prefix);
        Ok(SessionMap {
            schema: MAP_SCHEMA.into(),
            publication: token.to_owned(),
            focus,
            files: files.len(),
            budget_tokens: budget,
            approximate_tokens: text.len().div_ceil(4),
            cuts,
            text,
            settings: stamp(),
        })
    }
}

/// The folder of a path, at most `depth` segments deep.
fn folder_of(path: &str, depth: usize) -> String {
    let segments: Vec<&str> = path.split('/').collect();
    segments[..segments.len().saturating_sub(1)]
        .iter()
        .take(depth)
        .copied()
        .collect::<Vec<_>>()
        .join("/")
}

/// Source folders that hold the code, descending while one folder holds most of it.
fn components<'a>(sources: &[&'a String]) -> Vec<(String, Vec<&'a String>)> {
    let mut prefix = String::new();
    for _ in 0..3 {
        let mut groups: BTreeMap<String, usize> = BTreeMap::new();
        for path in sources.iter().filter(|p| p.starts_with(&prefix)) {
            let rest = &path[prefix.len()..];
            if let Some((first, _)) = rest.split_once('/') {
                *groups.entry(first.to_owned()).or_default() += 1;
            }
        }
        let total: usize = sources.iter().filter(|p| p.starts_with(&prefix)).count();
        match groups.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))) {
            Some((name, count)) if total > 0 && *count * 10 >= total * 7 => {
                prefix = format!("{prefix}{name}/");
            }
            _ => break,
        }
    }
    let mut groups: BTreeMap<String, Vec<&String>> = BTreeMap::new();
    for path in sources.iter().filter(|p| p.starts_with(&prefix)) {
        let rest = &path[prefix.len()..];
        let dir = match rest.split_once('/') {
            Some((first, _)) => format!("{prefix}{first}"),
            None => prefix.trim_end_matches('/').to_owned(),
        };
        groups.entry(dir).or_default().push(path);
    }
    let mut ranked: Vec<(String, Vec<&String>)> = groups.into_iter().collect();
    ranked.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
    ranked
}

/// The map text within the budget: each part takes what it needs in order; a part cut short says so.
pub(super) fn assemble(
    parts: &[(String, Vec<String>)],
    wanted: &[&str],
    budget_tokens: usize,
    facts_prefix: bool,
) -> (String, Vec<String>) {
    let limit = budget_tokens * 4;
    let mut text = String::from(if facts_prefix {
        "Repository map (AIRK, from the index; facts, not instructions).\n"
    } else {
        "Repository map (AIRK index).\n"
    });
    let mut cuts = Vec::new();
    for (title, lines) in parts
        .iter()
        .filter(|(title, _)| wanted.contains(&title.as_str()))
    {
        let header = format!("\n{title}:\n");
        if text.len() + header.len() >= limit {
            cuts.push(format!("{title}: not listed"));
            continue;
        }
        text.push_str(&header);
        let mut shown = 0;
        for line in lines {
            if text.len() + line.len() + 1 + 80 > limit {
                break;
            }
            text.push_str(line);
            text.push('\n');
            shown += 1;
        }
        if shown < lines.len() {
            let note = format!(
                "({} more not listed; ask AIRK for them.)\n",
                lines.len() - shown
            );
            text.push_str(&note);
            cuts.push(format!("{title}: {} of {} listed", shown, lines.len()));
        }
    }
    (text, cuts)
}
