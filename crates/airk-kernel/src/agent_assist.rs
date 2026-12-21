// SPDX-License-Identifier: Apache-2.0
//! Which tests cover a piece of code, and how to run only those
//! (`docs/history/campaigns/arbiter/back-to-rust.md` section 10.4, Phase 1; reply contract
//! `airk-core/src/agent_assist/CONTRACT.md`).
//!
//! A view derived from the current publication when asked; nothing is stored
//! and no index format changes (question 24). Tests are recognized by the
//! compiled catalog's conventions over what is already indexed. A link names
//! its evidence: a test definition that uses a name the target defines
//! (reference), a test file that names it elsewhere (mention), or a test file
//! whose name pairs with the target's by the language's convention (naming).
//! Static reading cannot see a test that reaches code through HTTP,
//! reflection or a generated client; then the reply says there is no link.
//! Nothing here runs a test.
use super::*;
use airk_core::agent_assist::{
    CommandTrust, Confidence, CoveringTests, FileRole, LinkEvidence, MAX_LINKS, TESTS_SCHEMA,
    TestCommand, TestLink, TestWitness, TestsTarget, settings,
    test_catalog::{self, CatalogEntry},
};
use airk_store::current::{CurrentRead, postings::Lookup};
use std::collections::{BTreeMap, BTreeSet};

// The two agent tools (Phase 4, decisions A9 to A12).
mod combined;
mod document;
mod evidence;
mod find;
mod live;
mod map;
mod python;
mod related;

#[cfg(all(debug_assertions, feature = "test-support"))]
pub mod fixture_clock {
    use std::{sync::OnceLock, time::Instant};

    pub const ENV: &str = "AIRK_TEST_FROZEN_AGENT_CODE_CLOCK";

    static FROZEN: OnceLock<Instant> = OnceLock::new();

    /// Called only by the foreground service after full I4 fixture admission.
    #[cfg(windows)]
    pub fn enable_for_admitted_i4() {
        if std::env::var_os(ENV).as_deref() == Some(std::ffi::OsStr::new("1")) {
            FROZEN.get_or_init(Instant::now);
        }
    }

    /// The admitted service and its in-process workers share this time origin.
    pub fn frozen_now() -> Option<Instant> {
        FROZEN.get().copied()
    }
}

#[derive(Clone, Copy)]
struct CodeDeadline {
    wall: std::time::Instant,
    #[cfg(all(debug_assertions, feature = "test-support"))]
    fixture: Option<(std::time::Instant, std::time::Instant)>,
}

impl CodeDeadline {
    fn real(wall: std::time::Instant) -> Self {
        Self {
            wall,
            #[cfg(all(debug_assertions, feature = "test-support"))]
            fixture: None,
        }
    }

    fn member(wall: std::time::Instant, allocation_ms: u64) -> Self {
        #[cfg(all(debug_assertions, feature = "test-support"))]
        if let Some(now) = fixture_clock::frozen_now() {
            // On the fixture path the member request carries the narrowed
            // logical allowance and the ordinary read context carries its watchdog.
            return Self {
                wall,
                fixture: Some((now, now + std::time::Duration::from_millis(allocation_ms))),
            };
        }
        Self::member_at(std::time::Instant::now(), wall, allocation_ms)
    }

    fn member_at(
        ready: std::time::Instant,
        parent: std::time::Instant,
        allocation_ms: u64,
    ) -> Self {
        let cap = std::time::Duration::from_millis(allocation_ms);
        Self::real(
            ready
                .checked_add(cap)
                .map_or(parent, |deadline| parent.min(deadline)),
        )
    }

    fn narrow(self, allowance: std::time::Duration) -> Self {
        #[cfg(all(debug_assertions, feature = "test-support"))]
        if let Some((now, until)) = self.fixture {
            return Self {
                fixture: Some((now, until.min(now + allowance))),
                ..self
            };
        }
        Self::real(self.wall.min(std::time::Instant::now() + allowance))
    }

    fn expired(self) -> bool {
        std::time::Instant::now() >= self.wall || self.fixture_expired()
    }

