// SPDX-License-Identifier: Apache-2.0
//! Written project build cues; no evaluation, package resolution, or build graph.
mod bazel;
mod gradle;

use crate::build_facts::{DependencyScope::Normal, Facts, SignalKind, Signals};
use anyhow::{Result, ensure};
use quick_xml::events::Event;
use tree_sitter::{Node, Parser};

pub(crate) fn analyze(path: &str, text: &str, adapter_id: &str) -> Result<crate::syntax::Analysis> {
    ensure!(
        text.len() <= crate::MAX_STRUCTURED_BYTES,
        "project source exceeds byte limit"
    );
    let mut parser = Parser::new();
    let language = match adapter_id {
        "starlark" => tree_sitter_python::LANGUAGE.into(),
        "gradle-kotlin" => tree_sitter_kotlin_ng::LANGUAGE.into(),
        _ => anyhow::bail!("unknown project build adapter"),
    };
    parser.set_language(&language)?;
    let tree = parser
        .parse(text, None)
        .ok_or_else(|| anyhow::anyhow!("project parser returned no tree"))?;
    let mut facts = Facts::new(path, text, adapter_id)?;
    let mut pending = vec![(tree.root_node(), Context::None)];
    let mut visited = 0usize;
    while let Some((node, context)) = pending.pop() {
        visited += 1;
        ensure!(visited <= 500_000, "project parser node limit exceeded");
        let next = if !node.has_error() && !node.is_missing() {
            match adapter_id {
                "starlark" => bazel::visit(node, text, context, &mut facts)?,
                _ => gradle::visit(node, text, context, &mut facts)?,
            }
        } else {
            context
        };
        for index in (0..node.named_child_count()).rev() {
            ensure!(
                pending.len() < 500_000,
                "project parser pending limit exceeded"
            );
            if let Some(child) = node.named_child(index) {
                pending.push((child, next));
            }
        }
    }
    for fact in &mut facts.facts {
        fact.code
            .as_mut()
            .expect("structural evidence")
            .producer_version = "project-facts/1".into();
    }
    let mut overlay = facts.finish(tree.root_node().has_error());
    if adapter_id == "gradle-kotlin" {
        let mut native = crate::syntax::analyze_selected(path, text, "kotlin")?;
        ensure!(
            native.facts.len() + overlay.facts.len() <= 10_000,
            "combined project fact limit exceeded"
        );
        if native.status == "partial-syntax" {
            overlay.status = native.status;
        }
        native.facts.append(&mut overlay.facts);
        overlay.facts = native.facts;
    }
    ensure!(
        serde_json::to_vec(&overlay.facts)?.len() <= 16_777_216,
        "project evidence byte limit exceeded"
    );
    Ok(overlay)
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Context {
    None,
    Dependencies,
    Plugins,
    Tasks,
    Configurations,
    Load,
}

fn text<'a>(node: Node<'_>, source: &'a str) -> &'a str {
    source.get(node.byte_range()).unwrap_or("")
}

fn named<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .find(|child| child.kind() == kind)
}

fn emit(facts: &mut Facts<'_>, node: Node<'_>, kind: &str, name: &str) -> Result<()> {
    facts.push(node.start_byte(), node.end_byte(), kind, node.kind(), name)
}

