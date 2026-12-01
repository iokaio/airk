// SPDX-License-Identifier: Apache-2.0
//! Bind C3 to a documented Compose launch in the live worktree. Recipe and loader
//! recognition are intentionally narrower than Compose or C# evaluation.

use super::{
    Document, ImageDefaults, Input, Launch, Location, MAX_FILE_BYTES, MAX_PATHS, MAX_TOTAL_BYTES,
    Outcome, Presence, resolve_bounded,
};
use crate::service_runtime::agent_hooks::{
    Context, HookReason, HookReply, admit_after_read,
    budget::{Resolution, ScanBudget, ScanLimits, StopToken},
    evidence::{Evidence, ReadLimits},
    generated,
    text::{DataKey, FenceLanguage, OperandKind, TextFormat, structural_spans},
};
use airk_core::agent_assist::{
    hook::Observation,
    session::{TaskKind, TaskPayload},
    settings::AssistSettings,
};
use airk_core::identity::framed_digest;
use airk_process::directory::ObjectIdentity;
use std::path::Path;
#[cfg(test)]
use std::sync::atomic::AtomicBool;
use std::{collections::BTreeMap, io};
use tokio::time::Instant;

const PROGRAM: &str = "Program.cs";
const APPSETTINGS: &str = "appsettings.json";
const BUILD_FILE: &str = "Dockerfile";
const BUILD_PROPS: &str = "Directory.Build.props";
const PROPS_SHAPE: &str = "<Project><PropertyGroup><TargetFramework>net10.0</TargetFramework><ImplicitUsings>enable</ImplicitUsings></PropertyGroup></Project>";
const PROGRAM_SHAPE: &str = "var builder = WebApplication.CreateBuilder(args);\nif (builder.Configuration[\"SecretsDirectory\"] is { Length: > 0 } secretsDirectory)\n    builder.Configuration.AddKeyPerFile(secretsDirectory, optional: false);\nbuilder.AddApprovedKnowledge();\nbuilder.Build().Run();";
const REGISTRATION_SHAPE: &str = "public static class KnowledgeRegistration\n{\n    public static void AddApprovedKnowledge(this WebApplicationBuilder builder) =>\n        builder.Services.AddOptions<KnowledgeSettings>().BindConfiguration(\"Knowledge\");\n}";
const OPTIONS_SHAPE: &str =
    "public sealed class KnowledgeSettings\n{\n    public bool AllowLocalHttp { get; set; }\n}";
const SCAN_MATCHES: usize = 16 * 1024;

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn portable(path: &str) -> bool {
    path.len() <= 240
        && path.split('/').all(|part| {
            !part.is_empty()
                && !matches!(part, "." | "..")
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        })
}

struct Recipe {
    identity: String,
}