    fn fixture_expired(self) -> bool {
        #[cfg(all(debug_assertions, feature = "test-support"))]
        if let Some((now, until)) = self.fixture {
            return now >= until;
        }
        false
    }
}

/// Bytes of one test file's extracted text that are scanned.
const MAX_TEST_BYTES: usize = 512 * 1024;

// The bounds below are settings (`airk-core/src/agent_assist/settings.rs`, decision A14).
thread_local! {
    static ASSIST: std::cell::RefCell<Option<(settings::Resolved, Caller)>> = const { std::cell::RefCell::new(None) };
}

/// Who asked: a tool call through MCP or the CLI, or a hook requesting source witnesses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caller {
    Tool,
    Hook,
}

/// Run `work` with `resolved` as the settings of every agent evidence read it makes.
pub fn with_assist<T>(resolved: settings::Resolved, caller: Caller, work: impl FnOnce() -> T) -> T {
    struct Restore(Option<(settings::Resolved, Caller)>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = self.0.take();
            ASSIST.with(|cell| *cell.borrow_mut() = previous);
        }
    }
    let previous = ASSIST.with(|cell| cell.borrow_mut().replace((resolved, caller)));
    let _restore = Restore(previous);
    work()
}

/// The settings in force for this read: those given to [`with_assist`], else the global ones.
pub(crate) fn resolved() -> settings::Resolved {
    ASSIST
        .with(|cell| cell.borrow().as_ref().map(|(resolved, _)| resolved.clone()))
        .unwrap_or_else(|| settings::resolve(None, None))
}

pub(crate) fn assist() -> std::sync::Arc<settings::AssistSettings> {
    resolved().settings
}

pub(crate) fn caller() -> Caller {
    ASSIST.with(|cell| {
        cell.borrow()
            .as_ref()
            .map_or(Caller::Tool, |(_, caller)| *caller)
    })
}

pub(crate) fn stamp() -> Option<airk_core::agent_assist::hook::SettingsStamp> {
    Some(airk_core::agent_assist::hook::SettingsStamp::of(&resolved()))
}

fn max_examined() -> usize {
    settings::usize_of(assist().covering_max_examined)
}
fn lexical_chunks() -> usize {
    settings::usize_of(assist().covering_lexical_chunks)
}
fn lookup_names() -> usize {
    settings::usize_of(assist().covering_lookup_names)
}
fn max_read() -> usize {
    settings::usize_of(assist().covering_max_read)
}
fn max_tests_per_link() -> usize {
    settings::usize_of(assist().covering_tests_per_link)
}
fn min_name() -> usize {
    settings::usize_of(assist().covering_min_name)
}

struct Candidate {
    path: String,
    paired: bool,
}

