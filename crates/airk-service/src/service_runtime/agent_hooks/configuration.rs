// SPDX-License-Identifier: Apache-2.0
//! C3 for the allowlisted Knowledge:AllowLocalHttp boolean in a recognized .NET 10
//! WebApplication.CreateBuilder(args) loader that appends a required key-per-file
//! provider when the lower stack supplies a nonempty SecretsDirectory.
//! .NET 10.0.0 rules:
//! https://github.com/dotnet/runtime/blob/v10.0.0/src/libraries/Microsoft.Extensions.Hosting/src/HostingHostBuilderExtensions.cs#L217-L254
//! https://github.com/dotnet/aspnetcore/blob/v10.0.0/src/DefaultBuilder/src/WebApplicationBuilder.cs#L30-L42
//! https://learn.microsoft.com/en-us/aspnet/core/fundamentals/configuration/?view=aspnetcore-10.0#configuration-keys-and-values
//! Compose mapping overrides and argv replacement:
//! https://docs.docker.com/reference/compose-file/merge/
//!
//! The Compose reader accepts space-indented block mappings, a named service,
//! environment mappings or block KEY=value lists, and command/entrypoint block
//! or single-line flow argv lists. Scalars are plain, single-quoted or JSON-style
//! double-quoted on one line. Blank lines and comments are allowed. Unrelated
//! branches are skipped by indentation. Duplicate keys, case-variant setting
//! collisions, tabs, inconsistent indentation, anchors, aliases, merge keys,
//! tags, flow mappings, folded/multiline scalars, relevant interpolation,
//! env_file, include/extends and unknown service fields block verification.
//! Unverified mounts, build or image defaults, and nonliteral argv block
//! verification too. The JSON reader expects a strict JSON object. Caller
//! evidence identifies the launch, loader, source locations and observed absences.

mod compose;
mod live;
pub(super) use compose::environment_locations;
pub(super) use live::after_read;
#[cfg(test)]
mod tests;

use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;
use std::collections::BTreeSet;
use std::fmt;

const KEY: &str = "Knowledge:AllowLocalHttp";
const SELECTOR: &str = "SecretsDirectory";
const MAX_PATHS: usize = 16;
const MAX_FILE_BYTES: usize = 128 * 1024;
const MAX_TOTAL_BYTES: usize = 512 * 1024;

/// Paths in evidence are repository-relative locations supplied by the caller.
#[derive(Clone, Copy)]
struct Document<'a> {
    path: &'a str,
    text: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Location<'a> {
    path: &'a str,
    line: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Provider {
    KeyPerFile,
    Arguments,
    Environment,
    EnvironmentJson,
    AppSettings,
    PropertyDefault,
}