impl Recipe {
    fn new(identity: &str) -> Option<Self> {
        let label = identity.strip_prefix("compose.")?.strip_suffix(".yaml")?;
        (!label.is_empty()
            && label.len() <= 48
            && label
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'))
        .then(|| Self {
            identity: identity.into(),
        })
    }

    fn label(&self) -> &str {
        &self.identity["compose.".len()..self.identity.len() - ".yaml".len()]
    }

    fn document(&self) -> String {
        format!("docs/deployment/{}.md", self.label())
    }

    fn matches_read(&self, path: &str) -> bool {
        matches!(basename(path), PROGRAM | APPSETTINGS) || basename(path) == self.identity
    }

    fn inputs(&self, text: &str, budget: &ScanBudget<'_>) -> Option<Vec<String>> {
        const MAX_RECIPE_LINES: usize = 16;
        let layout = structural_spans(text.as_bytes(), TextFormat::Markdown, budget).ok()?;
        if layout
            .live
            .first()
            .is_some_and(|line| line.line == 1 && matches!(line.text.trim(), "---" | "+++"))
        {
            return None;
        }
        let mut resolved = None;
        for operand in budget.iter(layout.operands) {
            let operand = operand.ok()?;
            if !matches!(
                operand.kind,
                OperandKind::Fence(FenceLanguage::PowerShell | FenceLanguage::Ps1)
            ) {
                continue;
            }
            let mut rows = Vec::new();
            for row in budget.iter(operand.text.lines()) {
                let row = row.ok()?;
                if rows.len() == MAX_RECIPE_LINES {
                    return None;
                }
                rows.push(row);
            }
            if let Some(files) = self.compose_args(&rows, budget)
                && resolved.replace(files).is_some()
            {
                return None;
            }
        }
        budget.checkpoint().ok()?;
        resolved
    }

    fn compose_args(&self, rows: &[&str], budget: &ScanBudget<'_>) -> Option<Vec<String>> {
        let (definition, body) = rows.split_first()?;
        let definition = definition.strip_prefix("$compose = @(")?;
        let end = if definition.ends_with(')') {
            0
        } else {
            let mut end = None;
            for entry in budget.iter(body.iter().enumerate()) {
                let (index, row) = entry.ok()?;
                if row.ends_with(')') {
                    end = Some(index + 1);
                    break;
                }
            }
            end?
        };
        let mut pieces = vec![definition];
        pieces.extend_from_slice(body.get(..end)?);
        let invocation = body.get(end..)?;
        let commands = match invocation {
            [
                "docker @compose build web",
                "docker @compose run --rm migrate",
                rest @ ..,
            ]
            | ["docker @compose build web", rest @ ..] => rest,
            rest => rest,
        };
        if commands != ["docker @compose up -d --wait"] {
            return None;
        }
        let joined = pieces.join("\n");
        let mut words = Vec::new();
        for word in budget.iter(joined.strip_suffix(')')?.split(',')) {
            if words.len() == 11 {
                return None;
            }
            let word = word.ok()?.trim().strip_prefix('\'')?.strip_suffix('\'')?;
            if word.contains('\'') {
                return None;
            }
            words.push(word);
        }
        let mut args = words.strip_prefix(&["compose"])?;
        if let ["--env-file", path, rest @ ..] = args {
            if !portable(path) {
                return None;
            }
            args = rest;
        }
        let (pairs, remainder) = args.as_chunks::<2>();
        if !remainder.is_empty() || !(1..=4).contains(&pairs.len()) {
            return None;
        }
        let mut files = Vec::new();
        let mut distinct = std::collections::BTreeSet::new();
        for pair in budget.iter(pairs) {
            let &[flag, path] = pair.ok()?;
            if flag != "-f" || !portable(path) || !path.ends_with(".yaml") || !distinct.insert(path)
            {
                return None;
            }
            files.push(path.to_owned());
        }
        (basename(files.last()?) == self.identity).then_some(files)
    }
}

fn normalize_include(parent: &str, include: &str) -> Option<String> {
    let mut parts: Vec<_> = parent.split('/').collect();
    for component in include.split('/') {
        if component == ".." {
            parts.pop()?;
        } else if portable(component) {
            parts.push(component);
        } else {
            return None;
        }
    }
    let path = parts.join("/");
    (portable(&path) && basename(&path) == "KnowledgeSettings.cs").then_some(path)
}

fn publish_project(dockerfile: &str, budget: &ScanBudget<'_>) -> Option<String> {
    let mut project = None;
    for row in budget.iter(dockerfile.lines()) {
        let Some(args) = row.ok()?.trim().strip_prefix("RUN [") else {
            continue;
        };
        let args: Vec<String> = serde_json::from_str(&format!("[{args}")).ok()?;
        let [dotnet, publish, path, output, directory] = args.as_slice() else {
            continue;
        };
        if dotnet == "dotnet"
            && publish == "publish"
            && output == "-o"
            && directory == "/publish"
            && (!portable(path) || project.replace(path.clone()).is_some())
        {
            return None;
        }
    }
    project
}

fn build_project(
    returned: &[Observation],
    dockerfile: Option<&str>,
    budget: &ScanBudget<'_>,
) -> Option<String> {
    budget.charge_matches(returned.len()).ok()?;
    let mut observed = returned.iter().filter_map(|item| {
        let (parent, name) = item.path.rsplit_once('/')?;
        (portable(parent) && matches!(name, PROGRAM | APPSETTINGS))
            .then(|| format!("{parent}/{}.csproj", basename(parent)))
    });
    let project = observed
        .next()
        .or_else(|| publish_project(dockerfile?, budget))?;
    observed.all(|path| path == project).then_some(project)
}

/// Snapshot the SDK project's implicit source set. An unbounded or redirected tree does
/// not support the loader proof. Only metadata is inspected here; all source reads use Evidence.
fn project_sources(
    reader: &Files<'_>,
    parent: &str,
    budget: &ScanBudget<'_>,
) -> Option<BTreeMap<String, ObjectIdentity>> {
    const MAX_ENTRIES: usize = 256;
    let mut pending = vec![parent.to_owned()];
    let mut found = BTreeMap::new();
    let mut entries = 0;
    while let Some(directory) = pending.pop() {
        budget.charge_matches(1).ok()?;
        let relative = Path::new(&directory);
        let identity = reader.0.directory_identity(relative)?;
        let output = std::fs::read_dir(reader.0.root().join(relative)).ok()?;
        for entry in budget.iter(output) {
            entries += 1;
            if entries > MAX_ENTRIES {
                return None;
            }
            let entry = entry.ok()?.ok()?;
            let name = entry.file_name().into_string().ok()?;
            let path = format!("{directory}/{name}");
            let kind = entry.file_type().ok()?;
            if !portable(&path) || kind.is_symlink() {
                return None;
            }
            if kind.is_dir() {
                pending.push(path);
            } else if basename(&path).to_ascii_lowercase().ends_with(".cs") {
                if !kind.is_file() {
                    return None;
                }
                found.insert(path, identity);
            }
        }
        if reader.0.directory_identity(relative)? != identity {
            return None;
        }
    }
    Some(found)
}

/// The exact loader needs these bindings. A mention in any other compiled source can
/// introduce a competing declaration, alias or extension. Refuse unsupported identifier
/// spellings and conditional source rather than trying to resolve the program.
fn could_shadow_loader(text: &str, budget: &ScanBudget<'_>) -> Option<bool> {
    const BINDINGS: &[&str] = &[
        "WebApplication",
        "WebApplicationBuilder",
        "KnowledgeRegistration",
        "KnowledgeSettings",
        "AddApprovedKnowledge",
        "AddOptions",
        "AddKeyPerFile",
        "BindConfiguration",
    ];
    for row in budget.iter(text.lines()) {
        if row.ok()?.trim_start().starts_with('#') {
            return Some(true);
        }
    }
    let layout = structural_spans(text.as_bytes(), TextFormat::CSharp, budget).ok()?;
    for span in budget.iter(layout.live) {
        let code = span.ok()?.text;
        if !code.is_ascii() || code.contains('\\') {
            return Some(true);
        }
        for name in budget.iter(
            code.split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
                .filter(|name| !name.is_empty()),
        ) {
            if BINDINGS.contains(&name.ok()?) {
                return Some(true);
            }
        }
    }
    Some(false)
}

/// The build context can carry ancestor MSBuild policy into the SDK's implicit source set.
/// Only the root props file already checked by the closed loader reader is supported.
fn inherited_props(root: &Path, project_parent: &str, budget: &ScanBudget<'_>) -> Option<bool> {
    let mut root_props = false;
    let project_dir = root.join(project_parent);
    for ancestor in budget.iter(project_dir.ancestors()) {
        let ancestor = ancestor.ok()?;
        for name in [BUILD_PROPS, "Directory.Build.targets"] {
            budget.charge_matches(1).ok()?;
            match std::fs::symlink_metadata(ancestor.join(name)) {
                Ok(metadata) if ancestor == root && name == BUILD_PROPS && metadata.is_file() => {
                    root_props = true;
                }
                Ok(_) => return None,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return None,
            }
        }
    }
    Some(root_props)
}

fn loader_sources(
    reader: &mut Files<'_>,
    project: &str,
    root_props: bool,
    budget: &ScanBudget<'_>,
) -> Option<(String, String, usize)> {
    let (parent, _) = project.rsplit_once('/')?;
    let manifest = reader.load(project).ok()??;
    let inherit = reader.load(BUILD_PROPS).ok()?;
    if root_props != inherit.is_some()
        || inherit
            .as_deref()
            .is_some_and(|text| text.trim() != PROPS_SHAPE)
    {
        return None;
    }
    let manifest = manifest
        .trim()
        .strip_prefix("<Project Sdk=\"Microsoft.NET.Sdk.Web\">")?;
    let explicit = "<PropertyGroup><TargetFramework>net10.0</TargetFramework></PropertyGroup>";
    let manifest = match manifest.strip_prefix(explicit) {
        Some(rest) => rest,
        None if inherit.is_some() => manifest,
        None => return None,
    };
    let include = manifest
        .strip_prefix("<ItemGroup><Compile Include=\"")?
        .strip_suffix("\" /></ItemGroup></Project>")?;
    let options = normalize_include(parent, include)?;
    let program = reader.load(&format!("{parent}/{PROGRAM}")).ok()??;
    let registration = reader
        .load(&format!("{parent}/Security/KnowledgeRegistration.cs"))
        .ok()??;
    let settings = reader.load(&options).ok()??;
    if program.replace("\r\n", "\n").trim() != PROGRAM_SHAPE
        || registration.replace("\r\n", "\n").trim() != REGISTRATION_SHAPE
        || settings.replace("\r\n", "\n").trim() != OPTIONS_SHAPE
    {
        return None;
    }
    let layout = structural_spans(settings.as_bytes(), TextFormat::CSharp, budget).ok()?;
    let mut line = None;
    for span in budget.iter(layout.live) {
        let span = span.ok()?;
        if span.text.trim() == "public bool AllowLocalHttp { get; set; }" {
            line = Some(span.line);
            break;
        }
    }
    let line = line?;
    Some((program, options, line))
}

pub(in crate::service_runtime::agent_hooks) struct Files<'a>(Evidence<'a>);