impl Kernel {
    /// `covering_tests`: the test files that cover `target.path` (or one symbol it defines),
    /// each with its evidence, and a command for each project that runs only those.
    pub fn covering_tests(&self, target: &TestsTarget) -> Result<CoveringTests> {
        ensure!(
            !target.path.is_empty() && target.path.len() <= 4096,
            "path must be 1..4096 bytes"
        );
        let read = self.current_reader()?;
        read.require_path(&target.path)?;
        let compact = read
            .artifact(&target.path)?
            .context("path is not indexed")?;
        let language = compact.language.clone();
        let role = test_catalog::role(&target.path, &language);
        let catalog = test_catalog::catalog();
        let mut reply = CoveringTests {
            schema: TESTS_SCHEMA.into(),
            hook_publication: if matches!(caller(), Caller::Hook) {
                Some(find::revision(&read)?)
            } else {
                None
            },
            target: target.clone(),
            target_hash: matches!(caller(), Caller::Hook).then(|| compact.content_hash.clone()),
            role,
            language: language.clone(),
            catalog_entry: String::new(),
            symbols: Vec::new(),
            links: Vec::new(),
            more_links: 0,
            commands: Vec::new(),
            note: None,
            examined: 0,
            examination_truncated: false,
            settings: stamp(),
        };
        let Some(entry) = catalog.entry_for(&language) else {
            reply.note = Some(format!("No test catalog entry for language {language}."));
            return Ok(reply);
        };
        reply.catalog_entry = entry.id.clone();
        if let Some(none) = &entry.none {
            reply.note = Some(none.clone());
            return Ok(reply);
        }
        if role == FileRole::Test {
            reply.note = Some("The path is itself a test file.".into());
            return Ok(reply);
        }
        let artifact = self.current_artifact(&read, &target.path, false)?;
        let mut symbols: BTreeSet<String> = artifact
            .facts
            .iter()
            .filter(|fact| fact.kind == "definition" && usable_name(&fact.name))
            .map(|fact| fact.name.clone())
            .collect();
        if let Some(symbol) = &target.symbol {
            ensure!(
                symbols.contains(symbol),
                "the path defines no symbol {symbol}"
            );
            symbols = BTreeSet::from([symbol.clone()]);
        }
        reply.symbols = symbols.iter().cloned().collect();
        let (source_stem, _) = test_catalog::stem_and_extension(&target.path);

        // Test files of the same catalog entry. Only those that pair with the target by name, or in
        // which the lexical index or the fact postings find a target name, are loaded: reading every
        // test file of a large repository does not fit the hook's time limit (Phase 1 step 1.7).
        let mut tests = BTreeSet::new();
        for member in &entry.languages {
            for path in all_paths(&read, Lookup::Language(member))? {
                if path != target.path && entry.is_test_path(&path) {
                    tests.insert(path);
                }
            }
        }
        // For each test file, how many distinct target names the lexical index or the fact postings
        // find in it. The files that match the most names, and every file paired by name, are read.
        let mut matches: BTreeMap<String, BTreeSet<&String>> = BTreeMap::new();
        // The longest names are the most specific; a file with hundreds of definitions is looked up by
        // its first lookup_names() of them, and every name still counts when a candidate is read.
        let mut lookup: Vec<&String> = symbols.iter().collect();
        lookup.sort_by_key(|name| (std::cmp::Reverse(name.len()), (*name).clone()));
        if lookup.len() > lookup_names() {
            reply.examination_truncated = true;
            lookup.truncate(lookup_names());
        }
        for symbol in lookup {
            for path in all_paths(&read, Lookup::FactName(symbol))? {
                if tests.contains(&path) {
                    matches.entry(path).or_default().insert(symbol);
                }
            }
            let query = SearchQuery {
                text: symbol.clone(),
                path_prefix: None,
                limit: lexical_chunks(),
                max_bytes: 65_536,
            };
            let page = read.lexical_reference_page(&query, None, false, true, Some(&tests))?;
            if page.values.len() >= lexical_chunks() || page.incomplete {
                reply.examination_truncated = true;
            }
            for candidate in page.values {
                matches
                    .entry(candidate.citation.path)
                    .or_default()
                    .insert(symbol);
            }
        }
        let mut ranked: Vec<(usize, String)> = matches
            .iter()
            .map(|(path, names)| (names.len(), path.clone()))
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        if ranked.len() > max_read() {
            reply.examination_truncated = true;
            ranked.truncate(max_read());
        }
        let chosen: BTreeSet<String> = ranked.into_iter().map(|(_, path)| path).collect();
        let mut candidates: Vec<Candidate> = tests
            .iter()
            .filter_map(|path| {
                let (stem, _) = test_catalog::stem_and_extension(path);
                let paired = entry.pairs(stem, source_stem);
                (paired || chosen.contains(path)).then(|| Candidate {
                    path: path.clone(),
                    paired,
                })
            })
            .collect();
        candidates.sort_by_key(|c| (!c.paired, c.path.clone()));
        if candidates.len() > max_examined() {
            reply.examination_truncated = true;
            candidates.truncate(max_examined());
        }
        reply.examined = candidates.len();

        let mut links = Vec::new();
        for candidate in &candidates {
            if let Some(link) = self.link(&read, entry, candidate, &symbols)? {
                links.push(link);
            }
        }
        links.sort_by(|a, b| {
            (
                a.confidence,
                a.evidence,
                std::cmp::Reverse(a.uses.len()),
                &a.path,
            )
                .cmp(&(
                    b.confidence,
                    b.evidence,
                    std::cmp::Reverse(b.uses.len()),
                    &b.path,
                ))
        });
        if links.len() > MAX_LINKS {
            reply.more_links = links.len() - MAX_LINKS;
            links.truncate(MAX_LINKS);
        }
        if matches!(caller(), Caller::Hook) && !links.is_empty() {
            match entry.id.as_str() {
                "dotnet" => self.verify_csharp_calls(&read, &compact, &symbols, &mut links)?,
                "python" => python::verify(&read, &compact, &symbols, &mut links)?,
                _ => {}
            }
        }
        reply.commands = self.commands(&read, entry, &links)?;
        if links.is_empty() {
            reply.note = Some(if symbols.is_empty() {
                "The file defines no names a test could be linked on, and no test file pairs with it by name.".into()
            } else {
                "No indexed test names what this file defines, and none pairs with it by name. Tests that reach it \
                 through HTTP, reflection or generated code cannot be seen by static reading."
                    .into()
            });
        } else if reply.commands.is_empty() {
            reply.note = Some(match &entry.commands {
                None => format!(
                    "No command is known for {}; the linked tests are named without one.",
                    entry.id
                ),
                Some(_) => {
                    "No project file for these tests was found, so no command is given.".into()
                }
            });
        }
        reply.links = links;
        Ok(reply)
    }

