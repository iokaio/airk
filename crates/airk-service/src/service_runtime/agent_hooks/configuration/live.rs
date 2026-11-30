// SPDX-License-Identifier: Apache-2.0
//! Bind C3 to the live, read-only askthefiles worktree. Recipe and loader
//! recognition are intentionally narrower than Compose or C# evaluation.

use super::{
    Document, ImageDefaults, Input, Launch, Location, MAX_FILE_BYTES, MAX_PATHS, MAX_TOTAL_BYTES,
    Outcome, Presence, json_location, json_setting, resolve,
};
use crate::service_runtime::agent_hooks::{
    Context, HookReason, HookReply, admit_after_read,
    budget::{Resolution, ScanBudget, ScanLimits, StopToken},
    evidence::{Evidence, ReadLimits},
    generated,
};
use airk_core::agent_assist::{
    hook::Observation,
    session::{TaskKind, TaskPayload},
    settings::AssistSettings,
};
use airk_core::identity::framed_digest;
use sha2::{Digest, Sha256};
use std::io;
use std::path::Path;
use std::sync::atomic::AtomicBool;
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

pub(in crate::service_runtime::agent_hooks) struct Files<'a>(Evidence<'a>);

impl<'a> Files<'a> {
    pub(in crate::service_runtime::agent_hooks) fn open(
        root: &Path,
        cancel: &'a AtomicBool,
    ) -> io::Result<Self> {
        Self::with_token(root, StopToken::new(cancel, None))
    }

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

    pub(in crate::service_runtime::agent_hooks) fn verified_worktree(
        &self,
        root: &Path,
    ) -> Option<std::path::PathBuf> {
        self.0
            .verify_cited(root)
            .map(|verified| verified.root().to_owned())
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
            matches: MAX_PATHS,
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
    let document = reader.load(recipe.document()).ok()??.replace("\r\n", "\n");
    let paths = recipe.inputs(&document)?;

    let loader = budget
        .iter(&LOADER)
        .map(|result| {
            let (path, _, _) = result.ok()?;
            let source = reader.load(path).ok()??;
            budget.charge_bytes(source.len()).ok()?;
            Some(source)
        })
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
    let text = result.guarded_text(recipe.label())?;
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
        let &TaskPayload::ConfigurationLaunch(name) = slot.payload else {
            return None;
        };
        (name, admitted_recipe(cx.s, name, returned)?, slot.id)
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
                matches: MAX_PATHS,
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
