// SPDX-License-Identifier: Apache-2.0
//! In-process `airk` invocations for integration tests (split Phase 4).
//!
//! `Ctl` has the part of `std::process::Command`'s shape the tests use
//! (`arg`, `args`, `output`, `status`, `get_args`).
//! The run is `airkctl::cli::run` in this process: there is no child to kill,
//! so a deadline abandons the run's thread instead (`output_until`).
//!
//! There is no working directory: every path argument must be absolute. Standard input is the
//! bytes given to `input` (empty otherwise). Every run, including `output`,
//! happens on its own thread, so a caller inside an async runtime does not
//! nest airk's own runtime in it.
//!
//! [`data`] and [`error`] decode the one `airk.cli/1` document of a public
//! command from its written contract, not through the CLI's own types. Every
//! run also compares the command that its document names with its own words.
use anyhow::Context;
use std::{
    ffi::{OsStr, OsString},
    io,
    process::{ExitStatus, Output},
    sync::Arc,
    time::Instant,
};

pub type FixtureDiscovery = Arc<dyn Fn() -> airkctl::install::Discovery + Send + Sync>;

#[derive(Clone, Default)]
pub struct Ctl {
    args: Vec<OsString>,
    input: Vec<u8>,
    fixture_discovery: Option<FixtureDiscovery>,
}

fn exit_status(code: u8) -> ExitStatus {
    #[cfg(windows)]
    {
        use std::os::windows::process::ExitStatusExt;
        ExitStatus::from_raw(u32::from(code))
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        ExitStatus::from_raw(i32::from(code) << 8)
    }
}

impl Ctl {
    pub fn new() -> Self {
        Self::default()
    }
    /// Use a verified fixture installation. The default is no installation.
    pub fn with_fixture_discovery(&mut self, discovery: FixtureDiscovery) -> &mut Self {
        self.fixture_discovery = Some(discovery);
        self
    }

    /// Explicitly clear fixture installation discovery.
    pub fn without_installation(&mut self) -> &mut Self {
        self.fixture_discovery = None;
        self
    }
    pub fn arg(&mut self, argument: impl AsRef<OsStr>) -> &mut Self {
        self.args.push(argument.as_ref().to_owned());
        self
    }
    pub fn args<I, S>(&mut self, arguments: I) -> &mut Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        for argument in arguments {
            self.arg(argument);
        }
        self
    }
    /// The run's standard input (`Command::stdin` with piped bytes).
    pub fn input(&mut self, bytes: impl Into<Vec<u8>>) -> &mut Self {
        self.input = bytes.into();
        self
    }
    pub fn get_args(&self) -> impl Iterator<Item = &OsStr> {
        self.args.iter().map(OsString::as_os_str)
    }
    /// The full command line `airkctl::cli::run` receives.
    pub fn command_line(&self) -> Vec<OsString> {
        let mut line = vec![OsString::from("airk")];
        line.extend(self.args.iter().cloned());
        line
    }
    pub fn output(&mut self) -> io::Result<Output> {
        let (line, input) = (self.command_line(), &self.input);
        let discovery = self.fixture_discovery.clone();
        let output = std::thread::scope(|scope| {
            scope
                .spawn(move || run(line, input, discovery))
                .join()
                .map_err(|_| io::Error::other("airk run panicked"))
        })?;
        self.answered(output)
    }
    /// `output`, if its document (when it has one) answers this command.
    fn answered(&self, output: Output) -> io::Result<Output> {
        let arguments: Vec<_> = self.get_args().collect();
        answers(&arguments, &output)
            .map(|()| output)
            .map_err(|error| io::Error::other(format!("{error:#}")))
    }
    pub fn status(&mut self) -> io::Result<ExitStatus> {
        self.output().map(|output| output.status)
    }
    /// As `output`, but give up at `deadline` (the run's thread is left to
    /// finish; nothing is killed).
    pub fn output_until(&self, deadline: Instant) -> io::Result<Output> {
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "airk read deadline exhausted",
            ));
        }
        let (line, input) = (self.command_line(), self.input.clone());
        let (sender, receiver) = std::sync::mpsc::channel();
        let discovery = self.fixture_discovery.clone();
        std::thread::spawn(move || {
            let _ = sender.send(run(line, &input, discovery));
        });
        let wait = deadline.saturating_duration_since(Instant::now());
        let output = receiver
            .recv_timeout(wait)
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "airk read deadline exhausted"))?;
        self.answered(output)
    }
}

impl super::read_retry::Invocation for Ctl {
    fn invocation_args(&self) -> Vec<&OsStr> {
        self.get_args().collect()
    }
    fn run_until(&self, deadline: Instant) -> io::Result<Output> {
        self.output_until(deadline)
    }
}

/// Dispatch against exactly the supplied private fixture, or an absent installation.
pub fn dispatch(
    line: Vec<OsString>,
    io: &mut airkctl::cli::Io<'_>,
    discovery: Option<FixtureDiscovery>,
) -> u8 {
    airkctl::install::with_fixture_discovery(
        move || match &discovery {
            Some(discover) => discover(),
            None => airkctl::install::Discovery::NotFound,
        },
        || airkctl::cli::run(line, io),
    )
}