    fn link(
        &self,
        read: &CurrentRead,
        entry: &CatalogEntry,
        candidate: &Candidate,
        symbols: &BTreeSet<String>,
    ) -> Result<Option<TestLink>> {
        let artifact = self.current_artifact(read, &candidate.path, false)?;
        let mut text_bytes = 0usize;
        let mut lines_using: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
        let mut framework_text = String::new();
        for chunk in &artifact.chunks {
            if text_bytes >= MAX_TEST_BYTES {
                break;
            }
            text_bytes += chunk.text.len();
            if framework_text.len() < 64 * 1024 {
                framework_text.push_str(&chunk.text);
            }
            for (offset, line) in chunk.text.lines().enumerate() {
                for word in identifiers(line) {
                    if symbols.contains(word) {
                        lines_using
                            .entry(chunk.start_line + offset)
                            .or_default()
                            .insert(word.to_owned());
                    }
                }
            }
        }
        let uses: BTreeSet<String> = lines_using.values().flatten().cloned().collect();
        if uses.is_empty() && !candidate.paired {
            return Ok(None);
        }
        // The innermost definition around each use is the test that uses it.
        let definitions: Vec<_> = artifact
            .facts
            .iter()
            .filter(|fact| fact.kind == "definition")
            .collect();
        let mut tests = Vec::new();
        let mut inside = false;
        let mut witnesses = Vec::new();
        let include_witnesses = matches!(caller(), Caller::Hook);
        for (line, names) in &lines_using {
            let innermost = definitions
                .iter()
                .filter(|fact| fact.start_line <= *line && *line <= fact.end_line)
                .min_by_key(|fact| fact.end_line - fact.start_line);
            if let Some(fact) = innermost {
                inside = true;
                if !tests.contains(&fact.name) && tests.len() < max_tests_per_link() {
                    tests.push(fact.name.clone());
                }
                if include_witnesses && tests.contains(&fact.name) {
                    for name in names.iter().take(32usize.saturating_sub(witnesses.len())) {
                        witnesses.push(TestWitness {
                            test: fact.name.clone(),
                            symbol: name.clone(),
                            line: *line,
                        });
                    }
                }
            }
        }
        let (evidence, confidence) = match (uses.len(), inside, candidate.paired) {
            (0, _, true) => (LinkEvidence::Naming, Confidence::Low),
            (_, true, true) => (LinkEvidence::Reference, Confidence::High),
            (n, true, false) if n >= 2 => (LinkEvidence::Reference, Confidence::High),
            (_, true, false) => (LinkEvidence::Reference, Confidence::Medium),
            (_, false, true) => (LinkEvidence::Mention, Confidence::Medium),
            (_, false, false) => (LinkEvidence::Mention, Confidence::Low),
        };
        Ok(Some(TestLink {
            path: candidate.path.clone(),
            evidence,
            confidence,
            uses: uses.into_iter().collect(),
            content_hash: include_witnesses.then_some(artifact.content_hash),
            tests,
            witnesses,
            verified_references: Vec::new(),
            framework: entry.framework_in(&framework_text).map(|f| f.id.clone()),
        }))
    }

