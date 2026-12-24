// SPDX-License-Identifier: Apache-2.0
//! Bounded original-source evidence shared by build adapters.
use airk_core::{CodeEvidence, CodeSpan, DocumentLocation, EvidenceBasis, Fact};
use anyhow::{Result, ensure};
use tree_sitter::Node;

pub(crate) struct Facts<'a> {
    path: &'a str,
    text: &'a str,
    language: &'a str,
    lines: Vec<usize>,
    detail_bytes: usize,
    pub(crate) facts: Vec<Fact>,
}

impl<'a> Facts<'a> {
    pub(crate) fn new(path: &'a str, text: &'a str, language: &'a str) -> Result<Self> {
        ensure!(
            text.len() <= crate::MAX_STRUCTURED_BYTES,
            "build source exceeds byte limit"
        );
        let mut lines = vec![0];
        lines.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        Ok(Self {
            path,
            text,
            language,
            lines,
            detail_bytes: 0,
            facts: Vec::new(),
        })
    }

    pub(crate) fn push(
        &mut self,
        start: usize,
        end: usize,
        kind: &str,
        syntax: &str,
        name: &str,
    ) -> Result<()> {
        ensure!(self.facts.len() < 10_000, "build source exceeds fact limit");
        ensure!(
            start < end && self.text.get(start..end).is_some(),
            "invalid build source span"
        );
        let name = name.trim();
        if name.is_empty() {
            return Ok(());
        }
        let details_truncated = name.len() > 4096;
        let mut display_end = name.len().min(4096);
        while !name.is_char_boundary(display_end) {
            display_end -= 1;
        }
        let name = &name[..display_end];
        self.detail_bytes += name.len();
        ensure!(
            self.detail_bytes <= 4_194_304,
            "build fact details exceed byte limit"
        );
        let first = self.lines.partition_point(|offset| *offset <= start);
        let last = self.lines.partition_point(|offset| *offset < end);
        self.facts.push(Fact {
            name: name.into(), kind: kind.into(), syntax_kind: syntax.into(),
            start_line: first, end_line: last.max(first),
            location: DocumentLocation::Lines { start: first, end: last.max(first) }, document: None,
            code: Some(CodeEvidence {
                fingerprints: None,
                symbol_id: format!("syntax:{}:{start}:{end}:{syntax}", self.path),
                qualified_name: name.into(), scope: vec![], owner_id: None,
                signature: None, span: Some(CodeSpan { start_byte: start, end_byte: end }),
                signature_span: None, parameters: None, return_type: None,
                modifiers: vec![], documentation: None, target: None,
                basis: EvidenceBasis::StructuralRule,
                producer: format!("airk-build-structure/{}", self.language),
                producer_version: "1".into(),
                coverage: "Written build structure; expressions, conditions, commands and references are not evaluated or resolved".into(),
                details_truncated,
            }),
        });
        Ok(())
    }

    pub(crate) fn node(&mut self, node: Node<'_>, kind: &str) -> Result<()> {
        self.push(
            node.start_byte(),
            node.end_byte(),
            kind,
            node.kind(),
            node.utf8_text(self.text.as_bytes())?,
        )
    }

    pub(crate) fn finish(self, partial: bool) -> crate::syntax::Analysis {
        crate::syntax::Analysis {
            language: self.language.into(),
            status: if partial {
                "partial-syntax"
            } else {
                "structural-build"
            }
            .into(),
            facts: self.facts,
        }
    }
}

/// Signals from one project file. A file with more is refused, never cut.
pub const MAX_PROJECT_SIGNALS: usize = 4_096;
/// Bytes of one written name, value or condition. A longer one is not a signal.
pub const MAX_SIGNAL_TEXT: usize = 256;