/// Profile signals of an MSBuild project file: its SDK, target frameworks,
/// package and project references. Only the standing structure is read:
/// items directly in `Project/ItemGroup` and properties directly in
/// `Project/PropertyGroup`. A reference anywhere else, such as inside a
/// target or a `Choose`, cannot be represented and leaves the answer partial.
/// Every written condition of the element and its groups is kept as one
/// grouped conjunction, cited by a span from the outermost conditioned group
/// to the element. A name written under a condition never becomes the
/// project's identity; the project file names it instead. Properties are not
/// expanded and imports are not followed. Returns whether the whole file was
/// read.
pub(crate) fn msbuild_signals(path: &str, out: &mut Signals<'_>, text: &str) -> Result<bool> {
    struct Open {
        name: String,
        start: usize,
        content: usize,
        condition: Option<String>,
    }
    /// The guards that apply to an element inside `stack`, and where the
    /// outermost one is written.
    fn guards(stack: &[Open], own: Option<&str>, start: usize) -> (Option<String>, usize) {
        let first = stack
            .iter()
            .find(|open| open.condition.is_some())
            .map_or(start, |open| open.start);
        let written = stack
            .iter()
            .filter_map(|open| open.condition.as_deref())
            .chain(own);
        (crate::build_facts::conjunction(written), first)
    }
    let stem = path
        .rsplit('/')
        .next()
        .and_then(|name| name.rsplit_once('.'))
        .map_or("", |(stem, _)| stem);
    let mut reader = quick_xml::Reader::from_str(text);
    let mut stack: Vec<Open> = Vec::new();
    let mut events = 0usize;
    let mut named = false;
    let mut complete = true;
    let mut root: Option<(usize, usize)> = None;
    loop {
        let start = reader.buffer_position() as usize;
        let event = reader.read_event()?;
        let end = reader.buffer_position() as usize;
        events += 1;
        ensure!(events <= 500_000, "project file exceeds XML event limit");
        match event {
            Event::Start(ref element) | Event::Empty(ref element) => {
                ensure!(stack.len() < 128, "project file exceeds XML depth limit");
                let name = std::str::from_utf8(element.name().as_ref())?.to_owned();
                let mut attributes = Vec::new();
                for attribute in element.attributes() {
                    let attribute = attribute?;
                    ensure!(
                        attributes.len() < 256,
                        "project file exceeds attribute limit"
                    );
                    attributes.push((
                        std::str::from_utf8(attribute.key.as_ref())?.to_owned(),
                        crate::documents::attribute_value(&attribute)?,
                    ));
                }
                let attribute = |key: &str| {
                    attributes
                        .iter()
                        .find(|(name, _)| name == key)
                        .map(|(_, value)| value.as_str())
                };
                let own = attribute("Condition").map(str::to_owned);
                if stack.is_empty() {
                    if name != "Project" {
                        return Ok(false);
                    }
                    root = Some((start, end));
                    if let Some(sdk) = attribute("Sdk") {
                        for sdk in sdk.split(';') {
                            out.push((start, end), SignalKind::Sdk, sdk, None, None, Normal)?;
                        }
                    }
                }
                if matches!(name.as_str(), "PackageReference" | "ProjectReference") {
                    // The standing item structure: `Project/ItemGroup/<item>`.
                    let standing = stack.len() == 2
                        && stack[0].name == "Project"
                        && stack[1].name == "ItemGroup";
                    if !standing {
                        complete = false;
                    } else if let Some(include) = attribute("Include") {
                        let (condition, first) = guards(&stack, own.as_deref(), start);
                        if name == "PackageReference" {
                            out.push(
                                (first, end),
                                SignalKind::Dependency,
                                include,
                                attribute("Version"),
                                condition.as_deref(),
                                Normal,
                            )?;
                        } else {
                            let target = include
                                .rsplit(['/', '\\'])
                                .next()
                                .and_then(|name| name.rsplit_once('.'))
                                .map_or(include, |(stem, _)| stem);
                            out.push(
                                (first, end),
                                SignalKind::ProjectReference,
                                target,
                                Some(include),
                                condition.as_deref(),
                                Normal,
                            )?;
                        }
                    }
                }
                if matches!(event, Event::Start(_)) {
                    stack.push(Open {
                        name,
                        start,
                        content: end,
                        condition: own,
                    });
                }
            }
            Event::End(_) => {
                let open = stack
                    .pop()
                    .ok_or_else(|| anyhow::anyhow!("unmatched XML end"))?;
                // The standing property structure: `Project/PropertyGroup/<property>`.
                let standing = stack.len() == 2
                    && stack[0].name == "Project"
                    && stack[1].name == "PropertyGroup";
                let value = text.get(open.content..start).unwrap_or("").trim();
                if standing && !value.is_empty() && !value.contains('<') {
                    let (condition, first) = guards(&stack, open.condition.as_deref(), open.start);
                    let span = (first, start.max(open.content + 1));
                    match open.name.as_str() {
                        "TargetFramework" | "TargetFrameworks" => {
                            for framework in value.split(';') {
                                out.push(
                                    span,
                                    SignalKind::Framework,
                                    framework,
                                    None,
                                    condition.as_deref(),
                                    Normal,
                                )?;
                            }
                        }
                        // Only an unconditional name is the project's identity.
                        "AssemblyName" | "PackageId" if !named && condition.is_none() => {
                            named = true;
                            out.push(span, SignalKind::Package, value, None, None, Normal)?;
                        }
                        "Version" => {
                            out.push(
                                span,
                                SignalKind::PackageVersion,
                                stem,
                                Some(value),
                                condition.as_deref(),
                                Normal,
                            )?;
                        }
                        _ => {}
                    }
                }
            }
            Event::DocType(_) => return Ok(false),
            Event::Eof => break,
            _ => {}
        }
    }
    // MSBuild names the assembly after its project file unless it says
    // otherwise without a condition.
    if !named && let Some(span) = root {
        out.push(span, SignalKind::Package, stem, None, None, Normal)?;
    }
    Ok(complete && root.is_some() && stack.is_empty())
}