    fn verify_csharp_calls(
        &self,
        read: &CurrentRead,
        source: &airk_core::Artifact,
        symbols: &BTreeSet<String>,
        links: &mut [TestLink],
    ) -> Result<()> {
        use airk_ingest::syntax::csharp_references::{static_members, verified_calls};
        let Some(text) = retained_text(read, source)? else {
            return Ok(());
        };
        let mut members = static_members(&text);
        members.retain(|m| symbols.contains(&m.name));
        let classes: BTreeSet<_> = members.iter().map(|m| m.class.clone()).collect();
        for class in classes {
            // An incomplete posting list or another declaration of the receiver's name cannot
            // establish a unique indexed class. Keep the check bounded on common identifiers.
            let page = read.lookup_paths(Lookup::FactName(&class), "", None, 16)?;
            let mut unique = page.next_after.is_none() && page.paths.contains(&source.path);
            for path in page.paths.iter().filter(|path| **path != source.path) {
                if !unique {
                    break;
                }
                let other = self.current_artifact(read, path, false)?;
                unique = !other
                    .facts
                    .iter()
                    .any(|f| f.kind == "definition" && f.name == class);
            }
            if !unique {
                members.retain(|m| m.class != class);
            }
        }
        if members.is_empty() {
            return Ok(());
        }
        for link in links {
            if link.framework.as_deref() != Some("xunit") || link.tests.is_empty() {
                continue;
            }
            let Some(file) = read.artifact(&link.path)? else {
                continue;
            };
            if let Some(text) = retained_text(read, &file)? {
                link.verified_references = verified_calls(&text, &members, &link.tests);
            }
        }
        Ok(())
    }

    /// One command per linked test file, from the catalog, filled with what the repository holds.
    fn commands(
        &self,
        read: &CurrentRead,
        entry: &CatalogEntry,
        links: &[TestLink],
    ) -> Result<Vec<TestCommand>> {
        let Some(commands) = &entry.commands else {
            return Ok(Vec::new());
        };
        let mut out: Vec<TestCommand> = Vec::new();
        for link in links {
            let project = self.project_for(read, entry, &link.path)?;
            if matches!(caller(), Caller::Hook) {
                if let Some(project) = &project
                    && entry.id == "dotnet"
                    && link.framework.as_deref() == Some("xunit")
                    && !link.witnesses.is_empty()
                {
                    let artifact = self.current_artifact(read, &link.path, true)?;
                    out.extend(xunit_commands(link, &project.path, &artifact));
                } else if entry.id == "python" && !link.verified_references.is_empty() {
                    out.extend(python::commands(link, entry, project.as_ref()));
                } else if let Some(command) = file_command(entry, link, project.as_ref()) {
                    out.push(command);
                }
                continue;
            }
            let (stem, _) = test_catalog::stem_and_extension(&link.path);
            let mut values = BTreeMap::new();
            values.insert("file", link.path.clone());
            values.insert("file_stem", stem.to_owned());
            if entry.class_from_stem {
                values.insert("class", stem.to_owned());
            }
            if let Some((dir, _)) = link.path.rsplit_once('/') {
                values.insert("dir", dir.to_owned());
            }
            if let Some(project) = &project {
                values.insert("project", project.path.clone());
                if let Some(package) = &project.package {
                    values.insert("package", package.clone());
                }
            }
            // Narrowest selector the catalog has for this layout: a class or a file, else the project.
            let in_rust_test_folder = entry.id == "rust" && link.path.contains("/tests/");
            let template = match entry.id.as_str() {
                "rust" if in_rust_test_folder => commands.file.as_ref(),
                "rust" => None,
                _ if entry.class_from_stem => commands.class.as_ref().or(commands.file.as_ref()),
                _ => commands.file.as_ref(),
            }
            .unwrap_or(&commands.all);
            let Some(command) = test_catalog::expand(template, &values) else {
                continue;
            };
            if let Some(same) = out.iter_mut().find(|c| c.command == command) {
                same.selects.push(link.path.clone());
                continue;
            }
            // A project file that the command needs makes the catalog's command consistent with the repository.
            let trust = if project.is_some() {
                entry.trust().min(CommandTrust::Consistent)
            } else {
                CommandTrust::Catalog
            };
            out.push(TestCommand {
                command,
                trust,
                method: None,
                whole_file: false,
                project: project.map(|p| p.path),
                selects: vec![link.path.clone()],
                preconditions: Vec::new(),
            });
        }
        Ok(out)
    }

