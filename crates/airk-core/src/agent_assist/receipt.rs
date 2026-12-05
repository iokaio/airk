// SPDX-License-Identifier: Apache-2.0
//! Pure, bounded parsing of an attributable command result. The adapter owns
//! capture and provenance. The service owns authorization and candidate checks.
use crate::identity::{Sha256Digest, framed_digest};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod cargo;
mod console;

#[cfg(test)]
mod tests;

const SCHEMA: &str = "airk.agent.command-result/1";
const TOOLCHAIN: &str = "1.100.1";
const UNOBSERVED_VERSION: &str = "unknown";
const MAX_OUTPUT_BYTES: usize = 64 * 1024;
const MAX_RECORD_BYTES: usize = 4 * 1024;
const MAX_RECORDS: usize = 1_024;
const MAX_OBSERVATION_BYTES: usize = 16 * 1024;
const MAX_TARGETS: usize = 16;
const MAX_NAMED: usize = 32;
const MAX_SELECTORS: usize = 16;
const MAX_NAME: usize = 128;
const MAX_TEST_NAME: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Runner {
    Cargo,
    DotnetTest,
    Pytest,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultFormat {
    CargoLibtestText,
    #[serde(rename = "libtest-json-plus")]
    LibtestJsonPlus,
    VstestConsoleText,
    PytestTerminalText,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolVersions {
    pub cargo: String,
    pub rust: String,
    pub harness: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ExecutionDirectory {
    HookCwd,
    Relative { path: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Termination {
    Exit { code: i32 },
    Signal { number: u16 },
    Cancellation,
    Timeout,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Completion {
    FinishedTests,
    BuildFailed,
    BuildOnly,
    DiscoveryOnly,
    Interrupted,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CaptureState {
    Complete,
    Missing,
    Truncated,
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Overflow {
    pub strings: bool,
    pub rows: bool,
    pub counts: bool,
    pub bytes: bool,
}

impl Overflow {
    fn any(self) -> bool {
        self.strings || self.rows || self.counts || self.bytes
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capture {
    pub state: CaptureState,
    pub overflow: Overflow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Coverage {
    Complete,
    Partial,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetIdentity {
    pub package: String,
    pub target: String,
    /// Normalized, relative executable label attributed by the caller.
    pub executable: String,
}

impl TargetIdentity {
    /// Whether the executable has Cargo's Windows build-unit shape for this target.
    pub fn is_cargo_build_unit_executable(&self) -> bool {
        self.valid() && cargo::is_cargo_build_unit_executable(self)
    }

    fn valid(&self) -> bool {
        code_token(&self.package, MAX_NAME)
            && code_token(&self.target, MAX_NAME)
            && relative_path(&self.executable, MAX_TEST_NAME)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestOutcome {
    Passed,
    Failed,
    Ignored,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedOutcome {
    pub name: String,
    pub outcome: TestOutcome,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetRow {
    pub identity: TargetIdentity,
    pub coverage: Coverage,
    pub selected: Option<u32>,
    pub executed: Option<u32>,
    pub ignored: Option<u32>,
    pub named: Vec<NamedOutcome>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CargoAction {
    Test,
    BuildOnly,
    DiscoveryOnly,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IgnoreMode {
    #[default]
    Default,
    IncludeIgnored,
    OnlyIgnored,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TestFilter {
    All,
    Exact { name: String },
    Substring { digest: Sha256Digest },
}

impl TestFilter {
    /// Match a named request against a selector, without recovering raw arguments.
    pub fn selects_named_request(&self, name: &str) -> bool {
        match self {
            Self::All => false,
            Self::Exact { name: selected } => selected == name,
            Self::Substring { digest } => {
                let leaf = name.rsplit("::").next().unwrap_or(name);
                [name, leaf]
                    .into_iter()
                    .any(|term| *digest == Self::substring_digest(term))
            }
        }
    }

    fn substring_digest(fragment: &str) -> Sha256Digest {
        framed_digest(b"airk.cargo.filter.substring/1", &[fragment.as_bytes()])
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CargoTargetSelector {
    Lib,
    Tests,
    Test { name: String },
    Bin { name: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CargoSelection {
    pub action: CargoAction,
    pub packages: Vec<String>,
    pub targets: Vec<CargoTargetSelector>,
    pub target_triple: Option<String>,
    pub profile: String,
    pub features: Vec<String>,
    pub default_features: bool,
    pub all_features: bool,
    pub filter: TestFilter,
    pub ignore_mode: IgnoreMode,
}

impl CargoSelection {
    fn valid(&self) -> bool {
        self.packages.len() <= MAX_SELECTORS
            && self.targets.len() <= MAX_SELECTORS
            && self.features.len() <= MAX_SELECTORS
            && self.packages.iter().all(|name| code_token(name, MAX_NAME))
            && self.targets.iter().all(|target| match target {
                CargoTargetSelector::Test { name } | CargoTargetSelector::Bin { name } => {
                    code_token(name, MAX_NAME)
                }
                CargoTargetSelector::Lib | CargoTargetSelector::Tests => true,
            })
            && self.features.iter().all(|name| feature_name(name))
            && self
                .target_triple
                .as_ref()
                .is_none_or(|target| code_token(target, MAX_NAME))
            && code_token(&self.profile, MAX_NAME)
            && match &self.filter {
                TestFilter::Exact { name } => test_name(name),
                _ => true,
            }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "cargo",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Selection {
    Known(CargoSelection),
    Console,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WitnessClock {
    WindowsPerformanceCounter,
    UnixMonotonic,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutableSeal {
    pub target: TargetIdentity,
    pub sha256: Sha256Digest,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionWitness {
    pub clock: WitnessClock,
    pub started_ms: u64,
    pub completed_ms: u64,
    pub wall_completed_ms: Option<u64>,
    pub build_and_test_observed: bool,
    pub executables: Vec<ExecutableSeal>,
}

impl ExecutionWitness {
    fn valid(&self) -> bool {
        self.started_ms <= self.completed_ms
            && self.executables.len() <= MAX_TARGETS
            && self.executables.iter().all(|seal| seal.target.valid())
            && self
                .executables
                .iter()
                .map(|seal| &seal.target)
                .collect::<BTreeSet<_>>()
                .len()
                == self.executables.len()
    }
}

/// The result fields that a qualified host observed for a single invocation.
/// Raw tokens, execution IDs and streams have no serialization interface.
pub struct CommandResultInput<'a> {
    pub runner: Runner,
    pub format: ResultFormat,
    pub versions: Option<&'a ToolVersions>,
    pub argv: &'a [&'a str],
    pub host_execution_id: Option<&'a str>,
    pub execution_dir: Option<&'a ExecutionDirectory>,
    pub termination: Termination,
    pub capture: CaptureState,
    pub stdout: &'a str,
    pub stderr: &'a str,
    /// Independently attributed executable roster, in Cargo's run order.
    pub expected_targets: Option<&'a [TargetIdentity]>,
    pub execution_witness: Option<&'a ExecutionWitness>,
}

impl<'a> CommandResultInput<'a> {
    /// A correlated tool result whose underlying process and capture were not attested.
    pub fn unattributed(stdout: &'a str, stderr: &'a str) -> Self {
        Self {
            runner: Runner::Unknown,
            format: ResultFormat::Unknown,
            versions: None,
            argv: &[],
            host_execution_id: None,
            execution_dir: None,
            termination: Termination::Unknown,
            capture: CaptureState::Unknown,
            stdout,
            stderr,
            expected_targets: None,
            execution_witness: None,
        }
    }
}

/// The Windows Bash hook's reported invocation and merged output. The command
/// tokens are a bounded lexical projection, without process or binary evidence.
pub struct BashHookCapture<'a> {
    pub argv: &'a [&'a str],
    pub session_id: &'a str,
    pub tool_use_id: &'a str,
    pub termination: Termination,
    pub capture: CaptureState,
    pub merged_output: &'a str,
}

pub type CargoHookCapture<'a> = BashHookCapture<'a>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandResultObservation {
    pub schema: String,
    pub runner: Runner,
    pub format: ResultFormat,
    pub versions: ToolVersions,
    pub invocation_id: Sha256Digest,
    pub execution_dir: ExecutionDirectory,
    pub selection: Selection,
    pub termination: Termination,
    pub completion: Completion,
    pub capture: Capture,
    pub target_coverage: Coverage,
    pub targets: Vec<TargetRow>,
    pub execution_witness: Option<ExecutionWitness>,
    /// A bounded build marker from the same qualified Cargo library invocation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cargo_lib_rebuild: Option<CargoLibRebuild>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CargoLibRebuild {
    pub package: String,
    pub directory_sha256: Sha256Digest,
}

/// Match a local Windows build directory without retaining the runner's raw path.
pub fn build_directory_digest(path: &str) -> Sha256Digest {
    let normalized = super::locate::normalize(path, true);
    framed_digest(b"airk.command.build-directory/1", &[normalized.as_bytes()])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnknownReason {
    UnsupportedRunnerOrFormat,
    InvalidInvocation,
    UnattributedTargets,
    MalformedOutput,
    InconsistentCounts,
    InvalidObservation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandResult {
    Observed(Box<CommandResultObservation>),
    Unknown(UnknownReason),
}

/// The A4 extension carries either a validated observation or an explicit
/// unknown. The unknown shape carries no invocation, scope, counts or output.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum CommandResultExtension {
    Observed(Box<CommandResultObservation>),
    Unknown {
        schema: String,
        reason: UnknownReason,
    },
}

impl From<CommandResult> for CommandResultExtension {
    fn from(result: CommandResult) -> Self {
        match result {
            CommandResult::Observed(observation) => Self::Observed(observation),
            CommandResult::Unknown(reason) => Self::Unknown {
                schema: SCHEMA.into(),
                reason,
            },
        }
    }
}

impl CommandResultExtension {
    pub(super) fn validate(&self) -> Result<(), UnknownReason> {
        match self {
            Self::Observed(observation) => observation.validate(),
            Self::Unknown { schema, .. } if schema == SCHEMA => Ok(()),
            Self::Unknown { .. } => Err(UnknownReason::InvalidObservation),
        }
    }

    pub(super) fn deserialize_present<'de, D>(deserializer: D) -> Result<Option<Self>, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de::Error;
        let raw = Box::<serde_json::value::RawValue>::deserialize(deserializer)?;
        if raw.get().len() > MAX_OBSERVATION_BYTES {
            return Err(D::Error::custom("command result exceeds the byte limit"));
        }
        let result: Self = serde_json::from_str(raw.get()).map_err(D::Error::custom)?;
        result
            .validate()
            .map_err(|_| D::Error::custom("invalid command result observation"))?;
        Ok(Some(result))
    }
}

impl CommandResultObservation {
    /// The Cargo runner and output format qualified by the current parser pin.
    pub fn is_pinned_cargo_libtest(&self) -> bool {
        self.runner == Runner::Cargo
            && self.format == ResultFormat::CargoLibtestText
            && pinned_versions(&self.versions)
    }

    /// The pinned split-stream parser or the qualified Windows hook shape.
    pub fn is_supported_cargo_libtest(&self) -> bool {
        self.is_pinned_cargo_libtest() || self.is_cargo_hook_capture()
    }

    fn is_cargo_hook_capture(&self) -> bool {
        self.runner == Runner::Cargo
            && self.format == ResultFormat::CargoLibtestText
            && self.has_unobserved_versions()
    }

    fn has_unobserved_versions(&self) -> bool {
        [
            &self.versions.cargo,
            &self.versions.rust,
            &self.versions.harness,
        ]
        .into_iter()
        .all(|version| version == UNOBSERVED_VERSION)
    }

    /// A single reconciled failed suite from a bounded merged hook result.
    fn has_hook_failure_row(&self) -> bool {
        self.is_cargo_hook_capture()
            && self.termination == (Termination::Exit { code: 101 })
            && self.capture.state == CaptureState::Unknown
            && !self.capture.overflow.any()
            && self.completion == Completion::FinishedTests
            && self.target_coverage == Coverage::Partial
            && matches!(&self.selection, Selection::Known(selection) if selection.action == CargoAction::Test)
            && matches!(self.targets.as_slice(), [row]
                if row.coverage == Coverage::Complete
                    && row.identity.package == "unknown"
                    && cargo::is_hook_executable(&row.identity)
                    && matches!(row.named.as_slice(), [test]
                        if test.outcome == TestOutcome::Failed
                            && !matches!(&self.selection,
                                Selection::Known(CargoSelection { filter: TestFilter::Exact { name }, .. })
                                    if *name != test.name)))
    }

    /// Check the semantic and byte bounds after strict JSON decoding.
    pub fn validate(&self) -> Result<(), UnknownReason> {
        if matches!(self.runner, Runner::DotnetTest | Runner::Pytest)
            || matches!(self.selection, Selection::Console)
            || matches!(
                self.format,
                ResultFormat::VstestConsoleText | ResultFormat::PytestTerminalText
            )
        {
            return self
                .finish_validation(self.cargo_lib_rebuild.is_none() && console::valid(self));
        }
        let named: usize = self.targets.iter().map(|row| row.named.len()).sum();
        let unique: BTreeSet<_> = self.targets.iter().map(|row| &row.identity).collect();
        let selection_valid = match &self.selection {
            Selection::Known(selection) => selection.valid(),
            Selection::Unknown => self.targets.is_empty(),
            Selection::Console => false,
        };
        let executed_evidence = self.capture.state == CaptureState::Complete
            && !self.capture.overflow.any()
            && self.is_pinned_cargo_libtest()
            && matches!(self.termination, Termination::Exit { .. })
            && matches!(&self.selection, Selection::Known(selection) if selection.action == CargoAction::Test);
        let hook_failure = self.has_hook_failure_row();
        let coverage_valid = match self.target_coverage {
            Coverage::Complete => {
                !self.targets.is_empty()
                    && self
                        .targets
                        .iter()
                        .all(|row| row.coverage == Coverage::Complete)
            }
            Coverage::Partial => {
                self.targets
                    .iter()
                    .any(|row| row.coverage == Coverage::Complete)
                    && (hook_failure
                        || self
                            .targets
                            .iter()
                            .any(|row| row.coverage != Coverage::Complete))
            }
            Coverage::Unknown => self.targets.is_empty(),
        };
        let valid = valid_versions(&self.versions)
            && valid_dir(&self.execution_dir)
            && valid_termination(self.termination)
            && selection_valid
            && self
                .execution_witness
                .as_ref()
                .is_none_or(ExecutionWitness::valid)
            && (!self.is_cargo_hook_capture()
                || (self.execution_witness.is_none()
                    && self.execution_dir == ExecutionDirectory::HookCwd
                    && self.capture.state != CaptureState::Complete
                    && (hook_failure || self.completion != Completion::FinishedTests)))
            && self.cargo_lib_rebuild.as_ref().is_none_or(|build| {
                hook_failure && code_token(&build.package, MAX_NAME)
                    && matches!(&self.selection, Selection::Known(selection)
                        if selection.targets.as_slice() == [CargoTargetSelector::Lib]
                            && (selection.packages.is_empty() || selection.packages.as_slice() == [build.package.as_str()]))
            })
            && self.targets.len() <= MAX_TARGETS
            && unique.len() == self.targets.len()
            && named <= MAX_NAMED
            && self.targets.iter().all(valid_row)
            && (self.targets.is_empty()
                || hook_failure
                || (executed_evidence && self.completion == Completion::FinishedTests))
            && coverage_valid;
        self.finish_validation(valid)
    }

    fn finish_validation(&self, valid: bool) -> Result<(), UnknownReason> {
        if valid
            && self.schema == SCHEMA
            && serde_json::to_vec(self).is_ok_and(|bytes| bytes.len() <= MAX_OBSERVATION_BYTES)
        {
            Ok(())
        } else {
            Err(UnknownReason::InvalidObservation)
        }
    }
}

/// Read one qualified Cargo invocation without filesystem or process access.
pub fn parse_command_result(input: CommandResultInput<'_>) -> CommandResult {
    let (Some(host_execution_id), Some(execution_dir)) =
        (input.host_execution_id, input.execution_dir)
    else {
        return CommandResult::Unknown(UnknownReason::InvalidInvocation);
    };
    let Some(versions) = input.versions.filter(|version| pinned_versions(version)) else {
        return CommandResult::Unknown(UnknownReason::UnsupportedRunnerOrFormat);
    };
    // TODO(0E): independently qualify Nextest's libtest-json-plus stream.
    if input.runner != Runner::Cargo || input.format != ResultFormat::CargoLibtestText {
        return CommandResult::Unknown(UnknownReason::UnsupportedRunnerOrFormat);
    }
    if !bounded_text(host_execution_id, 256)
        || !valid_dir(execution_dir)
        || !valid_termination(input.termination)
        || !input.execution_witness.is_none_or(ExecutionWitness::valid)
        || !cargo::direct_test_command(input.argv)
    {
        return CommandResult::Unknown(UnknownReason::InvalidInvocation);
    }

    let selection = cargo::selection(input.argv).map_or(Selection::Unknown, Selection::Known);
    let overflow = output_overflow(input.stdout, input.stderr);
    let mut result = CommandResultObservation {
        schema: SCHEMA.into(),
        runner: input.runner,
        format: input.format,
        versions: versions.clone(),
        invocation_id: framed_digest(
            b"airk.command.invocation/1",
            &[host_execution_id.as_bytes()],
        ),
        execution_dir: execution_dir.clone(),
        selection,
        termination: input.termination,
        completion: Completion::Unknown,
        capture: Capture {
            state: input.capture,
            overflow,
        },
        target_coverage: Coverage::Unknown,
        targets: Vec::new(),
        execution_witness: input.execution_witness.cloned(),
        cargo_lib_rebuild: None,
    };
    match input.termination {
        Termination::Signal { .. } | Termination::Cancellation | Termination::Timeout => {
            result.completion = Completion::Interrupted;
        }
        Termination::Exit { code }
            if input.capture == CaptureState::Complete && !result.capture.overflow.any() =>
        {
            match cargo::parse(&input, code, &mut result) {
                Ok(()) => {}
                Err(cargo::ParseError::Unknown(reason)) => return CommandResult::Unknown(reason),
                Err(cargo::ParseError::Overflow(overflow)) => result.capture.overflow = overflow,
            }
        }
        _ => {}
    }
    if serde_json::to_vec(&result).is_ok_and(|bytes| bytes.len() > MAX_OBSERVATION_BYTES) {
        result.capture.overflow.bytes = true;
        result.target_coverage = Coverage::Unknown;
        result.targets.clear();
    }
    match result.validate() {
        Ok(()) => CommandResult::Observed(Box::new(result)),
        Err(reason) => CommandResult::Unknown(reason),
    }
}

/// Normalize the captured Windows Bash surface without inferring an exit code,
/// a toolchain version or a complete executable roster.
pub fn parse_cargo_hook_capture(input: CargoHookCapture<'_>) -> CommandResult {
    if !valid_hook_input(&input) || !cargo::direct_test_command(input.argv) {
        return CommandResult::Unknown(UnknownReason::InvalidInvocation);
    }

    let mut result = hook_observation(
        &input,
        Runner::Cargo,
        ResultFormat::CargoLibtestText,
        cargo::selection(input.argv).map_or(Selection::Unknown, Selection::Known),
    );

    if interrupted(input.termination) {
        result.completion = Completion::Interrupted;
    } else if input.termination == (Termination::Exit { code: 101 })
        && input.capture == CaptureState::Unknown
        && !result.capture.overflow.any()
        && let Selection::Known(selection) = &result.selection
        && selection.action == CargoAction::Test
    {
        match cargo::hook_failed_suite(input.merged_output, selection) {
            Ok((row, rebuild)) => {
                result.cargo_lib_rebuild = rebuild;
                result.targets.push(row);
                result.target_coverage = Coverage::Partial;
                result.completion = Completion::FinishedTests;
            }
            Err(cargo::ParseError::Overflow(bound)) => result.capture.overflow = bound,
            Err(cargo::ParseError::Unknown(_)) => {}
        }
    }
    observed_hook_result(result)
}

/// Parse a supported direct test command reported by the Windows Bash hook.
pub fn parse_bash_hook_capture(input: BashHookCapture<'_>) -> CommandResult {
    if cargo::direct_test_command(input.argv) {
        return parse_cargo_hook_capture(input);
    }
    if !valid_hook_input(&input) {
        return CommandResult::Unknown(UnknownReason::InvalidInvocation);
    }
    console::parse(input)
}

/// A lexical check only. The hook adapter owns shell tokenization and capture.
pub fn console_test_command(argv: &[&str]) -> bool {
    console::runner(argv).is_some()
}

fn valid_hook_input(input: &BashHookCapture<'_>) -> bool {
    bounded_text(input.session_id, 256)
        && bounded_text(input.tool_use_id, 256)
        && valid_termination(input.termination)
        && input.capture != CaptureState::Complete
}

fn interrupted(termination: Termination) -> bool {
    matches!(
        termination,
        Termination::Signal { .. } | Termination::Cancellation | Termination::Timeout
    )
}

fn hook_observation(
    input: &BashHookCapture<'_>,
    runner: Runner,
    format: ResultFormat,
    selection: Selection,
) -> CommandResultObservation {
    let mut overflow = output_overflow(input.merged_output, "");
    overflow.bytes |= input.capture == CaptureState::Truncated;
    CommandResultObservation {
        schema: SCHEMA.into(),
        runner,
        format,
        versions: ToolVersions {
            cargo: UNOBSERVED_VERSION.into(),
            rust: UNOBSERVED_VERSION.into(),
            harness: UNOBSERVED_VERSION.into(),
        },
        invocation_id: framed_digest(
            b"airk.claude.bash-invocation/1",
            &[input.session_id.as_bytes(), input.tool_use_id.as_bytes()],
        ),
        execution_dir: ExecutionDirectory::HookCwd,
        selection,
        termination: input.termination,
        completion: Completion::Unknown,
        capture: Capture {
            state: input.capture,
            overflow,
        },
        target_coverage: Coverage::Unknown,
        targets: Vec::new(),
        execution_witness: None,
        cargo_lib_rebuild: None,
    }
}

fn observed_hook_result(result: CommandResultObservation) -> CommandResult {
    match result.validate() {
        Ok(()) => CommandResult::Observed(Box::new(result)),
        Err(reason) => CommandResult::Unknown(reason),
    }
}

/// Correlate the start and result from the same host tool call without retaining its ID.
pub fn cargo_hook_invocation_id(session_id: &str, tool_use_id: &str) -> Sha256Digest {
    framed_digest(
        b"airk.claude.bash-invocation/1",
        &[session_id.as_bytes(), tool_use_id.as_bytes()],
    )
}

fn output_overflow(stdout: &str, stderr: &str) -> Overflow {
    let mut overflow = Overflow::default();
    if stdout.len().saturating_add(stderr.len()) > MAX_OUTPUT_BYTES {
        overflow.bytes = true;
        return overflow;
    }
    for (index, record) in stdout.lines().chain(stderr.lines()).enumerate() {
        if index == MAX_RECORDS {
            overflow.rows = true;
            break;
        }
        overflow.strings |= record.len() > MAX_RECORD_BYTES;
    }
    overflow
}

fn valid_row(row: &TargetRow) -> bool {
    let unique: BTreeSet<_> = row.named.iter().map(|case| &case.name).collect();
    let counts_valid = match (row.coverage, row.selected, row.executed, row.ignored) {
        (Coverage::Complete, Some(selected), Some(executed), Some(ignored)) => {
            executed.checked_add(ignored) == Some(selected)
                && row.named.len() as u64 == u64::from(selected)
                && row
                    .named
                    .iter()
                    .filter(|case| case.outcome == TestOutcome::Ignored)
                    .count() as u64
                    == u64::from(ignored)
        }
        (Coverage::Partial | Coverage::Unknown, None, None, None) => row.named.is_empty(),
        _ => false,
    };
    row.identity.valid()
        && unique.len() == row.named.len()
        && row.named.iter().all(|case| test_name(&case.name))
        && counts_valid
}

fn valid_versions(versions: &ToolVersions) -> bool {
    [&versions.cargo, &versions.rust, &versions.harness]
        .into_iter()
        .all(|version| version.is_ascii() && bounded_text(version, 48))
}

fn pinned_versions(versions: &ToolVersions) -> bool {
    versions.cargo == TOOLCHAIN && versions.rust == TOOLCHAIN && versions.harness == TOOLCHAIN
}

fn valid_dir(directory: &ExecutionDirectory) -> bool {
    match directory {
        ExecutionDirectory::HookCwd => true,
        ExecutionDirectory::Relative { path } => relative_path(path, 512),
    }
}

fn valid_termination(termination: Termination) -> bool {
    !matches!(termination, Termination::Signal { number: 0 })
}

fn bounded_text(text: &str, limit: usize) -> bool {
    !text.is_empty() && text.len() <= limit && !text.chars().any(char::is_control)
}

fn relative_path(path: &str, limit: usize) -> bool {
    bounded_text(path, limit)
        && path.split('/').all(|part| {
            !matches!(part, "" | "." | "..")
                && part.trim() == part
                && !part.ends_with('.')
                && !part.contains(['\\', ':'])
        })
}

fn code_token(text: &str, limit: usize) -> bool {
    bounded_text(text, limit)
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
        && text.as_bytes()[0].is_ascii_alphanumeric()
}

fn feature_name(name: &str) -> bool {
    name.len() <= MAX_NAME && name.split('/').all(|part| code_token(part, MAX_NAME))
}

pub(super) fn test_name(name: &str) -> bool {
    bounded_text(name, MAX_TEST_NAME)
        && name.split("::").all(|part| {
            let mut chars = part.chars();
            chars.next().is_some_and(|c| c == '_' || c.is_alphabetic())
                && chars.all(|c| c == '_' || c.is_alphanumeric())
        })
}