impl<'a> Files<'a> {
    fn with_token(root: &Path, token: StopToken<'a>) -> io::Result<Self> {
        Evidence::open(
            root,
            token,
            ReadLimits {
                files: MAX_PATHS,
                file_bytes: MAX_FILE_BYTES as u64,
                total_bytes: MAX_TOTAL_BYTES as u64,
            },
        )
        .map(Self)
    }

    pub(in crate::service_runtime::agent_hooks) fn load(
        &mut self,
        path: &str,
    ) -> std::result::Result<Option<String>, ()> {
        self.0.load(path).map_err(|_| ())
    }
}

fn matching_anchor(
    recipe: &Recipe,
    returned: &[Observation],
    documents: &[Document<'_>],
    budget: &ScanBudget<'_>,
) -> Option<bool> {
    for doc in budget.iter(documents) {
        let doc = doc.ok()?;
        if !recipe.matches_read(doc.path) {
            continue;
        }
        let mut observed = Vec::new();
        for item in budget.iter(returned) {
            let item = item.ok()?;
            if item.path == doc.path {
                observed.push(item.clone());
            }
        }
        let Some(seen) = generated::observed_lines_bounded(doc.text, &observed, budget) else {
            budget.checkpoint().ok()?;
            continue;
        };
        let matches = match basename(doc.path) {
            APPSETTINGS => {
                let layout =
                    structural_spans(doc.text.as_bytes(), TextFormat::Json, budget).ok()?;
                let mut setting = None;
                for value in budget.iter(layout.values) {
                    let value = value.ok()?;
                    let matches = match value.path.as_slice() {
                        [DataKey::Key(key)] => key.eq_ignore_ascii_case(super::KEY),
                        [DataKey::Key(section), DataKey::Key(key)] => {
                            section.eq_ignore_ascii_case("Knowledge")
                                && key.eq_ignore_ascii_case("AllowLocalHttp")
                        }
                        _ => false,
                    };
                    if matches && setting.replace(u32::try_from(value.line).ok()?).is_some() {
                        return None;
                    }
                }
                setting.is_some_and(|line| seen.contains(&line))
            }
            PROGRAM => {
                let layout =
                    structural_spans(doc.text.as_bytes(), TextFormat::CSharp, budget).ok()?;
                let mut found = false;
                for span in budget.iter(layout.live) {
                    let span = span.ok()?;
                    if seen.contains(&u32::try_from(span.line).ok()?)
                        && matches!(
                            span.text.trim(),
                            "var builder = WebApplication.CreateBuilder(args);"
                                | "builder.Configuration.AddKeyPerFile(secretsDirectory, optional: false);"
                        )
                    {
                        found = true;
                        break;
                    }
                }
                found
            }
            _ => super::compose::profile_line(*doc, "web", budget)
                .is_some_and(|line| seen.contains(&line)),
        };
        if matches {
            return Some(true);
        }
    }
    Some(false)
}

fn closed_image<'a>(
    reference: &'a str,
    project: &str,
    assembly: &str,
    dockerfile: Option<&str>,
) -> Option<ImageDefaults<'a>> {
    let expected = format!(
        "FROM mcr.microsoft.com/dotnet/sdk:10.0 AS build\nWORKDIR /source\nCOPY . .\nRUN [\"dotnet\", \"publish\", \"{project}\", \"-o\", \"/publish\"]\nFROM scratch\nCOPY --from=build /usr/share/dotnet/ /usr/share/dotnet/\nCOPY --from=build /publish/ /app/\nWORKDIR /app\nENTRYPOINT [\"/usr/share/dotnet/dotnet\", \"{assembly}\"]"
    );
    (dockerfile?.replace("\r\n", "\n").trim() == expected).then_some(ImageDefaults {
        reference,
        dotnet_entrypoint: true,
        empty_command: true,
        requires_root_dockerfile: true,
    })
}

