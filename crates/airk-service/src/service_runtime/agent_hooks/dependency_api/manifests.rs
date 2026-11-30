// SPDX-License-Identifier: Apache-2.0
//! Select a Cargo dependency edge without consulting the registry or running Cargo.

use airk_core::agent_assist::secret_marker;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use toml::Spanned;

pub(super) fn atom(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_+-.".contains(&c))
        && value.bytes().filter(u8::is_ascii_digit).count() <= 8
        && !secret_marker(value)
}

fn line(text: &str, byte: usize) -> u32 {
    // All spans come from TOML input bounded to 256 KiB.
    text.as_bytes()[..byte]
        .iter()
        .filter(|&&b| b == b'\n')
        .count() as u32
        + 1
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum Version {
    Local(String),
    Workspace { workspace: bool },
}

#[derive(Deserialize)]
pub(super) struct Package {
    pub(super) name: String,
    version: Version,
    workspace: Option<String>,
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum Spec {
    Requirement(String),
    Table(Detail),
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Detail {
    version: Option<String>,
    package: Option<String>,
    workspace: Option<bool>,
    optional: Option<bool>,
    #[serde(alias = "default_features")]
    default_features: Option<bool>,
    #[serde(default)]
    features: Vec<String>,
}

impl Spec {
    fn detail(&self) -> Detail {
        match self {
            Self::Requirement(version) => Detail {
                version: Some(version.clone()),
                ..Detail::default()
            },
            Self::Table(detail) => detail.clone(),
        }
    }
}

type Entries = BTreeMap<String, Spanned<Spec>>;

#[derive(Default, Deserialize)]
struct WorkspacePackage {
    version: Option<String>,
}

#[derive(Default, Deserialize)]
pub(super) struct Workspace {
    #[serde(default)]
    members: Vec<String>,
    #[serde(default)]
    exclude: Vec<String>,
    #[serde(default)]
    dependencies: Entries,
    #[serde(default)]
    package: WorkspacePackage,
}

fn member_pattern(pattern: &str, path: &str) -> bool {
    let pattern = pattern
        .strip_prefix("./")
        .unwrap_or(pattern)
        .trim_end_matches('/');
    if pattern == path {
        return true;
    }
    let Some((prefix, suffix)) = pattern.split_once('*') else {
        return false;
    };
    !suffix.contains('*')
        && path
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(suffix))
            .is_some_and(|wildcard| !wildcard.is_empty() && !wildcard.contains('/'))
}

impl Workspace {
    pub(super) fn includes(&self, path: &str) -> bool {
        let bounded = self.members.len() + self.exclude.len() <= 128
            && self.members.iter().chain(&self.exclude).all(|pattern| {
                pattern.len() <= 180
                    && !pattern.contains(['?', '[', ']', '{', '}', '\\'])
                    && pattern.bytes().filter(|&byte| byte == b'*').count() <= 1
            });
        bounded
            && self
                .members
                .iter()
                .any(|pattern| member_pattern(pattern, path))
            && !self
                .exclude
                .iter()
                .any(|pattern| member_pattern(pattern, path))
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Target {
    #[serde(default)]
    dependencies: Entries,
    #[serde(default, alias = "dev_dependencies")]
    dev_dependencies: Entries,
    #[serde(default, alias = "build_dependencies")]
    build_dependencies: Entries,
}

impl Target {
    fn overrides(&self, key: &str) -> bool {
        self.dev_dependencies.contains_key(key) || self.build_dependencies.contains_key(key)
    }

    fn contains(&self, key: &str) -> bool {
        self.dependencies.contains_key(key) || self.overrides(key)
    }
}

#[derive(Deserialize)]
pub(super) struct Manifest {
    pub(super) package: Option<Package>,
    pub(super) workspace: Option<Workspace>,
    #[serde(default)]
    dependencies: Entries,
    #[serde(default, rename = "dev-dependencies", alias = "dev_dependencies")]
    dev_dependencies: Entries,
    #[serde(default, rename = "build-dependencies", alias = "build_dependencies")]
    build_dependencies: Entries,
    #[serde(default)]
    target: BTreeMap<String, Target>,
}

impl Manifest {
    pub(super) fn version<'a>(&'a self, workspace: Option<&'a Workspace>) -> Option<&'a str> {
        match &self.package.as_ref()?.version {
            Version::Local(version) => Some(version),
            Version::Workspace { workspace: true } => workspace?.package.version.as_deref(),
            Version::Workspace { workspace: false } => None,
        }
    }

    pub(super) fn declares_workspace(&self, consumer: &str, root: &str) -> bool {
        let Some(relative) = self.package.as_ref().and_then(|p| p.workspace.as_deref()) else {
            return true;
        };
        // Only the rooted, ancestor workspace slice. Dot and dot-dot never
        // become file path components passed to the grounded reader.
        let mut parts = consumer
            .split('/')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        for component in relative.split('/') {
            match component {
                "." => (),
                ".." => {
                    if parts.pop().is_none() {
                        return false;
                    }
                }
                _ => return false,
            }
        }
        parts.join("/") == root
    }

    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        self.dependencies.keys().map(String::as_str)
    }

    pub(super) fn entry(
        &self,
        text: &str,
        alias: &str,
        workspace: Option<(&Workspace, &str)>,
    ) -> Option<Entry> {
        let item = self.dependencies.get(alias)?;
        if !atom(alias)
            || self.dev_dependencies.contains_key(alias)
            || self.build_dependencies.contains_key(alias)
            || self.target.values().any(|target| target.contains(alias))
        {
            return None;
        }
        let local = item.get_ref().detail();
        let (base, workspace_line) = match local.workspace {
            Some(true) => {
                if local.version.is_some()
                    || local.package.is_some()
                    || local.default_features.is_some()
                {
                    return None;
                }
                let (workspace, source) = workspace?;
                let item = workspace.dependencies.get(alias)?;
                let inherited = item.get_ref().detail();
                if inherited.workspace.is_some() || inherited.optional.is_some() {
                    return None;
                }
                (inherited, Some(line(source, item.span().start)))
            }
            Some(false) => return None,
            None => (local.clone(), None),
        };
        if local.optional.unwrap_or(false) || base.optional.unwrap_or(false) {
            return None;
        }
        let name = base.package.unwrap_or_else(|| alias.to_owned());
        let requirement = base.version?;
        // The closed parser also rejects URLs, arbitrary strings and unsupported syntax.
        requirements(&requirement)?;
        if !atom(&name) {
            return None;
        }
        let features = base
            .features
            .into_iter()
            .chain(local.features)
            .collect::<BTreeSet<_>>();
        if features.len() > 16 || !features.iter().all(|value| atom(value)) {
            return None;
        }
        Some(Entry {
            alias: alias.into(),
            name,
            requirement,
            features,
            defaults: base.default_features.unwrap_or(true),
            local_line: line(text, item.span().start),
            workspace_line,
        })
    }
}

pub(super) struct Entry {
    pub(super) alias: String,
    pub(super) name: String,
    pub(super) requirement: String,
    pub(super) features: BTreeSet<String>,
    pub(super) defaults: bool,
    pub(super) local_line: u32,
    pub(super) workspace_line: Option<u32>,
}

impl Entry {
    pub(super) fn matches(&self, version: &str) -> bool {
        let Some((version, 3)) = numeric(version) else {
            return false;
        };
        requirements(&self.requirement)
            .is_some_and(|requirements| requirements.into_iter().all(|term| term.matches(version)))
    }
}

fn numeric(text: &str) -> Option<([u64; 3], usize)> {
    let (mut parts, mut count) = ([0; 3], 0);
    for word in text.split('.') {
        if word.is_empty()
            || word.len() > 9
            || !word.bytes().all(|b| b.is_ascii_digit())
            || word.len() > 1 && word.starts_with('0')
        {
            return None;
        }
        *parts.get_mut(count)? = word.parse().ok()?;
        count += 1;
    }
    Some((parts, count))
}

struct Term {
    op: &'static str,
    base: [u64; 3],
    count: usize,
}

impl Term {
    fn matches(self, version: [u64; 3]) -> bool {
        match self.op {
            "*" => version[..self.count] == self.base[..self.count],
            "=" => version[..self.count] == self.base[..self.count],
            ">" => version[..self.count] > self.base[..self.count],
            ">=" => version[..self.count] >= self.base[..self.count],
            "<" => version[..self.count] < self.base[..self.count],
            "<=" => version[..self.count] <= self.base[..self.count],
            "~" => {
                version >= self.base
                    && version[..self.count.clamp(1, 2)] == self.base[..self.count.clamp(1, 2)]
            }
            _ => {
                let head = self.base[..self.count]
                    .iter()
                    .position(|&n| n != 0)
                    .map_or(self.count, |index| index + 1);
                version >= self.base && version[..head] == self.base[..head]
            }
        }
    }
}

fn requirements(text: &str) -> Option<Vec<Term>> {
    if text.is_empty()
        || text.len() > 48
        || !text.bytes().all(|b| b"0123456789.,* =^~<>".contains(&b))
    {
        return None;
    }
    let mut terms = Vec::new();
    for term in text.split(',').map(str::trim) {
        if terms.len() == 4 {
            return None;
        }
        let (op, raw) = [">=", "<=", ">", "<", "=", "~", "^"]
            .into_iter()
            .find_map(|op| term.strip_prefix(op).map(|raw| (op, raw.trim())))
            .unwrap_or(("", term));
        let (op, base, count) = match (op, raw) {
            ("", "*") => ("*", [0; 3], 0),
            ("", raw) if raw.ends_with(".*") => {
                let (v, count) = numeric(raw.strip_suffix(".*")?)?;
                if count > 2 {
                    return None;
                }
                ("*", v, count)
            }
            (op, raw) => {
                let (v, count) = numeric(raw)?;
                (op, v, count)
            }
        };
        terms.push(Term { op, base, count });
    }
    Some(terms)
}

#[derive(Deserialize)]
struct Locked {
    name: String,
    version: Spanned<String>,
    source: Option<String>,
    #[serde(default)]
    dependencies: Vec<String>,
}

#[derive(Deserialize)]
struct Lock {
    version: u32,
    package: Vec<Locked>,
}

fn points_to(edge: &str, package: &Locked) -> bool {
    let mut fields = edge.splitn(3, ' ');
    fields.next() == Some(package.name.as_str())
        && fields
            .next()
            .is_none_or(|version| version == package.version.get_ref())
        && fields.next().is_none_or(|source| {
            source
                .strip_prefix('(')
                .and_then(|value| value.strip_suffix(')'))
                .is_some_and(|source| Some(source) == package.source.as_deref())
        })
}

pub(super) struct Resolution {
    pub(super) version: String,
    pub(super) line: u32,
    pub(super) others: Vec<(String, u32)>,
}

pub(super) struct LockFile<'a> {
    text: &'a str,
    lock: Lock,
}

impl<'a> LockFile<'a> {
    pub(super) fn parse(text: &'a str) -> Option<Self> {
        let lock: Lock = toml::from_str(text).ok()?;
        (matches!(lock.version, 3 | 4) && lock.package.len() <= 2048).then_some(Self { text, lock })
    }

    pub(super) fn locked_version(
        &self,
        member: &str,
        member_version: &str,
        entry: &Entry,
    ) -> Option<Resolution> {
        let mut consumers = self.lock.package.iter().filter(|p| {
            p.name == member && p.version.get_ref() == member_version && p.source.is_none()
        });
        let consumer = consumers.next()?;
        if consumers.next().is_some() {
            return None;
        }
        let all = self
            .lock
            .package
            .iter()
            .filter(|p| p.name == entry.name)
            .collect::<Vec<_>>();
        if all.len() > 8 || all.len() > 1 && consumer.dependencies.contains(&entry.name) {
            return None;
        }
        let mut choices = all.iter().copied().filter(|p| {
            entry.matches(p.version.get_ref())
                && consumer.dependencies.iter().any(|edge| points_to(edge, p))
        });
        let package = choices.next()?;
        if choices.next().is_some() {
            return None;
        }
        let others = all
            .into_iter()
            .filter(|other| {
                other.version.get_ref() != package.version.get_ref()
                    && matches!(numeric(other.version.get_ref()), Some((_, 3)))
            })
            .map(|other| {
                (
                    other.version.get_ref().clone(),
                    line(self.text, other.version.span().start),
                )
            })
            .collect();
        Some(Resolution {
            version: package.version.get_ref().clone(),
            line: line(self.text, package.version.span().start),
            others,
        })
    }
}
