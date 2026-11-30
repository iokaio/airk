// SPDX-License-Identifier: Apache-2.0
//! Bind C3 to the live, read-only askthefiles worktree. Recipe and loader
//! recognition are intentionally narrower than Compose or C# evaluation.

use super::{
    Document, ImageDefaults, Input, Launch, Location, MAX_FILE_BYTES, MAX_PATHS, MAX_TOTAL_BYTES,
    Outcome, Presence, json_location, json_setting, resolve,
};
use crate::service_runtime::agent_hooks::{
    Context, HookReason, HookReply, admit_after_read, generated,
};
use airk_core::agent_assist::{hook::Observation, settings::AssistSettings};
use airk_core::identity::framed_digest;
use airk_process::directory::{ObjectIdentity, OpenedDirectory, identity};
use sha2::{Digest, Sha256};
use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;
use tokio::time::Instant;

const PROGRAM: &str = "src/AskTheFiles.Web/Program.cs";
const APPSETTINGS: &str = "src/AskTheFiles.Web/appsettings.json";
const OPTIONS: &str = "src/AskTheFiles.Infrastructure/Knowledge/KnowledgeSettings.cs";
const ASSEMBLY: &str = "AskTheFiles.Web.dll";
const KNOWLEDGE_DOC: &str = "docs/deployment/knowledge.md";
const PRIVATE_DOC: &str = "docs/deployment/repeatable-delivery.md";
const KNOWLEDGE_OVERLAY: &str = "deploy/compose.knowledge.yaml";
const PRIVATE_PROFILE: &str = "deploy/compose.private.yaml";
const LOCAL_FILES: [&str; 4] = [
    "deploy/compose.yaml",
    "deploy/compose.accounts.yaml",
    "deploy/compose.integration.yaml",
    KNOWLEDGE_OVERLAY,
];

// The audited loader and binding at f8081f521930a5d311896fdd574561d9190cf1d7.
// Hashes are of public git blobs with CRLF normalized. The exact smaller
// declarations are an independently recognizable minimal form of that loader.
const LOADER: [(&str, &str, &str); 5] = [
    (
        "Directory.Build.props",
        "244a68f5f7545aa1d4ff06363ef6e1826ef2249be415d015ed5ead9ed5576848",
        "<Project><PropertyGroup><TargetFramework>net10.0</TargetFramework><ImplicitUsings>enable</ImplicitUsings></PropertyGroup></Project>",
    ),
    (
        "src/AskTheFiles.Web/AskTheFiles.Web.csproj",
        "db5c717a3af51a3e65b5bffc4fa6170af3f5b39be9b98a690825bbcd3076a8ea",
        "<Project Sdk=\"Microsoft.NET.Sdk.Web\"><ItemGroup><Compile Include=\"../AskTheFiles.Infrastructure/Knowledge/KnowledgeSettings.cs\" /></ItemGroup></Project>",
    ),
    (
        PROGRAM,
        "e6ef06d47dcbf51d301916fccd46ffb3fb1e61b658bc905382a44783e08a1cd4",
        "var builder = WebApplication.CreateBuilder(args);\nif (builder.Configuration[\"SecretsDirectory\"] is { Length: > 0 } secretsDirectory)\n    builder.Configuration.AddKeyPerFile(secretsDirectory, optional: false);\nbuilder.AddApprovedKnowledge();\nbuilder.Build().Run();",
    ),
    (
        "src/AskTheFiles.Web/Security/KnowledgeRegistration.cs",
        "f0d8699d8f1879e940f1150e9a84b9df3914ff67f8b9a773bc4befaadda002b0",
        "public static class KnowledgeRegistration\n{\n    public static void AddApprovedKnowledge(this WebApplicationBuilder builder) =>\n        builder.Services.AddOptions<KnowledgeSettings>().BindConfiguration(\"Knowledge\");\n}",
    ),
    (
        OPTIONS,
        "f12519dcf6097a7ca50d90828fe190bd33bf6d78b9e1f66de833bdffc7ddf86e",
        "public sealed class KnowledgeSettings\n{\n    public bool AllowLocalHttp { get; set; }\n}",
    ),
];

// A local build with a scratch final stage and a literal entrypoint gives a
// closed image ENV and argv witness. The public fixture's inherited aspnet
// base does not meet this rule. No image is inspected or fetched.
const CLOSED_DOCKERFILE: &str = "FROM mcr.microsoft.com/dotnet/sdk:10.0 AS build\nWORKDIR /source\nCOPY . .\nRUN [\"dotnet\", \"publish\", \"src/AskTheFiles.Web/AskTheFiles.Web.csproj\", \"-o\", \"/publish\"]\nFROM scratch\nCOPY --from=build /usr/share/dotnet/ /usr/share/dotnet/\nCOPY --from=build /publish/ /app/\nWORKDIR /app\nENTRYPOINT [\"/usr/share/dotnet/dotnet\", \"AskTheFiles.Web.dll\"]";

