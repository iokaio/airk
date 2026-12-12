// SPDX-License-Identifier: Apache-2.0
use super::{Wording, armed, prepare};
use airk_core::agent_assist::hook::{HookReason, HookReply, Observation, line_sha256};
use airk_core::agent_assist::settings::AssistSettings;
use std::path::Path;
use std::sync::atomic::AtomicBool;

const CANARY: &str = "SYNTHETIC_CANARY";
const CHANNEL: &str = "src/Sample/Channel.cs";
const OTHER: &str = "src/Sample/PipeProbe.cs";
const DOC: &str = "docs/notes.md";

const CHANNEL_TEXT: &str = r#"public sealed class SampleChannel
{
    public SampleChannel(TraceLog log = null)
    {
    }

    protected void OpenSession(string name = null, string phrase = null)
    {
        var tracing = log.TraceEnabled();
        // SYNTHETIC_CANARY must stay in this comment and out of the hint.
        if (!string.IsNullOrEmpty(name) && !string.IsNullOrEmpty(phrase))
        {
            log.Debug("session opened for {0}", name);
            writer.Write(1);
            var known = reader.ReadBoolean();
            if (!known)
            {
                log.Debug("Caller was not known.");
                throw new SampleFault("request refused");
            }
            var local = helper.BuildKey(salt, name, phrase);
            writer.Write(2);
            var accepted = reader.ReadBoolean();
            if (!accepted)
            {
                log.Debug("Proof was not accepted.");
                throw new SampleFault("request refused");
            }
            var remote = reader.ReadBytes(32);
            if (!remote.Equals(localHash))
            {
                if (tracing) log.Debug("Digest differs from the local copy. Detail: {0}", remote);
                throw new SampleFault("request refused");
            }
        }
    }
}"#;

const OTHER_TEXT: &str = r#"public class PipeProbe
{
    public Stream Open()
    {
        // SYNTHETIC_CANARY named-pipe factory, thrown before any frame.
        throw new OtherFault("request refused");
    }
}"#;

const DOC_TEXT: &str = r#"## request refused

SYNTHETIC_CANARY
A heading with the same words is not a throw branch.
"#;

fn put(root: &Path, path: &str, text: &str) {
    let full = root.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, text).unwrap();
}

fn observe(path: &str, text: &str) -> Observation {
    let lines: Vec<&str> = text.split('\n').collect();
    let last = u32::try_from(lines.len()).unwrap();
    Observation {
        path: path.to_owned(),
        first_line: Some(1),
        last_line: Some(last),
        line_sha256: lines.iter().copied().map(line_sha256).collect(),
    }
}

fn deliver(
    settings: &AssistSettings,
    scope_open: bool,
    root: &Path,
    observations: &[Observation],
) -> Option<String> {
    if !armed(settings, scope_open) {
        return None;
    }
    prepare(
        root,
        observations,
        Wording::default(),
        &AtomicBool::new(false),
    )
    .map(|item| item.text)
}

fn enabled() -> AssistSettings {
    AssistSettings {
        fact_diagnostic_branches: true,
        ..AssistSettings::default()
    }
}

fn throw_lines(text: &str) -> Vec<u32> {
    text.split('\n')
        .enumerate()
        .filter(|(_, line)| line.contains("throw new SampleFault(\"request refused\")"))
        .map(|(index, _)| u32::try_from(index + 1).unwrap())
        .collect()
}

