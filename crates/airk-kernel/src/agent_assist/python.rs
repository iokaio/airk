// SPDX-License-Identifier: Apache-2.0
//! Hook-only Python proof for a test that explicitly prepends its sibling src tree.
use super::*;
use airk_ingest::syntax::python_references::Module;

pub(super) fn verify(
    read: &CurrentRead,
    source: &airk_core::Artifact,
    symbols: &BTreeSet<String>,
    links: &mut [TestLink],
) -> Result<()> {
    let (prefix, relative) = if let Some(relative) = source.path.strip_prefix("src/") {
        (String::new(), relative)
    } else if let Some((project, relative)) = source.path.rsplit_once("/src/") {
        (format!("{project}/"), relative)
    } else {
        return Ok(());
    };
    let Some((package, leaf)) = relative.strip_suffix(".py").and_then(|p| p.split_once('/')) else {
        return Ok(());
    };
    if leaf.contains('/') || leaf == "__init__" {
        return Ok(());
    }
    let folder = format!("{prefix}src/{package}");
    // A same-name package can take precedence over its sibling module.
    if read
        .artifact(&format!("{folder}/{leaf}/__init__.py"))?
        .is_some()
    {
        return Ok(());
    }
    let Some(init) = read.artifact(&format!("{folder}/__init__.py"))? else {
        return Ok(());
    };
    let (Some(init), Some(code)) = (retained_text(read, &init)?, retained_text(read, source)?)
    else {
        return Ok(());
    };
    let Some(module) = Module::new(package, leaf, &init, &code, symbols) else {
        return Ok(());
    };
    let test_dir = format!("{prefix}tests/");
    for link in links
        .iter_mut()
        .filter(|l| l.framework.as_deref() == Some("pytest") && !l.tests.is_empty())
    {
        let Some(name) = link.path.strip_prefix(&test_dir) else {
            continue;
        };
        if !name.starts_with("test_") || !name.ends_with(".py") || name.contains('/') {
            continue;
        }
        let Some(file) = read.artifact(&link.path)? else {
            continue;
        };
        if let Some(text) = retained_text(read, &file)? {
            link.verified_references = module.references(&text, &link.tests);
        }
    }
    Ok(())
}

pub(super) fn commands(
    link: &TestLink,
    entry: &CatalogEntry,
    project: Option<&Project>,
) -> Vec<TestCommand> {
    let Some(template) = entry.commands.as_ref().and_then(|c| c.test.as_deref()) else {
        return Vec::new();
    };
    let Some(prefix) = template.strip_suffix(" {file}::{test}") else {
        return Vec::new();
    };
    let Some(file) = shell_argument(&link.path) else {
        return Vec::new();
    };
    let tests: BTreeSet<_> = link
        .verified_references
        .iter()
        .map(|r| r.test.as_str())
        .collect();
    tests
        .into_iter()
        .filter(|t| {
            t.starts_with("test_") && t.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        })
        .map(|name| TestCommand {
            command: format!("{prefix} {file}::{name}"),
            method: Some(name.into()),
            whole_file: false,
            project: project.map(|p| p.path.clone()),
            selects: vec![link.path.clone()],
            trust: CommandTrust::Consistent,
            preconditions: Vec::new(),
        })
        .collect()
}