#[derive(Clone, Copy)]
enum Recipe {
    Knowledge,
    Private,
}

impl Recipe {
    fn new(identity: &str) -> Option<Self> {
        match identity {
            "compose.knowledge.yaml" => Some(Self::Knowledge),
            "compose.private.yaml" => Some(Self::Private),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Knowledge => "knowledge",
            Self::Private => "private",
        }
    }

    fn profile(self) -> &'static str {
        match self {
            Self::Knowledge => KNOWLEDGE_OVERLAY,
            Self::Private => PRIVATE_PROFILE,
        }
    }

    fn document(self) -> &'static str {
        match self {
            Self::Knowledge => KNOWLEDGE_DOC,
            Self::Private => PRIVATE_DOC,
        }
    }

    fn inputs(self, text: &str) -> Option<Vec<&'static str>> {
        match self {
            Self::Knowledge => knowledge_recipe(text),
            Self::Private => {
                let identifies_private = text.lines().any(|line| {
                    line.starts_with(
                        "2. Copy [compose.private.yaml](../../deploy/compose.private.yaml),",
                    ) && line.contains("operator-controlled directory")
                        && line.ends_with("Never combine this profile with development overlays.")
                });
                identifies_private.then(|| vec![PRIVATE_PROFILE])
            }
        }
    }

    fn matches_read(self, path: &str) -> bool {
        matches!(path, PROGRAM | APPSETTINGS) || path == self.profile()
    }
}

fn knowledge_recipe(text: &str) -> Option<Vec<&'static str>> {
    let mut blocks = text
        .split("\n```powershell\n")
        .skip(1)
        .filter_map(|block| block.split_once("\n```").map(|(code, _)| code))
        .filter(|code| {
            code.lines()
                .any(|line| line == "docker @compose up -d --wait")
        });
    let block = blocks.next()?;
    if blocks.next().is_some() {
        return None;
    }
    let (setup, definition) = block.split_once("\n$compose = @(")?;
    if setup.trim() != "./scripts/Initialize-LocalAccounts.ps1" {
        return None;
    }
    let (array, invocation) = definition.split_once(")\n")?;
    let (through_build, after_build) = invocation.split_once('\n')?;
    let after_build = after_build
        .strip_prefix("docker @compose run --rm migrate\n")
        .unwrap_or(after_build);
    if through_build != "docker @compose build web"
        || !after_build.starts_with("docker @compose up -d --wait")
    {
        return None;
    }
    let mut launches = invocation
        .lines()
        .filter(|line| line.starts_with("docker @compose up "));
    if launches.next() != Some("docker @compose up -d --wait")
        || launches.next().is_some()
        || invocation
            .lines()
            .filter(|line| *line == "docker @compose build web")
            .count()
            != 1
        || block
            .lines()
            .filter(|line| line.starts_with("$compose"))
            .count()
            != 1
    {
        return None;
    }
    let tokens = array
        .split(',')
        .map(|word| {
            let word = word.trim().strip_prefix('\'')?.strip_suffix('\'')?;
            (!word.contains('\'')).then_some(word)
        })
        .collect::<Option<Vec<_>>>()?;
    let files = tokens.strip_prefix(&[
        "compose",
        "--env-file",
        "artifacts/local-accounts/compose.env",
    ])?;
    let (chunks, remainder) = files.as_chunks::<2>();
    if !remainder.is_empty() || chunks.len() != LOCAL_FILES.len() {
        return None;
    }
    let ordered = chunks
        .iter()
        .map(|pair| {
            (pair[0] == "-f").then_some(())?;
            LOCAL_FILES.into_iter().find(|path| *path == pair[1])
        })
        .collect::<Option<Vec<_>>>()?;
    let mut distinct = ordered.clone();
    distinct.sort_unstable();
    distinct.dedup();
    (distinct.len() == LOCAL_FILES.len()
        && ordered.first() == Some(&LOCAL_FILES[0])
        && ordered.last() == Some(&KNOWLEDGE_OVERLAY))
    .then_some(ordered)
}

#[derive(PartialEq, Eq)]
struct Stamp {
    identity: ObjectIdentity,
    size: u64,
    modified: SystemTime,
}

impl Stamp {
    fn of(file: &File) -> io::Result<Self> {
        let metadata = file.metadata()?;
        Ok(Self {
            identity: identity(file)?,
            size: metadata.len(),
            modified: metadata.modified()?,
        })
    }
}

