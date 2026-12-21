// SPDX-License-Identifier: Apache-2.0
use super::super::tests::*;
use super::*;
use crate::contract::ExitClass;
use clap::Parser;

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

/// No scope, query or filter travels with an address.
#[test]
fn an_address_takes_no_scope_query_or_filter() {
    assert!(parsed(&["admin", "--url"]).is_some_and(|command| command.url));
    for refused in [
        &["workbench", "--in", "Docs"][..],
        &["admin", "--url", "--in", "Docs"],
        &["workbench", "--query", "x"],
        &["workbench", "--path", "src"],
        &["workbench", "retry"],
        &["settings"],
    ] {
        assert!(parsed(refused).is_none(), "{refused:?}");
    }
}

/// `rk open --url` looks at the package's service as it is. The other form
/// starts it first.
#[test]
fn a_portable_address_is_only_observed() {
    let package = tempfile::tempdir().unwrap();
    let control = package.path().join(".airk-portable").join("control");
    let command = |url| OpenCommand {
        page: None,
        url,
        output: JsonOutput { json: true },
    };
    let failure = refusal_of(portable(&control, &command(true), || {
        panic!("an address starts nothing")
    }));
    assert_eq!(
        failure,
        (ExitClass::ServiceMissing, "service_unavailable".into())
    );
    assert_eq!(std::fs::read_dir(package.path()).unwrap().count(), 0);
    let mut starts = 0;
    let failure = refusal_of(portable(&control, &command(false), || {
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
            url,
            output: JsonOutput { json: true },
        };
        assert_eq!(
            refusal_of(open(control.path(), &command)),
            (ExitClass::ServiceMissing, "service_unavailable".into())
        );
    }
    assert_eq!(
        std::fs::read_dir(control.path()).unwrap().count(),
        0,
        "nothing was started or written"
    );
}