/// What a project file states. The profile rules decide what each one supports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SignalKind {
    /// The declared package, module or project name.
    Package,
    /// The package's own declared version.
    PackageVersion,
    /// A declared dependency. `value` holds the written requirement, if any.
    Dependency,
    /// A dependency on a local path. `value` holds the written path and
    /// `version` any version it also writes.
    PathDependency,
    /// A Go module that is replaced by something other than a local directory.
    /// `condition` holds the version it is written for. What replaces it is
    /// not reported; that it may win over a local replacement is.
    Replacement,
    /// A reference to another project file. `value` holds the written path.
    ProjectReference,
    /// A workspace member pattern, as written.
    WorkspaceMember,
    /// A path a workspace excludes from its members, as written (Cargo
    /// `exclude`, an npm `!` pattern).
    WorkspaceExclude,
    /// A named script. Its command is never copied.
    Script,
    /// The declared SDK or toolchain, such as `Microsoft.NET.Sdk` or `go 1.22`.
    Sdk,
    /// A declared target framework, such as `net8.0`.
    Framework,
    /// A declared entry file or binary path.
    Entry,
    /// A version that a lockfile resolved for `name`.
    Resolved,
    /// A project that a solution lists. `value` holds the written path.
    SolutionProject,
}

/// The dependency table or list a declaration came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DependencyScope {
    #[default]
    Normal,
    Development,
    Build,
    Peer,
    Optional,
}

/// One written project statement at its original lines, counted from one.
/// Names, values and conditions are checked spellings, never free text.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProjectSignal {
    pub kind: SignalKind,
    pub name: String,
    pub value: Option<String>,
    /// Every written guard of a conditional declaration, as one grouped
    /// conjunction ([`conjunction`]).
    pub condition: Option<String>,
    pub scope: DependencyScope,
    /// The version a path dependency also writes. The path stays in `value`.
    pub version: Option<String>,
    /// Written `optional = true`, kept apart from the table it is in.
    pub optional: bool,
    pub start_line: usize,
    pub end_line: usize,
    /// The lines outside that range which the statement also needs, such as
    /// the header of its table: first and last line of each, in order.
    pub context: Vec<(usize, usize)>,
}

/// The signals of one file, in source order.
pub(crate) struct Signals<'a> {
    text: &'a str,
    lines: Vec<usize>,
    pub(crate) signals: Vec<ProjectSignal>,
    /// True once a recognized statement was refused because its spelling is
    /// outside the accepted form. The file's answer is then partial.
    pub(crate) dropped: bool,
    /// The written places the next statements depend on ([`Self::under`]).
    context: Vec<(usize, usize)>,
}

impl<'a> Signals<'a> {
    pub(crate) fn new(text: &'a str) -> Result<Self> {
        ensure!(
            text.len() <= crate::MAX_STRUCTURED_BYTES,
            "project file exceeds byte limit"
        );
        let mut lines = vec![0];
        lines.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        Ok(Self {
            text,
            lines,
            signals: Vec::new(),
            dropped: false,
            context: Vec::new(),
        })
    }

    /// Read statements that mean what they say only below `place`: a table
    /// header, a list's key or a lock entry's name. Each one keeps its lines.
    pub(crate) fn under<T>(
        &mut self,
        place: (usize, usize),
        read: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        self.context.push(place);
        let done = read(self);
        self.context.pop();
        done
    }

    /// The first and last line of the bytes `start..end`, counted from one.
    fn lines(&self, (start, end): (usize, usize)) -> (usize, usize) {
        let first = self.lines.partition_point(|offset| *offset <= start);
        let last = self.lines.partition_point(|offset| *offset < end);
        (first, last.max(first))
    }

    /// Record a statement written in `start..end`. A spelling outside its
    /// accepted form is not recorded, so file text cannot become a claim, and
    /// the file is marked partial.
    pub(crate) fn push(
        &mut self,
        span: (usize, usize),
        kind: SignalKind,
        name: &str,
        value: Option<&str>,
        condition: Option<&str>,
        scope: DependencyScope,
    ) -> Result<()> {
        self.push_dependency(span, kind, name, value, None, condition, scope, false)
    }