struct Prepared {
    fact: super::super::render::VerifiedFact,
}

#[cfg(test)]
fn prepare(
    root: &Path,
    recipe: Recipe,
    returned: &[Observation],
    cancel: &AtomicBool,
) -> Option<Prepared> {
    let budget = ScanBudget::new(
        StopToken::new(cancel, None),
        ScanLimits {
            matches: SCAN_MATCHES,
            bytes: MAX_TOTAL_BYTES,
        },
    );
    prepare_bounded(root, recipe, returned, &budget)
}

fn prepare_bounded(
    root: &Path,
    recipe: Recipe,
    returned: &[Observation],
    budget: &ScanBudget<'_>,
) -> Option<Prepared> {
    let mut reader = Files::with_token(root, budget.token()).ok()?;
    let document = reader.load(&recipe.document()).ok()??;
    let paths = recipe.inputs(&document, budget)?;
    let dockerfile = reader.load(BUILD_FILE).ok()?;
    let project = build_project(returned, dockerfile.as_deref(), budget)?;
    let (parent, _) = project.rsplit_once('/')?;
    let root_props = inherited_props(reader.0.root(), parent, budget)?;
    let (program, options_path, property) =
        loader_sources(&mut reader, &project, root_props, budget)?;
    let project_files = project_sources(&reader, parent, budget)?;
    let registration = format!("{parent}/Security/KnowledgeRegistration.cs");
    let program_path = format!("{parent}/{PROGRAM}");
    for path in budget.iter(project_files.keys()) {
        let path = path.ok()?;
        if path != &program_path && path != &registration && path != &options_path {
            let source = reader.load(path).ok()??;
            if could_shadow_loader(&source, budget)? {
                return None;
            }
        }
    }
    let assembly = format!("{}.dll", basename(&project).strip_suffix(".csproj")?);
    let settings_path = format!("{parent}/{APPSETTINGS}");
    let appsettings = reader.load(&settings_path).ok()?;
    let compose_sources = paths
        .iter()
        .map(|path| reader.load(path).ok().flatten())
        .collect::<Option<Vec<_>>>()?;
    let compose = paths
        .iter()
        .zip(&compose_sources)
        .map(|(path, text)| Document { path, text })
        .collect::<Vec<_>>();
    let mut anchors = compose.clone();
    anchors.push(Document {
        path: &program_path,
        text: &program,
    });
    if let Some(text) = &appsettings {
        anchors.push(Document {
            path: &settings_path,
            text,
        });
    }
    if !matching_anchor(&recipe, returned, &anchors, budget)? {
        return None;
    }
    let image = (compose.first()?.path.split('/').count() == 2 && dockerfile.is_some())
        .then(|| {
            let mut layers = super::compose::Merged::default();
            for doc in budget.iter(&compose) {
                layers.merge(super::compose::read(*doc.ok()?, "web", budget).ok()?);
            }
            layers.image_reference().map(str::to_owned)
        })
        .flatten();
    let launch = Launch {
        service: "web",
        application: &assembly,
        files: &compose,
        image: image.as_deref().and_then(|reference| {
            closed_image(reference, &project, &assembly, dockerfile.as_deref())
        }),
        mounts: Presence::Unobserved,
        directory: None,
        user_secrets: Presence::RuledOut,
        app_named_json: Presence::Unobserved,
        host_fallback: Presence::Unobserved,
        environment_json: Input::Unobserved,
        appsettings: appsettings.as_deref().map_or(Input::Absent, |text| {
            Input::Observed(Document {
                path: &settings_path,
                text,
            })
        }),
        property_default: Location {
            path: &options_path,
            line: property,
        },
    };
    let result = resolve_bounded(&launch, budget);
    budget.checkpoint().ok()?;
    if matches!(
        result,
        Outcome::Conditional {
            configured: None,
            ..
        }
    ) {
        return None;
    }
    let text = result.guarded_text(recipe.label())?;
    if inherited_props(reader.0.root(), parent, budget)? != root_props
        || project_sources(&reader, parent, budget)? != project_files
    {
        return None;
    }
    let fact = text.finish(reader.0.verify_cited(root)?)?;
    Some(Prepared { fact })
}

