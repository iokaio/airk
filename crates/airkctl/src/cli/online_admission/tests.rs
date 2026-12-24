// SPDX-License-Identifier: Apache-2.0
use super::*;
use clap::Parser;
use std::{cell::RefCell, ffi::OsString, path::PathBuf, rc::Rc};

fn failure(class: ExitClass, code: &str) -> ErrorLine {
    ErrorLine::new(class, code, false, code)
}

#[test]
fn online_admission_preserves_running_exited_stop_and_mismatch_outcomes() {
    for (name, probe, start, expected, starts) in [
        ("running", None, None, None, 0),
        ("exited", Some(ExitClass::ServiceMissing), None, None, 1),
        (
            "explicit_stop",
            Some(ExitClass::ServiceMissing),
            Some(ExitClass::Refused),
            Some(ExitClass::Refused),
            1,
        ),
        (
            "pair_mismatch",
            Some(ExitClass::ServiceMissing),
            Some(ExitClass::IncompatiblePair),
            Some(ExitClass::IncompatiblePair),
            1,
        ),
        (
            "incompatible_health",
            Some(ExitClass::IncompatiblePair),
            None,
            Some(ExitClass::IncompatiblePair),
            0,
        ),
        (
            "uncertain_transport",
            Some(ExitClass::Internal),
            None,
            Some(ExitClass::Internal),
            0,
        ),
        (
            "native_refusal",
            Some(ExitClass::Refused),
            None,
            Some(ExitClass::Refused),
            0,
        ),
    ] {
        let probes = std::cell::Cell::new(0);
        let called = std::cell::Cell::new(0);
        let result = admit(
            || {
                probes.set(probes.get() + 1);
                probe.map_or(Ok(()), |class| Err(failure(class, name)))
            },
            |mode, original| {
                called.set(called.get() + 1);
                assert!(matches!(mode, StartMode::Automatic));
                assert_eq!(original.class, ExitClass::ServiceMissing);
                start.map_or(Ok(()), |class| Err(failure(class, name)))
            },
        );
        assert_eq!(probes.get(), 1, "{name}");
        assert_eq!(called.get(), starts, "{name}");
        assert_eq!(
            result.as_ref().err().map(|line| line.class),
            expected,
            "{name}"
        );
        if let Err(line) = result {
            assert_eq!(line.code, name, "original refusal must survive");
        }
    }
}

struct Reset;
impl Drop for Reset {
    fn drop(&mut self) {
        PROBE.with_borrow_mut(|probe| *probe = None);
    }
}
fn invoke(arguments: &[String]) -> (u8, String, String) {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut stdin = std::io::empty();
    let mut io = super::super::Io {
        read_attempt: None,
        stdin: &mut stdin,
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window_scope: false,
    };
    let line = std::iter::once(OsString::from("airk"))
        .chain(arguments.iter().map(OsString::from))
        .collect();
    let code = crate::install::with_fixture_discovery(
        || crate::install::Discovery::NotFound,
        || super::super::run(line, &mut io),
    );
    (
        code,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

fn parsed(arguments: &[String], allow_help: bool) {
    let result = super::super::Cli::try_parse_from(
        std::iter::once(OsString::from("airk")).chain(arguments.iter().map(OsString::from)),
    );
    if let Err(error) = result {
        assert!(
            allow_help
                && matches!(
                    error.kind(),
                    clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
                ),
            "roster contains unsupported argv {arguments:?}: {error}"
        );
    }
}

#[test]
fn online_command_families_enter_admission_while_observation_roster_does_not() {
    let temporary = tempfile::tempdir().unwrap();
    let control = temporary.path().join("absent-control");
    let folder = temporary.path().join("folder");
    std::fs::create_dir(&folder).unwrap();
    let batch = temporary.path().join("reads.jsonl");
    std::fs::write(
        &batch,
        "{\"id\":\"1\",\"command\":\"search\",\"args\":{\"query\":\"x\"}}\n",
    )
    .unwrap();
    let control_text = control.to_str().unwrap();
    let folder_text = folder.to_str().unwrap();
    let batch_text = batch.to_str().unwrap();
    // Independent actual argv roster. Do not derive this set from command catalogs.
    let observe = |argv: &[&str], allow_help: bool| {
        let observed = Rc::new(RefCell::new(Vec::<PathBuf>::new()));
        let log = observed.clone();
        PROBE.with_borrow_mut(|probe| {
            *probe = Some(Box::new(move |path| {
                log.borrow_mut().push(path.to_owned());
                Err(failure(ExitClass::Refused, "admission_probe"))
            }))
        });
        let _reset = Reset;
        let arguments = ["--service-runtime-dir", control_text]
            .into_iter()
            .chain(argv.iter().copied())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        parsed(&arguments, allow_help);
        let (code, stdout, stderr) = invoke(&arguments);
        let observed = observed.borrow().clone();
        (observed, code, stdout + &stderr)
    };
    for argv in [
        vec!["search", "PAY-1047", "--in", "Payments"],
        vec!["read", "docs/a.md", "--in", "Payments"],
        vec!["batch", "--in", "Payments", "--input", batch_text],
        vec![
            "folder",
            "add",
            folder_text,
            "--name",
            "New",
            "--storage",
            folder_text,
            "--preview",
        ],
        vec!["folder", "list"],
        vec!["folder", "show", "Payments"],
        vec!["folder", "tree", "--in", "Payments"],
        vec!["folder", "edit", "Payments", "--rename", "Pay", "--preview"],
        vec!["folder", "remove", "Payments", "--preview"],
        vec!["group", "list"],
        vec!["group", "show", "Both"],
        vec![
            "group",
            "create",
            "Both",
            "--member",
            "Payments",
            "--preview",
        ],
        vec!["group", "edit", "Both", "--rename", "All", "--preview"],
        vec!["group", "remove", "Both", "--preview"],
        vec!["index", "status", "--in", "Payments"],
        vec!["index", "refresh", "--in", "Payments"],
        vec!["index", "rebuild", "--in", "Payments"],
        vec!["index", "pause", "--in", "Payments"],
        vec!["index", "resume", "--in", "Payments"],
        vec!["index", "watch", "off", "--in", "Payments"],
        vec!["job", "list"],
        vec!["open"],
        vec!["open", "workbench"],
        vec!["help", "search", "--web"],
    ] {
        let (observed, code, output) = observe(&argv, false);
        assert_eq!(observed, vec![control.clone()], "{argv:?}: {output}");
        assert_eq!(code, 1, "{argv:?}: {output}");
        assert!(output.contains("admission_probe"), "{argv:?}: {output}");
    }
    for argv in [
        vec!["version"],
        vec!["--help"],
        vec!["help", "search"],
        vec!["completion", "bash"],
        vec!["doctor"],
        vec!["skills", "list"],
        vec!["service", "status"],
        vec!["service", "health"],
        vec!["service", "shutdown"],
        vec!["service", "stop"],
        vec!["service", "restart"],
        vec!["service", "logs"],
        vec!["service", "setup-receipt"],
        vec!["service", "settings"],
        vec!["open", "admin", "--url"],
        // Refused from the line itself, before any service contact.
        vec!["search", ""],
        vec!["folder", "edit", "Payments"],
        vec!["index", "rebuild", "--in", "folder:"],
    ] {
        let (observed, _, output) = observe(&argv, true);
        assert!(
            observed.is_empty(),
            "nonstarting observation/lifecycle {argv:?} entered automatic admission: {output}"
        );
    }
}