    /// The nearest project file above a test file that the catalog recognizes as a test project.
    fn project_for(
        &self,
        read: &CurrentRead,
        entry: &CatalogEntry,
        test_path: &str,
    ) -> Result<Option<Project>> {
        let Some(marker) = &entry.project else {
            return Ok(None);
        };
        let mut dir = test_path.rsplit_once('/').map(|(d, _)| d.to_owned());
        while let Some(current) = dir {
            let prefix = if current.is_empty() {
                String::new()
            } else {
                format!("{current}/")
            };
            let page = read.lookup_paths(Lookup::Files, &prefix, None, 4096)?;
            for path in page
                .paths
                .iter()
                .filter(|p| !p[prefix.len()..].contains('/') && entry.is_project_file(p))
            {
                let text = self.project_text(read, path)?;
                if marker.contains.is_empty()
                    || marker
                        .contains
                        .iter()
                        .any(|needle| text.contains(needle.as_str()))
                {
                    return Ok(Some(Project {
                        path: path.clone(),
                        package: package_name(&text),
                    }));
                }
            }
            dir = if current.is_empty() {
                None
            } else {
                Some(
                    current
                        .rsplit_once('/')
                        .map(|(d, _)| d.to_owned())
                        .unwrap_or_default(),
                )
            };
        }
        Ok(None)
    }

    fn project_text(&self, read: &CurrentRead, path: &str) -> Result<String> {
        let artifact = self.current_artifact(read, path, false)?;
        Ok(artifact
            .chunks
            .iter()
            .map(|c| c.text.as_str())
            .take(64)
            .collect::<Vec<_>>()
            .join("\n"))
    }
}

/// Commands shown by an edit hook have an exact method manifest. A class or
/// project selector can run unrelated tests in the same fixture.
fn xunit_commands(
    link: &TestLink,
    project: &str,
    artifact: &airk_core::Artifact,
) -> Vec<TestCommand> {
    use sha2::{Digest, Sha256};

    let Some(shell_path) = shell_argument(project) else {
        return Vec::new();
    };
    if !project.ends_with(".csproj")
        || artifact.chunks.iter().map(|c| c.text.len()).sum::<usize>() > MAX_TEST_BYTES
    {
        return Vec::new();
    }
    let source: String = artifact.chunks.iter().map(|c| c.text.as_str()).collect();
    if format!("{:x}", Sha256::digest(source.as_bytes())) != artifact.content_hash {
        return Vec::new();
    }
    airk_ingest::syntax::xunit_method_selectors(&source, &link.tests)
        .into_iter()
        .map(|(method, selector)| TestCommand {
            command: format!("dotnet test {shell_path} --filter FullyQualifiedName={selector}"),
            method: Some(method),
            whole_file: false,
            project: Some(project.to_owned()),
            selects: vec![link.path.clone()],
            trust: CommandTrust::Consistent,
            preconditions: Vec::new(),
        })
        .collect()
}

/// Runner options that select the literal test file. A directory, target name or
/// module root (such as Zig's test build) can select additional test files.
fn file_command(
    entry: &CatalogEntry,
    link: &TestLink,
    project: Option<&Project>,
) -> Option<TestCommand> {
    if !link.tests.is_empty()
        || !matches!(
            entry.id.as_str(),
            "python"
                | "ruby"
                | "php"
                | "dart"
                | "beam"
                | "perl"
                | "lua"
                | "powershell"
                | "shell"
                | "solidity"
        )
    {
        return None;
    }
    let template = entry.commands.as_ref()?.file.as_ref()?;
    let prefix = template.strip_suffix(" {file}")?;
    if prefix.contains(['{', '}']) {
        return None;
    }
    let file = shell_argument(&link.path)?;
    Some(TestCommand {
        command: format!("{prefix} {file}"),
        method: None,
        whole_file: true,
        project: project.map(|p| p.path.clone()),
        selects: vec![link.path.clone()],
        trust: if project.is_some() {
            entry.trust().min(CommandTrust::Consistent)
        } else {
            CommandTrust::Catalog
        },
        preconditions: Vec::new(),
    })
}