pub(in crate::service_runtime::agent_hooks) struct Files<'a> {
    root: OpenedDirectory,
    cancel: &'a AtomicBool,
    bytes: u64,
    stamped: Vec<(String, Option<Stamp>)>,
}

impl<'a> Files<'a> {
    pub(in crate::service_runtime::agent_hooks) fn open(
        root: &Path,
        cancel: &'a AtomicBool,
    ) -> io::Result<Self> {
        Ok(Self {
            root: OpenedDirectory::open(root)?,
            cancel,
            bytes: 0,
            stamped: Vec::new(),
        })
    }

    // Opening from an owned directory handle refuses redirected leaves.
    // Index-supplied paths must meet the same relative-path rules as recipes.
    fn file(&self, path: &str) -> io::Result<File> {
        if path.len() > 512
            || path.contains(['\\', ':', '\x60'])
            || path.chars().any(char::is_control)
            || path.split('/').any(|part| matches!(part, "" | "." | ".."))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (parent, leaf) = path.rsplit_once('/').unwrap_or(("", path));
        if let Some((first, rest)) = parent.split_once('/') {
            let mut directory = self.root.open_child(OsStr::new(first))?;
            for part in rest.split('/') {
                directory = directory.open_child(OsStr::new(part))?;
            }
            directory.open_file(OsStr::new(leaf))
        } else if !parent.is_empty() {
            self.root
                .open_child(OsStr::new(parent))?
                .open_file(OsStr::new(leaf))
        } else {
            self.root.open_file(OsStr::new(leaf))
        }
    }

    pub(in crate::service_runtime::agent_hooks) fn load(
        &mut self,
        path: &str,
    ) -> std::result::Result<Option<String>, ()> {
        if self.cancel.load(Ordering::Relaxed) || self.stamped.len() >= MAX_PATHS {
            return Err(());
        }
        let file = match self.file(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.stamped.push((path.to_owned(), None));
                return Ok(None);
            }
            Err(_) => return Err(()),
        };
        let before = Stamp::of(&file).map_err(|_| ())?;
        let bound =
            (MAX_FILE_BYTES as u64).min((MAX_TOTAL_BYTES as u64).saturating_sub(self.bytes));
        if before.size > bound {
            return Err(());
        }
        let (read, bytes) = generated::read_bounded(&file, bound);
        self.bytes += read;
        if Stamp::of(&file).ok().as_ref() != Some(&before) {
            return Err(());
        }
        self.stamped.push((path.to_owned(), Some(before)));
        Ok(Some(String::from_utf8(bytes.ok_or(())?).map_err(|_| ())?))
    }

    pub(in crate::service_runtime::agent_hooks) fn verified_worktree(
        &self,
        root: &Path,
    ) -> Option<std::path::PathBuf> {
        if !self.current() {
            return None;
        }
        let worktree = std::fs::canonicalize(root).ok()?;
        (OpenedDirectory::open(&worktree).ok()?.identity().ok()? == self.root.identity().ok()?)
            .then_some(worktree)
    }

    fn current(&self) -> bool {
        self.stamped.iter().all(|(path, stamp)| {
            if self.cancel.load(Ordering::Relaxed) {
                return false;
            }
            match self.file(path) {
                Ok(file) => Stamp::of(&file).ok().as_ref() == stamp.as_ref() && stamp.is_some(),
                Err(error) => error.kind() == io::ErrorKind::NotFound && stamp.is_none(),
            }
        })
    }
}

fn matching_anchor(recipe: Recipe, returned: &[Observation], documents: &[Document<'_>]) -> bool {
    documents.iter().any(|doc| {
        if !recipe.matches_read(doc.path) {
            return false;
        }
        let observed = returned.iter().filter(|item| item.path == doc.path).cloned().collect::<Vec<_>>();
        let Some(seen) = generated::observed_lines(doc.text, &observed) else {
            return false;
        };
        if doc.path == APPSETTINGS {
            return serde_json::from_str(doc.text).ok()
                .and_then(|root| json_setting(&root).ok().flatten())
                .is_some_and(|value| seen.contains(&(json_location(*doc, value).line as u32)));
        }
        doc.text.lines().enumerate().any(|(i, line)| {
            seen.contains(&((i + 1) as u32)) && if doc.path == PROGRAM {
                line.trim() == "var builder = WebApplication.CreateBuilder(args);"
                    || line.trim() == "builder.Configuration.AddKeyPerFile(secretsDirectory, optional: false);"
            } else {
                line.trim() == "web:" || line.contains("Knowledge__AllowLocalHttp")
            }
        })
    })
}

fn closed_image(recipe: Recipe, dockerfile: Option<&str>) -> Option<ImageDefaults<'static>> {
    (matches!(recipe, Recipe::Knowledge)
        && dockerfile.is_some_and(|text| text.replace("\r\n", "\n").trim() == CLOSED_DOCKERFILE))
    .then_some(ImageDefaults {
        reference: "askthefiles:local",
        dotnet_entrypoint: true,
        empty_command: true,
        requires_root_dockerfile: true,
    })
}