impl Provider {
    const NAMES: &'static [&'static str] = &[
        Self::KeyPerFile.name(),
        Self::Arguments.name(),
        Self::Environment.name(),
        Self::EnvironmentJson.name(),
        Self::AppSettings.name(),
        Self::PropertyDefault.name(),
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::KeyPerFile => "key-per-file",
            Self::Arguments => "application arguments",
            Self::Environment => "Compose environment",
            Self::EnvironmentJson => "environment-specific appsettings",
            Self::AppSettings => "appsettings",
            Self::PropertyDefault => "C# property default",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Assignment<'a> {
    provider: Provider,
    at: Location<'a>,
    value: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Blocker {
    PathLimit,
    FileLimit,
    TotalLimit,
    SourceLocation,
    ComposeStructure,
    Indentation,
    DuplicateKey,
    YamlExtension,
    FlowMapping,
    MultilineScalar,
    Interpolation,
    EnvFile,
    ExternalCompose,
    UnsupportedServiceField,
    MissingService,
    Mounts,
    ImageDefaults,
    Build,
    Arguments,
    InvalidValue,
    Json,
    EnvironmentJson,
    AppSettings,
    UserSecrets,
    AppNamedJson,
    HostFallback,
    KeyPerFile,
}

impl Blocker {
    fn name(self) -> &'static str {
        match self {
            Self::PathLimit => "source path limit",
            Self::FileLimit => "per-file byte limit",
            Self::TotalLimit => "total byte limit",
            Self::SourceLocation => "unverified source location",
            Self::ComposeStructure => "unsupported Compose structure",
            Self::Indentation => "tabs or inconsistent indentation",
            Self::DuplicateKey => "duplicate configuration key",
            Self::YamlExtension => "YAML anchor, alias, merge key or tag",
            Self::FlowMapping => "YAML flow mapping",
            Self::MultilineScalar => "multiline or folded YAML scalar",
            Self::Interpolation => "Compose interpolation or environment pass-through",
            Self::EnvFile => "Compose env_file",
            Self::ExternalCompose => "Compose include or extends",
            Self::UnsupportedServiceField => "unsupported Compose service field",
            Self::MissingService => "missing named Compose service",
            Self::Mounts => "unobserved Compose mounts",
            Self::ImageDefaults => "unobserved image or base-image defaults",
            Self::Build => "unobserved Compose build inputs",
            Self::Arguments => "unobserved or unsupported application arguments",
            Self::InvalidValue => "unsupported configuration value",
            Self::Json => "unsupported appsettings JSON",
            Self::EnvironmentJson => "unobserved environment-specific appsettings",
            Self::AppSettings => "unobserved appsettings",
            Self::UserSecrets => "unobserved user secrets",
            Self::AppNamedJson => "unobserved application-specific JSON",
            Self::HostFallback => "unobserved prefixed host configuration",
            Self::KeyPerFile => "unobserved required key-per-file source",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome<'a> {
    VerifiedWinner(Assignment<'a>),
    VerifiedProfile(Assignment<'a>),
    Conditional {
        configured: Option<Assignment<'a>>,
        blockers: BTreeSet<Blocker>,
    },
}

impl Outcome<'_> {
    #[cfg(test)]
    fn render(&self, launch: &str) -> String {
        self.guarded_text(launch)
            .map(super::render::FactText::preview)
            .unwrap_or_default()
    }

    fn guarded_text(&self, launch: &str) -> Option<super::render::FactText> {
        use super::render::{
            CitationStyle, FactText, LineAnchor, TokenKind, render_citation, render_token,
        };

        fn cite(text: &mut FactText, assignment: &Assignment<'_>) -> Option<()> {
            text.push(&render_token(
                TokenKind::Role(Provider::NAMES),
                assignment.provider.name(),
            )?)?;
            text.literal(" at ")?;
            text.push(&render_citation(
                assignment.at.path,
                Some(LineAnchor {
                    first: assignment.at.line as u64,
                    through: None,
                    outside: false,
                }),
                CitationStyle::Plain,
            )?)
        }

        let mut text = FactText::new(4096);
        let launch = render_token(TokenKind::Identifier, launch)?;
        let value = |value| render_token(TokenKind::Value, if value { "true" } else { "false" });
        match self {
            Self::VerifiedWinner(assignment) | Self::VerifiedProfile(assignment) => {
                text.literal("For the documented ")?;
                text.push(&launch)?;
                text.literal(" launch, ")?;
                text.literal(KEY)?;
                text.literal(" takes effect as ")?;
                text.push(&value(assignment.value)?)?;
                text.literal(" from ")?;
                cite(&mut text, assignment)?;
                text.literal(if matches!(self, Self::VerifiedProfile(_)) {
                    ". Edit the profile environment assignment there."
                } else {
                    ". Edit that assignment."
                })?;
            }
            Self::Conditional {
                configured,
                blockers,
            } => {
                if let Some(assignment) = configured {
                    text.literal("For the ")?;
                    text.push(&launch)?;
                    text.literal(" launch, the observed ")?;
                    cite(&mut text, assignment)?;
                    text.literal(" sets ")?;
                    text.literal(KEY)?;
                    text.literal(" to ")?;
                    text.push(&value(assignment.value)?)?;
                    text.literal(
                        ". That value applies if the unresolved sources supply no override (",
                    )?;
                } else {
                    text.literal("The configured value of ")?;
                    text.literal(KEY)?;
                    text.literal(" is unresolved (")?;
                }
                for (index, blocker) in blockers.iter().enumerate() {
                    if index != 0 {
                        text.literal(", ")?;
                    }
                    text.literal(blocker.name())?;
                }
                text.literal(").")?;
            }
        }
        Some(text)
    }
}

#[derive(Clone, Copy)]
enum Input<T> {
    Absent,
    Observed(T),
    Unobserved,
}

#[derive(Clone, Copy)]
enum Presence {
    RuledOut,
    Unobserved,
}

impl Presence {
    fn evidence<T>(self, blocker: Blocker) -> Evidence<T> {
        match self {
            Self::RuledOut => Evidence::Absent,
            Self::Unobserved => Evidence::Unknown(blocker),
        }
    }
}

/// Observed defaults must describe the actual image/build of the named launch.
/// This slice accepts proof of absence for image ENV, and a known dotnet
/// entrypoint with no inherited application arguments.
struct ImageDefaults<'a> {
    reference: &'a str,
    dotnet_entrypoint: bool,
    empty_command: bool,
    requires_root_dockerfile: bool,
}

struct Directory<'a> {
    /// Exact configured directory name, bound to a verified launch mount by the caller.
    selector: &'a str,
    /// Absent means the directory is readable and its setting file was ruled out.
    setting_file: Input<Document<'a>>,
}

struct Launch<'a> {
    service: &'a str,
    application: &'a str,
    files: &'a [Document<'a>],
    image: Option<ImageDefaults<'a>>,
    /// A complete mount witness can rule out any unobserved influence on these inputs.
    mounts: Presence,
    directory: Option<Directory<'a>>,
    user_secrets: Presence,
    app_named_json: Presence,
    host_fallback: Presence,
    environment_json: Input<Document<'a>>,
    appsettings: Input<Document<'a>>,
    property_default: Location<'a>,
}