/// The hook prints a command for use across shells. Keep wildcard, option and
/// shell expansion syntax out of every path; quote paths containing spaces.
fn shell_argument(path: &str) -> Option<String> {
    if path.starts_with('-')
        || path.split('/').any(|part| matches!(part, "" | "." | ".."))
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" /_.-".contains(&b))
    {
        return None;
    }
    Some(if path.contains(' ') {
        format!("\"{path}\"")
    } else {
        path.to_owned()
    })
}

fn retained_text(read: &CurrentRead, artifact: &airk_core::Artifact) -> Result<Option<String>> {
    if artifact.bytes > MAX_TEST_BYTES || !read.retained_source_available(artifact) {
        return Ok(None);
    }
    let bytes = read.read_retained_source_bounded(artifact, MAX_TEST_BYTES as u64)?;
    Ok(String::from_utf8(bytes).ok())
}

struct Project {
    path: String,
    package: Option<String>,
}

/// A Cargo `[package]` name, the one placeholder a project file supplies.
fn package_name(text: &str) -> Option<String> {
    let mut in_package = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
        } else if in_package && let Some(rest) = line.strip_prefix("name") {
            let value = rest
                .trim_start()
                .strip_prefix('=')?
                .trim()
                .trim_matches('"');
            return (!value.is_empty()).then(|| value.to_owned());
        }
    }
    None
}

fn usable_name(name: &str) -> bool {
    name.len() >= min_name()
        && !assist()
            .covering_common_names
            .iter()
            .any(|common| common == name)
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_')
}

/// Identifier-shaped words of a line.
fn identifiers(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
}

fn all_paths(read: &CurrentRead, lookup: Lookup<'_>) -> Result<Vec<String>> {
    let mut paths = Vec::new();
    let mut after: Option<String> = None;
    loop {
        let page = read.lookup_paths(lookup, "", after.as_deref(), 2048)?;
        paths.extend(page.paths);
        match page.next_after {
            Some(next) if paths.len() < 200_000 => after = Some(next),
            _ => break,
        }
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::{identifiers, package_name, usable_name};

    #[test]
    fn member_execution_starts_at_publication_readiness_and_keeps_the_parent_deadline() {
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let parent = start + Duration::from_millis(5000);
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(
            super::CodeDeadline::member_at(at(3000), parent, 100).wall,
            at(3100)
        );
        assert_eq!(
            super::CodeDeadline::member_at(at(3000), parent, 2500).wall,
            parent
        );
        assert_eq!(
            super::CodeDeadline::member_at(at(5001), parent, 100).wall,
            parent
        );
        assert_eq!(
            super::CodeDeadline::member_at(at(2500), parent, 0).wall,
            at(2500)
        );
    }

    #[test]
    fn package_names_come_from_the_package_table_only() {
        assert_eq!(
            package_name("[package]\nname = \"core-x\"\nversion = \"1\"\n").as_deref(),
            Some("core-x")
        );
        assert_eq!(package_name("[workspace]\nname = \"no\"\n"), None);
        assert_eq!(
            package_name("[dependencies]\nname = \"no\"\n[package]\nname=\"yes\"\n").as_deref(),
            Some("yes")
        );
    }

    #[test]
    fn short_and_common_names_are_not_linked_on() {
        assert!(usable_name("WidgetBuilder"));
        assert!(!usable_name("id"));
        assert!(!usable_name("new"));
        assert!(!usable_name("2nd"));
        assert_eq!(
            identifiers("let w = WidgetBuilder::new(a_b);").collect::<Vec<_>>(),
            ["let", "w", "WidgetBuilder", "new", "a_b"]
        );
    }
}
