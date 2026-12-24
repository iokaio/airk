// SPDX-License-Identifier: Apache-2.0
use super::super::super::{Io, Output};
use super::super::tests::*;
use super::*;
use crate::contract::ExitClass;
use clap::Parser;
use serde_json::Value;

fn parsed(arguments: &[&str]) -> Option<OpenCommand> {
    match super::super::super::Cli::try_parse_from(["airk", "open"].iter().chain(arguments)) {
        Ok(cli) => match cli.command {
            super::super::super::Command::Open(command) => Some(command),
            _ => panic!("an open command"),
        },
        Err(_) => None,
    }
}

/// The browser addresses are frozen with the web routes.
#[test]
fn each_page_has_its_fixed_address() {
    for (arguments, name, target) in [
        (&[][..], "start", "/admin"),
        (&["admin"], "admin", "/admin/manage/folders"),
        (&["workbench"], "workbench", "/admin/workbench"),
        (&["diagnostics"], "diagnostics", "/admin/manage/diagnostics"),
        (&["help"], "help", "/admin/help"),
    ] {
        let command = parsed(arguments).unwrap();
        assert_eq!(Page::name(command.page), name);
        assert_eq!(Page::target(command.page), target);
        assert!(!command.url);
    }
}

/// `opening` of one command line, as the service gets it.
fn opened(arguments: &[&str]) -> Result<Value, CliFailure> {
    let command = parsed(arguments).unwrap_or_else(|| panic!("{arguments:?}"));
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let cx = Context {
        output: Output::Text,
        native_owner: true,
        io: &mut Io {
            read_attempt: None,
            stdin: &mut std::io::empty(),
            stdout: &mut stdout,
            stderr: &mut stderr,
            full_responses: false,
            window_scope: false,
        },
    };
    (command.opening(&cx)).map(|opening| serde_json::to_value(opening).unwrap())
}

/// The scope and the query go through the sign-in, so an address and the
/// other pages take neither.
#[test]
fn only_the_workbench_opens_with_a_scope_and_a_query() {
    assert_eq!(opened(&["workbench"]).unwrap(), Value::Null);
    assert_eq!(opened(&["workbench", "--url"]).unwrap(), Value::Null);
    let opening = opened(&[
        "workbench",
        "--in",
        "group:Payments",
        "--path",
        "src",
        "--exclude-path",
        "src/old",
        "settlement",
        "date",
    ])
    .unwrap();
    assert_eq!(
        opening["base"],
        json!({"kind": "named", "name": "group:Payments"})
    );
    assert_eq!(opening["search"]["query"], "settlement date");
    assert_eq!(opening["locations"]["include"][0]["mode"], "subtree");
    assert_eq!(opening["locations"]["exclude"].as_array().unwrap().len(), 1);
    // A folder alone only selects it, and a query alone uses the working directory.
    let opening = opened(&["workbench", "--in", "Docs"]).unwrap();
    assert_eq!(
        (&opening["base"]["name"], &opening["search"]),
        (&json!("Docs"), &Value::Null)
    );
    assert!(opened(&["workbench", "retry"]).unwrap()["base"]["path"].is_string());
    let many = (0..200)
        .map(|word| format!("word{word}"))
        .collect::<Vec<_>>()
        .join(" ");
    for refused in [
        &["workbench", "--url", "--in", "Docs"][..],
        &["workbench", "--url", "retry"],
        &["admin", "--in", "Docs"],
        &["admin", "retry"],
        &["--in", "Docs"],
        &["workbench", " "],
        &["workbench", &many],
    ] {
        assert_eq!(
            refusal_of(opened(refused)),
            (ExitClass::Usage, "invalid_argument".into()),
            "{refused:?}"
        );
    }
    assert!(parsed(&["settings"]).is_none());
    assert!(parsed(&["workbench", "--type", "docs"]).is_none());
}

/// `rk open --url` looks at the package's service as it is. The other form
/// starts it first.
#[test]
fn a_portable_address_is_only_observed() {
    let package = tempfile::tempdir().unwrap();
    let control = package.path().join(".airk-portable").join("control");
    let command = |url| OpenCommand {
        page: None,
        query: Vec::new(),
        scope: ScopeOptions::default(),
        url,
        output: JsonOutput { json: true },
    };
    let failure = refusal_of(portable(&control, &command(true), None, || {
        panic!("an address starts nothing")
    }));
    assert_eq!(
        failure,
        (ExitClass::ServiceMissing, "service_unavailable".into())
    );
    assert_eq!(std::fs::read_dir(package.path()).unwrap().count(), 0);
    let mut starts = 0;
    let failure = refusal_of(portable(&control, &command(false), None, || {
        starts += 1;
        Ok(())
    }));
    assert_eq!((starts, failure.1.as_str()), (1, "service_unavailable"));
}

/// Showing a page starts nothing itself; `airk open` starts the service first.
#[test]
fn a_page_of_a_service_that_is_down_is_reported() {
    let control = tempfile::tempdir().unwrap();
    for url in [false, true] {
        let command = OpenCommand {
            page: None,
            query: Vec::new(),
            scope: ScopeOptions::default(),
            url,
            output: JsonOutput { json: true },
        };
        assert_eq!(
            refusal_of(open(control.path(), &command, None)),
            (ExitClass::ServiceMissing, "service_unavailable".into())
        );
    }
    assert_eq!(
        std::fs::read_dir(control.path()).unwrap().count(),
        0,
        "nothing was started or written"
    );
}