#[derive(Default)]
enum Evidence<T> {
    #[default]
    Absent,
    Value(T),
    Unknown(Blocker),
}

#[derive(Default)]
struct Layer<'a> {
    setting: Evidence<Assignment<'a>>,
    selector: Evidence<String>,
}

impl<'a> Layer<'a> {
    fn set(&mut self, key: &str, value: &str, provider: Provider, at: Location<'a>) {
        if key.eq_ignore_ascii_case(KEY) {
            self.setting = assignment(value, provider, at);
        } else if key.eq_ignore_ascii_case(SELECTOR) {
            self.selector = Evidence::Value(value.to_owned());
        }
    }
}

fn assignment<'a>(value: &str, provider: Provider, at: Location<'a>) -> Evidence<Assignment<'a>> {
    let value = value.trim();
    let yes = value.eq_ignore_ascii_case("true");
    if yes || value.eq_ignore_ascii_case("false") {
        Evidence::Value(Assignment {
            provider,
            at,
            value: yes,
        })
    } else {
        Evidence::Unknown(Blocker::InvalidValue)
    }
}

fn first<T>(
    sources: impl IntoIterator<Item = Evidence<T>>,
    blockers: &mut BTreeSet<Blocker>,
) -> Option<T> {
    for source in sources {
        match source {
            Evidence::Value(value) => return Some(value),
            Evidence::Unknown(blocker) => {
                blockers.insert(blocker);
            }
            Evidence::Absent => (),
        }
    }
    None
}

#[derive(Default)]
struct Budget {
    paths: usize,
    bytes: usize,
}

fn safe_path(path: &str) -> bool {
    path.len() <= 4096
        && path.split('/').all(|part| {
            !matches!(part, "" | "." | "..")
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.- ".contains(&b))
        })
}

impl Budget {
    fn path(&mut self, path: &str) -> Result<(), Blocker> {
        if self.paths == MAX_PATHS {
            return Err(Blocker::PathLimit);
        }
        self.paths += 1;
        if !safe_path(path) {
            return Err(Blocker::SourceLocation);
        }
        Ok(())
    }

    fn read(&mut self, doc: Document<'_>) -> Result<(), Blocker> {
        self.path(doc.path)?;
        if doc.text.len() > MAX_FILE_BYTES {
            return Err(Blocker::FileLimit);
        }
        if self.bytes + doc.text.len() > MAX_TOTAL_BYTES {
            return Err(Blocker::TotalLimit);
        }
        self.bytes += doc.text.len();
        Ok(())
    }
}