fn run(line: Vec<OsString>, input: &[u8], discovery: Option<FixtureDiscovery>) -> Output {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = {
        let mut stdin = input;
        let mut io = airkctl::cli::Io {
            read_attempt: None,
            stdin: &mut stdin,
            stdout: &mut stdout,
            stderr: &mut stderr,
            full_responses: true,
            window_scope: false,
        };
        dispatch(line, &mut io, discovery)
    };
    Output {
        status: exit_status(code),
        stdout,
        stderr,
    }
}

/// Options before the command words that take a separate value.
const LEADING_VALUE_OPTIONS: &[&str] = &[
    "--service-runtime-dir",
    "--service-project",
    "--root",
    "--data-dir",
    "--collection",
    "--output",
];

/// The command words of an `airk` command line without its program name, up to
/// the first argument that is neither a word nor a leading global option.
pub fn command_words<'a>(arguments: &[&'a OsStr]) -> Vec<&'a str> {
    let mut words = Vec::new();
    let mut rest = arguments.iter().map(|argument| argument.to_str());
    while let Some(Some(word)) = rest.next() {
        if LEADING_VALUE_OPTIONS.contains(&word) {
            rest.next();
        } else if word.starts_with('-') {
            break;
        } else {
            words.push(word);
        }
    }
    words
}

/// Check that an `airk.cli/1` document on stdout answers this command line. A
/// reply of another schema, or no document, says nothing here.
///
/// The document names the command by its words: two for a command of a group,
/// three below `editor`, one for each other command. Arguments that name no
/// command at all are refused as `usage` by `airk` itself, and a removed
/// command answers with the removed words.
pub fn answers(arguments: &[&OsStr], output: &Output) -> anyhow::Result<()> {
    let Ok(document) = serde_json::from_slice::<serde_json::Value>(&output.stdout) else {
        return Ok(());
    };
    if document["schema"] != "airk.cli/1" {
        return Ok(());
    }
    let words = command_words(arguments);
    let length = match words.first().copied() {
        Some("mcp") if words.get(1) == Some(&"access") => 3,
        Some("folder" | "group" | "index" | "job" | "mcp" | "service" | "skills") => 2,
        Some("editor") => 3,
        _ => 1,
    };
    let named = document["command"].as_str().unwrap_or_default();
    let expected = words[..length.min(words.len())].join(" ");
    let code = document["error"]["code"].as_str();
    let answered = (named == expected && !named.is_empty())
        || (code == Some("usage") && named == "airk")
        || (code == Some("command_removed") && {
            let removed: Vec<_> = named.split(' ').collect();
            words.starts_with(&removed)
        });
    anyhow::ensure!(
        answered,
        "airk {} was answered by another command: {document}",
        words.join(" ")
    );
    Ok(())
}

/// The one `airk.cli/1` document of a public command: one line on stdout and
/// nothing on stderr. Its members are checked against the CLI contract.
pub fn document(output: &Output) -> anyhow::Result<serde_json::Value> {
    let context = || {
        format!(
            "{} stdout={:?} stderr={:?}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    };
    let text = std::str::from_utf8(&output.stdout)?;
    let line = text
        .strip_suffix('\n')
        .filter(|line| !line.contains('\n'))
        .with_context(|| format!("expected one JSON line: {}", context()))?;
    let document: serde_json::Value = serde_json::from_str(line).with_context(context)?;
    anyhow::ensure!(
        output.stderr.is_empty(),
        "stderr is not empty: {}",
        context()
    );
    let ok = document["ok"].as_bool().with_context(context)?;
    anyhow::ensure!(
        document["schema"] == "airk.cli/1"
            && document["command"].is_string()
            && ok == document.get("error").is_none()
            && ok == output.status.success()
            && (!ok
                || document["data"]
                    .as_object()
                    .is_some_and(|data| !data.is_empty())),
        "not an airk.cli/1 document: {}",
        context()
    );
    if let Some(error) = document.get("error") {
        anyhow::ensure!(
            error["code"].as_str().is_some_and(|code| !code.is_empty())
                && error["retryable"].is_boolean()
                && error["message"].is_string()
                && error.get("class").is_none()
                && error.get("native").is_none(),
            "not an airk.cli/1 error: {}",
            context()
        );
    }
    Ok(document)
}

/// The `data` of a public command that must succeed.
pub fn data(output: &Output) -> anyhow::Result<serde_json::Value> {
    let mut document = document(output)?;
    anyhow::ensure!(document["ok"] == true, "airk was refused: {document}");
    Ok(document["data"].take())
}

/// The exit status, `error` and `data` of a public command that must fail.
pub fn error(output: &Output) -> anyhow::Result<(i32, serde_json::Value, serde_json::Value)> {
    let mut document = document(output)?;
    anyhow::ensure!(document["ok"] == false, "airk succeeded: {document}");
    let code = output.status.code().context("airk has no exit code")?;
    let data = document
        .get_mut("data")
        .map(serde_json::Value::take)
        .unwrap_or_default();
    Ok((code, document["error"].take(), data))
}