/// A `replace` target that is a local directory, as Go requires: `./` or `../`.
fn local_directory(target: &str) -> bool {
    target.starts_with("./") || target.starts_with("../")
}

/// A Go module version such as `v1.2.3` or `v0.0.0-2024…`.
fn go_version(version: &str) -> bool {
    version
        .strip_prefix('v')
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// Profile signals of a `go.mod` file: the module path, the Go version, each
/// requirement and each replacement, by a local directory or by something
/// else. Returns whether every directive was understood. One that was not may
/// replace any module, so no local replacement is reported beside it.
pub(crate) fn go_module_signals(out: &mut Signals<'_>, text: &str) -> Result<bool> {
    let mut complete = true;
    let mut block: Option<(&str, (usize, usize))> = None;
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let written = line.split("//").next().unwrap_or("").trim();
        if written.is_empty() {
            continue;
        }
        let span = (
            start + line.find(|c: char| !c.is_whitespace()).unwrap_or(0),
            start + line.trim_end().len().max(1),
        );
        let (directive, rest, opened) = match block {
            Some(_) if written == ")" => {
                block = None;
                continue;
            }
            Some((directive, opened)) => (directive, written, Some(opened)),
            None => {
                let (directive, rest) = written
                    .split_once(char::is_whitespace)
                    .unwrap_or((written, ""));
                let rest = rest.trim();
                if rest == "(" {
                    block = Some((directive, span));
                    continue;
                }
                (directive, rest, None)
            }
        };
        let fields: Vec<&str> = rest.split_whitespace().collect();
        // Inside a block, the opening line states the directive.
        let read = |out: &mut Signals<'_>| go_directive(out, span, directive, &fields);
        complete &= match opened {
            Some(opened) => out.under(opened, read)?,
            None => read(out)?,
        };
    }
    let complete = complete && block.is_none();
    if !complete {
        out.signals
            .retain(|signal| signal.kind != SignalKind::PathDependency);
    }
    Ok(complete)
}

/// One `go.mod` directive. Returns whether it was understood.
fn go_directive(
    out: &mut Signals<'_>,
    span: (usize, usize),
    directive: &str,
    fields: &[&str],
) -> Result<bool> {
    match (directive, fields) {
        ("module", [module]) => out.push(
            span,
            SignalKind::Package,
            module.trim_matches('"'),
            None,
            None,
            Normal,
        )?,
        ("go", [version]) => out.push(span, SignalKind::Sdk, "go", Some(version), None, Normal)?,
        ("require", [module, version]) => out.push(
            span,
            SignalKind::Dependency,
            module,
            Some(version),
            None,
            Normal,
        )?,
        // The supported shapes only. A replacement for one version keeps
        // that version as its condition; anything else is incomplete.
        ("replace", fields) => {
            let (module, version, target) = match fields {
                [module, "=>", target] if local_directory(target) => (module, None, Some(target)),
                [module, version, "=>", target]
                    if go_version(version) && local_directory(target) =>
                {
                    (module, Some(version), Some(target))
                }
                // Another module, at a version of its own.
                [module, "=>", target, at] if !local_directory(target) && go_version(at) => {
                    (module, None, None)
                }
                [module, version, "=>", target, at]
                    if go_version(version) && !local_directory(target) && go_version(at) =>
                {
                    (module, Some(version), None)
                }
                _ => return Ok(false),
            };
            let before = out.signals.len();
            out.push(
                span,
                if target.is_some() {
                    SignalKind::PathDependency
                } else {
                    SignalKind::Replacement
                },
                module,
                target.copied(),
                version.copied(),
                Normal,
            )?;
            // A refused spelling hides which module it replaces.
            return Ok(out.signals.len() > before);
        }
        ("toolchain" | "exclude" | "retract" | "godebug" | "tool" | "ignore", _) => {}
        _ => return Ok(false),
    }
    Ok(true)
}