/// Preserve duplicates and exact value line positions without copying excerpts.
struct Object<'a>(Vec<(String, &'a RawValue)>);

impl<'de: 'a, 'a> Deserialize<'de> for Object<'a> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Entries;
        impl<'de> Visitor<'de> for Entries {
            type Value = Object<'de>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a configuration object")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(Object(entries))
            }
        }
        let Object(entries) = deserializer.deserialize_map(Entries)?;
        Ok(Object(entries))
    }
}

impl<'a> Object<'a> {
    fn unique(&self, key: &str) -> Result<Option<&'a RawValue>, Blocker> {
        let mut matches = self
            .0
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(key));
        let value = matches.next().map(|(_, value)| *value);
        if matches.next().is_some() {
            return Err(Blocker::DuplicateKey);
        }
        Ok(value)
    }
}

fn json_location<'a>(doc: Document<'a>, value: &RawValue) -> Location<'a> {
    // RawValue borrows an exact substring of the supplied document.
    let offset = value.get().as_ptr() as usize - doc.text.as_ptr() as usize;
    Location {
        path: doc.path,
        line: doc.text.as_bytes()[..offset]
            .iter()
            .filter(|&&b| b == b'\n')
            .count()
            + 1,
    }
}

fn json_setting<'a>(root: &Object<'a>) -> Result<Option<&'a RawValue>, Blocker> {
    let flat = root.unique(KEY)?;
    let nested = match root.unique("Knowledge")? {
        Some(section) if section.get().starts_with('{') => {
            let section: Object<'_> =
                serde_json::from_str(section.get()).map_err(|_| Blocker::Json)?;
            section.unique("AllowLocalHttp")?
        }
        _ => None,
    };
    if flat.is_some() && nested.is_some() {
        return Err(Blocker::DuplicateKey);
    }
    Ok(flat.or(nested))
}

fn json_layer<'a>(
    source: Input<Document<'a>>,
    provider: Provider,
    missing: Blocker,
    budget: &mut Budget,
    blockers: &mut BTreeSet<Blocker>,
) -> Layer<'a> {
    let doc = match source {
        Input::Absent => return Layer::default(),
        Input::Unobserved => return unknown_layer(missing),
        Input::Observed(doc) => doc,
    };
    if let Err(blocker) = budget.read(doc) {
        blockers.insert(blocker);
        return unknown_layer(blocker);
    }
    let Ok(root) = serde_json::from_str::<Object<'_>>(doc.text) else {
        blockers.insert(Blocker::Json);
        return unknown_layer(Blocker::Json);
    };
    let setting = match json_setting(&root) {
        Ok(Some(raw)) => {
            let value = serde_json::from_str::<String>(raw.get()).ok();
            assignment(
                value.as_deref().unwrap_or(raw.get()),
                provider,
                json_location(doc, raw),
            )
        }
        Ok(None) => Evidence::Absent,
        Err(blocker) => Evidence::Unknown(blocker),
    };
    let selector = match root.unique(SELECTOR) {
        Ok(Some(raw)) => match serde_json::from_str::<Option<String>>(raw.get()) {
            Ok(value) => Evidence::Value(value.unwrap_or_default()),
            Err(_) => Evidence::Unknown(Blocker::InvalidValue),
        },
        Ok(None) => Evidence::Absent,
        Err(blocker) => Evidence::Unknown(blocker),
    };
    Layer { setting, selector }
}

fn unknown_layer(blocker: Blocker) -> Layer<'static> {
    Layer {
        setting: Evidence::Unknown(blocker),
        selector: Evidence::Unknown(blocker),
    }
}