#[test]
fn diagnostic_positive_names_three_branches_and_hides_the_canary() {
    let root = airk_host::test_support::tempdir().unwrap();
    put(root.path(), CHANNEL, CHANNEL_TEXT);
    put(root.path(), OTHER, OTHER_TEXT);
    put(root.path(), DOC, DOC_TEXT);
    let observations = [
        observe(CHANNEL, CHANNEL_TEXT),
        observe(OTHER, OTHER_TEXT),
        observe(DOC, DOC_TEXT),
    ];
    let got = deliver(&enabled(), true, root.path(), &observations).unwrap();
    assert!(
        got.contains("The message alone cannot select a branch."),
        "{got}"
    );
    assert!(!got.to_ascii_lowercase().contains("root cause"), "{got}");
    let throws = throw_lines(CHANNEL_TEXT);
    assert_eq!(throws.len(), 3, "{throws:?}");
    for line in throws {
        assert!(got.contains(&format!("{CHANNEL}:{line}")), "{got}");
    }
    assert!(got.contains("!known"), "{got}");
    assert!(got.contains("!accepted"), "{got}");
    assert!(got.contains("!remote.Equals(localHash)"), "{got}");
    assert!(got.contains("Caller was not known"), "{got}");
    assert!(got.contains("Proof was not accepted"), "{got}");
    assert!(got.contains("Digest differs from the local copy"), "{got}");
    assert_eq!(got.matches("log.TraceEnabled").count(), 1, "{got}");
    assert!(got.contains("on `log`"), "{got}");
    assert!(got.contains("Trigger and fix scope:"), "{got}");
    assert!(!got.contains(OTHER), "{got}");
    assert!(!got.contains("session opened"), "{got}");
    assert!(!got.contains(CANARY), "{got}");
    assert!(got.len() <= 1600, "{}", got.len());
}

#[test]
fn diagnostic_public_control_delivers_nothing() {
    let root = airk_host::test_support::tempdir().unwrap();
    put(root.path(), OTHER, OTHER_TEXT);
    put(root.path(), DOC, DOC_TEXT);
    let got = deliver(
        &enabled(),
        true,
        root.path(),
        &[observe(OTHER, OTHER_TEXT), observe(DOC, DOC_TEXT)],
    );
    assert!(got.is_none());
}

#[test]
fn diagnostic_disabled_switch_and_closed_scope_deliver_nothing() {
    let root = airk_host::test_support::tempdir().unwrap();
    put(root.path(), CHANNEL, CHANNEL_TEXT);
    let observations = [observe(CHANNEL, CHANNEL_TEXT)];
    assert!(!armed(&AssistSettings::default(), true));
    assert!(deliver(&AssistSettings::default(), true, root.path(), &observations).is_none());
    assert!(!armed(&enabled(), false));
    assert!(deliver(&enabled(), false, root.path(), &observations).is_none());
}

#[test]
fn diagnostic_fail_open_on_a_stale_line_does_not_end_the_event() {
    let root = airk_host::test_support::tempdir().unwrap();
    put(root.path(), CHANNEL, CHANNEL_TEXT);
    let mut observation = observe(CHANNEL, CHANNEL_TEXT);
    observation.line_sha256[0] = "0".repeat(64);
    assert!(deliver(&enabled(), true, root.path(), &[observation]).is_none());
    let response = Ok(HookReply::nothing(HookReason::NothingToAdd));
    assert!(!super::generated::ends_event(&response));
}

#[test]
fn diagnostic_over_bound_path_count_delivers_nothing() {
    let root = airk_host::test_support::tempdir().unwrap();
    let mut observations = Vec::new();
    for index in 0..9 {
        let path = format!("src/Extra{index}.cs");
        let text = "public class Extra { }\n";
        put(root.path(), &path, text);
        observations.push(observe(&path, text));
    }
    assert!(deliver(&enabled(), true, root.path(), &observations).is_none());
}

#[test]
fn diagnostic_two_reporting_methods_deliver_nothing() {
    let path = "src/Two.cs";
    let text = r#"public class Two
{
    public void First()
    {
        if (!known)
        {
            log.Debug("Caller was not known.");
            throw new SampleFault("request refused");
        }
        if (!accepted)
        {
            log.Debug("Proof was not accepted.");
            throw new SampleFault("request refused");
        }
    }

    public void Second()
    {
        if (!known)
        {
            log.Debug("Other caller missing.");
            throw new SampleFault("request refused");
        }
        if (!accepted)
        {
            log.Debug("Other proof missing.");
            throw new SampleFault("request refused");
        }
    }
}"#;
    let root = airk_host::test_support::tempdir().unwrap();
    put(root.path(), path, text);
    assert!(deliver(&enabled(), true, root.path(), &[observe(path, text)]).is_none());
}

#[test]
fn diagnostic_source_has_no_evaluation_repository_names() {
    let source = include_str!("../diagnostic.rs");
    for needle in ["munarium", "MUNARIUM", "askthefiles", "ServiceWire"] {
        assert!(
            !source.contains(needle),
            "{needle} is in the diagnostic module"
        );
    }
}