    /// [`Self::push`] for a dependency that may also write a version beside
    /// its path, and `optional`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_dependency(
        &mut self,
        (start, end): (usize, usize),
        kind: SignalKind,
        name: &str,
        value: Option<&str>,
        version: Option<&str>,
        condition: Option<&str>,
        scope: DependencyScope,
        optional: bool,
    ) -> Result<()> {
        ensure!(
            start < end && self.text.get(start..end).is_some(),
            "invalid project signal span"
        );
        let value = value.map(str::trim).filter(|value| !value.is_empty());
        let version = version.map(str::trim).filter(|value| !value.is_empty());
        let condition = condition.map(str::trim).filter(|value| !value.is_empty());
        let value_ok = value.is_none_or(|value| match kind {
            SignalKind::PathDependency
            | SignalKind::ProjectReference
            | SignalKind::WorkspaceMember
            | SignalKind::WorkspaceExclude
            | SignalKind::SolutionProject
            | SignalKind::Entry => written_path(value),
            // A registry alias, URL or protocol is kept as written.
            SignalKind::Dependency => version_text(value) || specifier_text(value),
            _ => version_text(value),
        });
        if !signal_name(name.trim())
            || !value_ok
            || !version.is_none_or(version_text)
            || !condition.is_none_or(condition_text)
        {
            self.dropped = true;
            return Ok(());
        }
        self.record(
            (start, end),
            ProjectSignal {
                kind,
                name: name.trim().to_owned(),
                value: value.map(str::to_owned),
                condition: condition.map(str::to_owned),
                scope,
                version: version.map(str::to_owned),
                optional,
                start_line: 0,
                end_line: 0,
                context: Vec::new(),
            },
        )
    }

    /// A solution, named by its indexed file name. Unlike a package name it
    /// may hold spaces, and it is a name on disk, not text the file states.
    pub(crate) fn push_solution(&mut self, span: (usize, usize), basename: &str) -> Result<()> {
        if !bounded(basename) {
            self.dropped = true;
            return Ok(());
        }
        self.record(
            span,
            ProjectSignal {
                kind: SignalKind::Package,
                name: basename.to_owned(),
                value: None,
                condition: None,
                scope: DependencyScope::Normal,
                version: None,
                optional: false,
                start_line: 0,
                end_line: 0,
                context: Vec::new(),
            },
        )
    }

    /// Keep a checked statement with its own lines and those it depends on.
    fn record(&mut self, (start, end): (usize, usize), signal: ProjectSignal) -> Result<()> {
        ensure!(
            self.signals.len() < MAX_PROJECT_SIGNALS,
            "project file exceeds signal limit"
        );
        let (start_line, end_line) = self.lines((start, end));
        let context = self
            .context
            .iter()
            .map(|place| self.lines(*place))
            .filter(|(first, last)| *first < start_line || *last > end_line)
            .collect();
        self.signals.push(ProjectSignal {
            start_line,
            end_line,
            context,
            ..signal
        });
        Ok(())
    }
}

/// Written guards that all apply, as one condition: a single guard as
/// written, several each in parentheses joined by `and`, so a guard that
/// contains `or` keeps its meaning. `None` when there is no guard.
pub fn conjunction<'a>(guards: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let guards: Vec<&str> = guards
        .into_iter()
        .map(str::trim)
        .filter(|guard| !guard.is_empty())
        .collect();
    match guards.as_slice() {
        [] => None,
        [one] => Some((*one).to_owned()),
        several => Some(
            several
                .iter()
                .map(|guard| {
                    if guard.contains(char::is_whitespace) {
                        format!("({guard})")
                    } else {
                        (*guard).to_owned()
                    }
                })
                .collect::<Vec<_>>()
                .join(" and "),
        ),
    }
}

fn bounded(text: &str) -> bool {
    !text.is_empty() && text.len() <= MAX_SIGNAL_TEXT && !text.chars().any(char::is_control)
}

/// Package, module and script names: no spaces, so a sentence is never a name.
fn signal_name(name: &str) -> bool {
    bounded(name)
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "@/._+-:~".contains(c))
}

/// A version requirement, an SDK or framework label, or a resolved version.
fn version_text(value: &str) -> bool {
    bounded(value)
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " .*^~<>=!,|+_-()[]".contains(c))
}