fn admitted_recipe(
    settings: &AssistSettings,
    name: &str,
    returned: &[Observation],
) -> Option<Recipe> {
    if !settings.fact_configuration_overrides {
        return None;
    }
    let recipe = Recipe::new(name)?;
    returned
        .iter()
        .any(|item| recipe.matches_read(&item.path))
        .then_some(recipe)
}

pub(in crate::service_runtime::agent_hooks) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let (name, recipe, slot_id) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::ConfigurationLaunch, root)?;
        let TaskPayload::ConfigurationLaunch(name) = &slot.payload else {
            return None;
        };
        (
            name.clone(),
            admitted_recipe(cx.s, name, returned)?,
            slot.id,
        )
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let Ok(mut job) = Resolution::begin(
        &gate,
        format!("{:?}", cx.key),
        deadline,
        std::time::Duration::from_millis(100),
    ) else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let cutoff = job.deadline();
    let root_path = Path::new(root).to_owned();
    let returned = returned.to_vec();
    let Ok(Some(prepared)) = job
        .blocking(
            ScanLimits {
                matches: SCAN_MATCHES,
                bytes: MAX_TOTAL_BYTES,
            },
            move |budget| prepare_bounded(&root_path, recipe, &returned, budget),
        )
        .await
    else {
        return Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    };
    let digest = framed_digest(
        b"configuration-override/1",
        &[
            index.as_bytes(),
            prepared.fact.root().as_os_str().as_encoded_bytes(),
            name.as_bytes(),
            prepared.fact.text().as_bytes(),
        ],
    );
    let fact = format!("configuration:{digest}");
    let reply = admit_after_read(cx, &fact, prepared.fact, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::ConfigurationLaunch, root)
            .is_some_and(|slot| slot.id == slot_id)
    });
    Some(Ok(if reply.reason == HookReason::Late {
        HookReply::nothing(HookReason::NothingToAdd)
    } else {
        reply
    }))
}

#[cfg(test)]
mod tests;