struct Prepared {
    worktree: std::path::PathBuf,
    text: String,
}

fn prepare(
    root: &Path,
    recipe: Recipe,
    returned: &[Observation],
    cancel: &AtomicBool,
) -> Option<Prepared> {
    let mut reader = Files::open(root, cancel).ok()?;
    let document = reader.load(recipe.document()).ok()??.replace("\r\n", "\n");
    let paths = recipe.inputs(&document)?;

    let loader = LOADER
        .iter()
        .map(|(path, _, _)| reader.load(path).ok().flatten())
        .collect::<Option<Vec<_>>>()?;
    let (mut pinned, mut minimal) = (true, true);
    for ((_, digest, shape), source) in LOADER.iter().zip(&loader) {
        let normalized = source.replace("\r\n", "\n");
        pinned &= format!("{:x}", Sha256::digest(normalized.as_bytes())) == *digest;
        minimal &= normalized.trim() == *shape;
    }
    if !pinned && !minimal {
        return None;
    }
    let property = loader[4]
        .lines()
        .position(|line| line.trim() == "public bool AllowLocalHttp { get; set; }")?
        + 1;
    let appsettings = reader.load(APPSETTINGS).ok()?;
    let compose_sources = paths
        .iter()
        .map(|path| reader.load(path).ok().flatten())
        .collect::<Option<Vec<_>>>()?;
    let compose = paths
        .into_iter()
        .zip(&compose_sources)
        .map(|(path, text)| Document { path, text })
        .collect::<Vec<_>>();
    let mut anchors = compose.clone();
    anchors.push(Document {
        path: PROGRAM,
        text: &loader[2],
    });
    if let Some(text) = &appsettings {
        anchors.push(Document {
            path: APPSETTINGS,
            text,
        });
    }
    if !matching_anchor(recipe, returned, &anchors) {
        return None;
    }
    let dockerfile = if matches!(recipe, Recipe::Knowledge) {
        reader.load("Dockerfile").ok()?
    } else {
        None
    };
    let launch = Launch {
        service: "web",
        application: ASSEMBLY,
        files: &compose,
        image: closed_image(recipe, dockerfile.as_deref()),
        mounts: Presence::Unobserved,
        directory: None,
        user_secrets: if minimal {
            Presence::RuledOut
        } else {
            Presence::Unobserved
        },
        app_named_json: Presence::Unobserved,
        host_fallback: Presence::Unobserved,
        environment_json: Input::Unobserved,
        appsettings: appsettings.as_deref().map_or(Input::Absent, |text| {
            Input::Observed(Document {
                path: APPSETTINGS,
                text,
            })
        }),
        property_default: Location {
            path: OPTIONS,
            line: property,
        },
    };
    let result = resolve(&launch);
    if matches!(
        result,
        Outcome::Conditional {
            configured: None,
            ..
        }
    ) {
        return None;
    }
    Some(Prepared {
        worktree: reader.verified_worktree(root)?,
        text: result.render(recipe.label()),
    })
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
    let (name, recipe) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let name = hooks.sessions.configuration_launch(cx.key, root)?;
        (name, admitted_recipe(cx.s, name, returned)?)
    };
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    if Instant::now() >= deadline {
        return Some(Ok(HookReply::nothing(HookReason::Late)));
    }
    let root_path = Path::new(root).to_owned();
    let returned = returned.to_vec();
    let prepared = match generated::run(&gate, format!("{:?}", cx.key), deadline, move |cancel| {
        prepare(&root_path, recipe, &returned, cancel)
    })
    .await
    {
        generated::Run::Done(Some(prepared)) => prepared,
        generated::Run::Late => return Some(Ok(HookReply::nothing(HookReason::Late))),
        _ => return Some(Ok(HookReply::nothing(HookReason::NothingToAdd))),
    };
    let digest = framed_digest(
        b"configuration-override/1",
        &[
            index.as_bytes(),
            prepared.worktree.as_os_str().as_encoded_bytes(),
            name.as_bytes(),
            prepared.text.as_bytes(),
        ],
    );
    let fact = format!("configuration:{digest}");
    Some(Ok(admit_after_read(
        cx,
        &fact,
        prepared.text,
        deadline,
        |sessions| sessions.configuration_launch(cx.key, root) == Some(name),
    )))
}

#[cfg(test)]
mod tests;