/// The project type of a solution folder, which groups entries and is no project.
const SOLUTION_FOLDER: &str = "{2150E333-8FDC-42A3-9474-1A3956D46DE8}";

/// The name a listed project file gives its project.
fn project_name(written: &str) -> &str {
    let file = written.rsplit(['/', '\\']).next().unwrap_or(written);
    file.rsplit_once('.').map_or(file, |(stem, _)| stem)
}

/// Profile signals of a `.sln` file: the solution, named by its file, and each
/// project it lists. Only a top-level block from its
/// `Project("{type}") = "name", "path", "{id}"` line to its `EndProject` lists
/// one. What stands inside a project's or the solution's sections is
/// configuration, whatever it looks like, and solution folders are groups.
/// Returns whether every other line was understood.
pub(crate) fn solution_signals(basename: &str, out: &mut Signals<'_>, text: &str) -> Result<bool> {
    let mut complete = true;
    let mut opened = false;
    // The line that ends the block, and the section in it, this line is in.
    let mut block: Option<&str> = None;
    let mut section: Option<&str> = None;
    // The project of the open block, listed once its block has ended.
    let mut listed: Option<((usize, usize), &str)> = None;
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let written = line.trim_start_matches('\u{feff}').trim();
        let span = (start, start + line.trim_end().len().max(1));
        if let Some(end) = section {
            if written == end {
                section = None;
            }
            continue;
        }
        if written.is_empty() || (opened && written.starts_with('#')) {
            continue;
        }
        if !opened {
            // Nothing before the format line belongs to a solution.
            if !written.starts_with("Microsoft Visual Studio Solution File") {
                return Ok(false);
            }
            opened = true;
            out.push_solution(span, basename)?;
            continue;
        }
        if let Some(end) = block {
            if written == end {
                block = None;
                if let Some((span, path)) = listed.take() {
                    out.push(
                        span,
                        SignalKind::SolutionProject,
                        project_name(path),
                        Some(path),
                        None,
                        Normal,
                    )?;
                }
            } else if end == "EndProject" && written.starts_with("ProjectSection(") {
                section = Some("EndProjectSection");
            } else if end == "EndGlobal" && written.starts_with("GlobalSection(") {
                section = Some("EndGlobalSection");
            } else {
                complete = false;
            }
            continue;
        }
        if written == "Global" {
            block = Some("EndGlobal");
        } else if let Some(rest) = written.strip_prefix("Project(") {
            block = Some("EndProject");
            // "{type}") = "name", "path", "{id}": the quoted parts are the odd ones.
            let parts: Vec<&str> = rest.split('"').collect();
            match parts.as_slice() {
                ["", kind, ") = ", _, ", ", _, ", ", _, ""]
                    if kind.eq_ignore_ascii_case(SOLUTION_FOLDER) => {}
                ["", _, ") = ", _, ", ", path, ", ", _, ""] => listed = Some((span, path)),
                _ => complete = false,
            }
        } else if !["VisualStudioVersion", "MinimumVisualStudioVersion"]
            .iter()
            .any(|known| written.starts_with(known))
        {
            complete = false;
        }
    }
    Ok(complete && opened && block.is_none() && section.is_none())
}