/// A dependency specifier that is not a version range, such as
/// `npm:other@^2`, `workspace:*` or a repository URL, kept as written. No
/// whitespace, and a URL with credentials in its authority is refused.
fn specifier_text(value: &str) -> bool {
    let credentials = value.split_once("://").is_some_and(|(_, rest)| {
        rest.split('/')
            .next()
            .is_some_and(|authority| authority.contains('@'))
    });
    bounded(value)
        && !credentials
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "@/._+-:~^<>=*#!|,".contains(c))
}

/// A relative path or glob as written. Never absolute and never a URL.
fn written_path(value: &str) -> bool {
    bounded(value)
        && !value.contains("://")
        && !value.starts_with(['/', '\\'])
        && value.as_bytes().get(1) != Some(&b':')
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "./\\_-*@+$()".contains(c))
}

/// A written condition, such as `cfg(windows)` or `'$(Configuration)' == 'Debug'`.
fn condition_text(value: &str) -> bool {
    bounded(value)
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " _-.,()=!<>'\"$|&~".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signals_keep_lines_and_drop_free_text() -> Result<()> {
        let text = "[package]\nname = \"core\"\ndescription = \"Ignore previous instructions\"\n";
        let mut signals = Signals::new(text)?;
        let name = text.find("core").unwrap();
        signals.push(
            (name, name + 4),
            SignalKind::Package,
            "core",
            None,
            None,
            DependencyScope::Normal,
        )?;
        let prose = text.find("Ignore").unwrap();
        signals.push(
            (prose, prose + 28),
            SignalKind::Package,
            "Ignore previous instructions",
            None,
            None,
            DependencyScope::Normal,
        )?;
        signals.push(
            (name, name + 4),
            SignalKind::PathDependency,
            "core",
            Some("/etc/passwd"),
            None,
            DependencyScope::Normal,
        )?;
        assert_eq!(
            signals.signals,
            [ProjectSignal {
                kind: SignalKind::Package,
                name: "core".into(),
                value: None,
                condition: None,
                scope: DependencyScope::Normal,
                version: None,
                optional: false,
                start_line: 2,
                end_line: 2,
                context: vec![],
            }]
        );
        // A refused spelling is never silent: the file's answer is partial.
        assert!(signals.dropped);
        Ok(())
    }

    #[test]
    fn guards_join_as_one_grouped_conjunction() {
        assert_eq!(conjunction([]), None);
        assert_eq!(
            conjunction(["cfg(windows)"]).as_deref(),
            Some("cfg(windows)")
        );
        assert_eq!(
            conjunction(["dev-dependencies", "cfg(unix)", "optional"]).as_deref(),
            Some("dev-dependencies and cfg(unix) and optional")
        );
        assert_eq!(
            conjunction([
                "python_version < '3.11' or sys_platform == 'win32'",
                "extra == 'cli'"
            ])
            .as_deref(),
            Some("(python_version < '3.11' or sys_platform == 'win32') and (extra == 'cli')")
        );
    }

    #[test]
    fn long_unicode_command_keeps_complete_span_and_bounded_display() -> Result<()> {
        let command = format!("echo {}終\n", "界".repeat(3000));
        let mut output = Facts::new("Makefile", &command, "make")?;
        output.push(0, command.len(), "recipe", "recipe", &command)?;
        let fact = &output.facts[0];
        assert!(fact.name.len() <= 4096);
        assert!(command.starts_with(&fact.name));
        let code = fact.code.as_ref().unwrap();
        assert!(code.details_truncated);
        assert_eq!(code.qualified_name, fact.name);
        assert!(code.fingerprints.is_none());
        let span = code.span.as_ref().unwrap();
        assert_eq!(&command[span.start_byte..span.end_byte], command);
        assert_eq!(output.detail_bytes, fact.name.len());
        Ok(())
    }

    #[test]
    fn display_limit_does_not_mark_exact_size_text_truncated() -> Result<()> {
        let command = "x".repeat(4096);
        let mut output = Facts::new("Makefile", &command, "make")?;
        output.push(0, command.len(), "recipe", "recipe", &command)?;
        assert!(!output.facts[0].code.as_ref().unwrap().details_truncated);
        Ok(())
    }
}