fn key_per_file<'a>(
    selector: Option<&str>,
    directory: Option<&Directory<'a>>,
    budget: &mut Budget,
) -> Evidence<Assignment<'a>> {
    let Some(selector) = selector.filter(|value| !value.is_empty()) else {
        return Evidence::Absent;
    };
    let Some(directory) = directory.filter(|directory| directory.selector == selector) else {
        return Evidence::Unknown(Blocker::KeyPerFile);
    };
    match directory.setting_file {
        Input::Absent => Evidence::Absent,
        Input::Unobserved => Evidence::Unknown(Blocker::KeyPerFile),
        Input::Observed(doc)
            if !doc
                .path
                .rsplit('/')
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case("Knowledge__AllowLocalHttp")) =>
        {
            Evidence::Unknown(Blocker::KeyPerFile)
        }
        Input::Observed(doc) => match budget.read(doc) {
            Ok(()) => assignment(
                doc.text,
                Provider::KeyPerFile,
                Location {
                    path: doc.path,
                    line: 1,
                },
            ),
            Err(blocker) => Evidence::Unknown(blocker),
        },
    }
}

#[cfg(test)]
fn resolve<'a>(launch: &Launch<'a>) -> Outcome<'a> {
    use super::budget::{ScanBudget, ScanLimits, StopToken};
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let scan = ScanBudget::new(
        StopToken::new(&cancel, None),
        ScanLimits {
            matches: 16 * 1024,
            bytes: MAX_TOTAL_BYTES,
        },
    );
    resolve_bounded(launch, &scan)
}

fn resolve_bounded<'a>(launch: &Launch<'a>, scan: &super::budget::ScanBudget<'_>) -> Outcome<'a> {
    let mut budget = Budget::default();
    let mut blockers = BTreeSet::new();
    let mut composed = compose::Merged::default();
    for doc in launch.files {
        if let Err(blocker) = budget.read(*doc) {
            blockers.insert(blocker);
            if matches!(blocker, Blocker::PathLimit | Blocker::TotalLimit) {
                break;
            }
            continue;
        }
        match compose::read(*doc, launch.service, scan) {
            Ok(layer) => composed.merge(layer),
            Err(blocker) => {
                blockers.insert(blocker);
            }
        }
    }
    let (args, env) = composed.layers(launch, &mut blockers);
    let profile = match env.setting {
        Evidence::Value(assignment) => Some(assignment),
        _ => None,
    };
    let environment_json = json_layer(
        launch.environment_json,
        Provider::EnvironmentJson,
        Blocker::EnvironmentJson,
        &mut budget,
        &mut blockers,
    );
    let appsettings = json_layer(
        launch.appsettings,
        Provider::AppSettings,
        Blocker::AppSettings,
        &mut budget,
        &mut blockers,
    );
    let selector = first(
        [
            args.selector,
            env.selector,
            launch.user_secrets.evidence(Blocker::UserSecrets),
            launch.app_named_json.evidence(Blocker::AppNamedJson),
            environment_json.selector,
            appsettings.selector,
            launch.host_fallback.evidence(Blocker::HostFallback),
        ],
        &mut blockers,
    );
    let built_in = match budget.path(launch.property_default.path) {
        Ok(()) if launch.property_default.line > 0 => Evidence::Value(Assignment {
            provider: Provider::PropertyDefault,
            at: launch.property_default,
            value: false,
        }),
        result => {
            let blocker = result.err().unwrap_or(Blocker::SourceLocation);
            blockers.insert(blocker);
            Evidence::Unknown(blocker)
        }
    };
    let key_file = key_per_file(selector.as_deref(), launch.directory.as_ref(), &mut budget);
    if let Evidence::Unknown(
        blocker @ (Blocker::PathLimit | Blocker::FileLimit | Blocker::TotalLimit),
    ) = key_file
    {
        blockers.insert(blocker);
    }
    let candidate = first(
        [
            key_file,
            args.setting,
            env.setting,
            launch.user_secrets.evidence(Blocker::UserSecrets),
            launch.app_named_json.evidence(Blocker::AppNamedJson),
            environment_json.setting,
            appsettings.setting,
            launch.host_fallback.evidence(Blocker::HostFallback),
            built_in,
        ],
        &mut blockers,
    );
    match candidate {
        Some(value) if blockers.is_empty() && value.provider == Provider::Environment => {
            Outcome::VerifiedProfile(value)
        }
        Some(value) if blockers.is_empty() => Outcome::VerifiedWinner(value),
        _ => Outcome::Conditional {
            configured: profile.or(candidate),
            blockers,
        },
    }
}