/// [`solution_signals`] of a `.slnx` file: the `Project` elements directly in
/// `Solution` or in one of its `Folder` elements. A project anywhere else, or
/// one without a path, leaves the answer partial.
pub(crate) fn solution_xml_signals(
    basename: &str,
    out: &mut Signals<'_>,
    text: &str,
) -> Result<bool> {
    let mut reader = quick_xml::Reader::from_str(text);
    let mut stack: Vec<String> = Vec::new();
    let mut events = 0usize;
    let mut complete = true;
    let mut opened = false;
    loop {
        let start = reader.buffer_position() as usize;
        let event = reader.read_event()?;
        let end = reader.buffer_position() as usize;
        events += 1;
        ensure!(events <= 500_000, "solution file exceeds XML event limit");
        match event {
            Event::Start(ref element) | Event::Empty(ref element) => {
                ensure!(stack.len() < 128, "solution file exceeds XML depth limit");
                let name = std::str::from_utf8(element.name().as_ref())?.to_owned();
                if stack.is_empty() {
                    if name != "Solution" || opened {
                        return Ok(false);
                    }
                    opened = true;
                    out.push_solution((start, end), basename)?;
                } else if name == "Project" {
                    let listed = matches!(stack.as_slice(), [_])
                        || matches!(stack.as_slice(), [_, folder] if folder == "Folder");
                    let mut path = None;
                    for attribute in element.attributes() {
                        let attribute = attribute?;
                        if attribute.key.as_ref() == b"Path" {
                            path = Some(crate::documents::attribute_value(&attribute)?);
                        }
                    }
                    match path {
                        Some(path) if listed => out.push(
                            (start, end),
                            SignalKind::SolutionProject,
                            project_name(&path),
                            Some(&path),
                            None,
                            Normal,
                        )?,
                        _ => complete = false,
                    }
                }
                if matches!(event, Event::Start(_)) {
                    stack.push(name);
                }
            }
            Event::End(_) => {
                stack
                    .pop()
                    .ok_or_else(|| anyhow::anyhow!("unmatched XML end"))?;
            }
            Event::DocType(_) => return Ok(false),
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(complete && opened && stack.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bazel_loads_targets_labels_and_macros_keep_original_spans() -> Result<()> {
        let source = include_str!("../tests/fixtures/project-build/BUILD.bazel")
            .replace("\r\n", "\n")
            .replace('\n', "\r\n");
        let result = analyze("BUILD.bazel", &source, "starlark")?;
        for (kind, name) in [
            ("load", "rules.bzl"),
            ("build_target", "café"),
            ("label", "@external//archive:reader"),
            ("build_function", "publish_local"),
        ] {
            assert!(
                result
                    .facts
                    .iter()
                    .any(|fact| fact.kind == kind && fact.name.contains(name)),
                "missing {kind} {name}"
            );
        }
        for fact in result.facts {
            let code = fact.code.unwrap();
            let span = code.span.unwrap();
            assert!(source[span.start_byte..span.end_byte].contains(&fact.name));
            assert!(code.fingerprints.is_none());
            assert_eq!(code.producer_version, "project-facts/1");
        }
        Ok(())
    }

    #[test]
    fn gradle_structural_overlay_preserves_generic_kotlin_definitions() -> Result<()> {
        let source = include_str!("../tests/fixtures/project-build/build.gradle.kts");
        let result = analyze("build.gradle.kts", source, "gradle-kotlin")?;
        for (kind, name) in [
            ("plugin", "fictional.local"),
            ("dependency", "fictional:archive:1.2"),
            ("task", "inspectCafé"),
            ("configuration", "archiveTools"),
            ("module", ":shared"),
            ("definition", "localCount"),
        ] {
            assert!(
                result
                    .facts
                    .iter()
                    .any(|fact| fact.kind == kind && fact.name.contains(name)),
                "missing {kind} {name}"
            );
        }
        assert!(
            result
                .facts
                .iter()
                .filter(|fact| fact.kind == "task")
                .all(|fact| !fact.name.starts_with("println"))
        );
        assert!(
            result
                .facts
                .iter()
                .filter_map(|fact| fact.code.as_ref())
                .filter(|code| code.basis == airk_core::EvidenceBasis::StructuralRule)
                .all(|code| code.fingerprints.is_none())
        );
        Ok(())
    }

    #[test]
    fn strings_comments_and_malformed_calls_do_not_become_targets() -> Result<()> {
        let bazel = analyze(
            "BUILD",
            "# fictional_library(name = 'fake')\nnote = \"load('fake')\"\nfictional_library(name = )\n",
            "starlark",
        )?;
        assert_eq!(bazel.status, "partial-syntax");
        assert!(
            !bazel
                .facts
                .iter()
                .any(|fact| matches!(fact.kind.as_str(), "load" | "build_target"))
        );
        let kotlin = analyze(
            "build.gradle.kts",
            "// tasks.register(\"fake\")\nval note = \"dependencies { implementation(fake) }\"\n",
            "gradle-kotlin",
        )?;
        assert!(
            !kotlin
                .facts
                .iter()
                .any(|fact| matches!(fact.kind.as_str(), "task" | "dependency" | "plugin"))
        );
        Ok(())
    }

    #[test]
    fn target_overflow_fails_explicitly() {
        let text = "fictional_library(name = 'entry')\n".repeat(5001);
        assert!(
            analyze("BUILD", &text, "starlark")
                .is_err_and(|error| error.to_string().contains("fact limit"))
        );
    }
}
