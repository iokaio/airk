// SPDX-License-Identifier: Apache-2.0
//! The commands against private client folders and a scripted service. What
//! the change itself guarantees is tested beside it, in
//! `airk_ipc::agent_clients::setup`.
use super::{super::super::tests::*, super::McpCommand, *};
use crate::cli::{Cli, Command, Io, Output};
use airk_core::service_http::{EndpointDescriptor, EndpointState};
use airk_ipc::agent_clients::UserEnv;
use clap::Parser;
use serde_json::{Value, json};
use std::{fs, rc::Rc};

const URL: &str = "http://127.0.0.1:57429/mcp";

/// The library as the running service.
struct Running(Rc<Library>);

impl Native for Running {
    fn ask_until(
        &self,
        method: ControlMethod,
        until: Option<std::time::Instant>,
    ) -> Result<ControlResponse, CliFailure> {
        self.0.ask_until(method, until)
    }
}

struct Desk {
    home: tempfile::TempDir,
    library: Rc<Library>,
}

type Ran = (u8, String, String);

impl Desk {
    fn new() -> Self {
        let home = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        fs::create_dir(home.path().join(".codex")).unwrap();
        Self {
            home,
            library: Rc::new(Library::new()),
        }
    }

    fn codex(&self) -> PathBuf {
        self.home.path().join(".codex").join("config.toml")
    }

    /// Run `airk mcp <arguments>`. With `answer` a terminal is there and types
    /// it.
    fn run(&self, arguments: &[&str], answer: Option<&str>) -> Ran {
        self.run_with(arguments, answer, &|| self.answer(URL))
    }

    /// The running service at `url`.
    fn answer(&self, url: &str) -> Result<Box<dyn Native>, CliFailure> {
        let endpoint = EndpointDescriptor {
            schema: 1,
            installation: "11".repeat(32).parse().unwrap(),
            user: "fixture".into(),
            namespace: "22".repeat(16).parse().unwrap(),
            generation: 1,
            service_instance: "33".repeat(16).parse().unwrap(),
            executable_sha256: "44".repeat(32).parse().unwrap(),
            url: url.parse().unwrap(),
            state: EndpointState::Ready,
            predecessor_digest: None,
        };
        self.library.push(
            "agent_endpoint",
            Ok(ControlResponse::AgentEndpoint {
                endpoint: Box::new(endpoint),
                manual: Vec::new(),
            }),
        );
        Ok(Box::new(Running(self.library.clone())) as Box<dyn Native>)
    }

    /// As [`Self::run`], for a command that must not ask the service.
    fn run_alone(&self, arguments: &[&str], answer: Option<&str>) -> Ran {
        self.run_with(arguments, answer, &|| panic!("the service was asked"))
    }

    fn run_with(&self, arguments: &[&str], answer: Option<&str>, service: Service<'_>) -> Ran {
        let cli = Cli::try_parse_from(["airk", "mcp"].iter().chain(arguments)).unwrap();
        let Command::Mcp { command } = cli.command else {
            panic!("an mcp command");
        };
        let settings = ClientSettings::new(UserEnv {
            home: Some(self.home.path().to_str().unwrap().into()),
            ..UserEnv::default()
        });
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let mut io = Io {
            read_attempt: None,
            stdin: &mut answer.unwrap_or_default().as_bytes(),
            stdout: &mut stdout,
            stderr: &mut stderr,
            full_responses: false,
            window_scope: false,
        };
        let mut cx = Context {
            output: Output::Text,
            native_owner: true,
            io: &mut io,
        };
        TERMINAL.set(Some(answer.is_some()));
        let code = match command {
            McpCommand::Config(command) => config(&mut cx, &settings, service, command),
            McpCommand::Connect(command) => connect(&mut cx, &settings, service, command),
            McpCommand::Disconnect(command) => disconnect(&mut cx, &settings, service, command),
            _ => panic!("a setup command"),
        };
        TERMINAL.set(None);
        let text = |bytes| String::from_utf8(bytes).unwrap();
        (code, text(stdout), text(stderr))
    }

    fn json(&self, arguments: &[&str]) -> (u8, Value) {
        let (code, stdout, stderr) = self.run(&[arguments, &["--json"]].concat(), None);
        assert_eq!(stderr, "", "{arguments:?}");
        (code, serde_json::from_str(&stdout).unwrap())
    }
}

/// The group holds two folders, and agents may read one of them.
#[test]
fn a_connection_is_reviewed_and_then_made() {
    let desk = Desk::new();
    let connect = ["connect", "codex", "--in", "group:Everything"];
    let (code, shown) = desk.json(&[&connect[..], &["--preview"]].concat());
    assert_eq!(code, 0, "{shown}");
    assert!(!desk.codex().exists());
    let data = &shown["data"];
    assert_eq!(
        data["default"],
        json!({"kind": "group", "id": EVERYTHING, "name": "Everything", "folders": 2, "available": 1})
    );
    assert_eq!(data["warnings"], json!(["default_partial"]));
    assert_eq!(data["url"], URL);
    assert_eq!(data["change"], "add");
    let id = data["request_id"].as_str().unwrap();

    let (code, stdout, stderr) = desk.run(&[&connect[..], &["--apply", id]].concat(), None);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let file = desk.codex();
    assert_eq!(
        stdout,
        format!(
            "Codex has AIRK's entry in {}.\nAIRK did not see the client use this. Start a new session in the client to check.\nTest the connection: airk mcp test codex\n",
            shown_path(file.to_str().unwrap())
        )
    );
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains(URL) && text.contains(EVERYTHING), "{text}");
    // Which folders agents may read belongs to the user. AIRK was only asked.
    for method in desk.library.methods.borrow().iter() {
        assert!(["catalog_page", "agent_endpoint"].contains(&method.as_str()));
    }
}

#[test]
fn without_a_review_nothing_starts_and_nothing_changes() {
    let desk = Desk::new();
    for command in [
        &["connect", "codex", "--in", "Docs"][..],
        &["disconnect", "codex"],
    ] {
        let (code, stdout, stderr) = desk.run_alone(command, None);
        assert_eq!((code, stdout.as_str()), (1, ""));
        assert!(stderr.contains("--preview"), "{stderr}");
    }
    let (code, shown, _) = desk.run(&["connect", "codex", "--in", "Docs"], Some("n\n"));
    assert_eq!(code, 1);
    for line in [
        "Starts in      folder \"Docs\"\n",
        "Now: no AIRK entry\n",
        "  url = \"http://127.0.0.1:57429/mcp\"\n",
        "Apply this change? [y/N] ",
    ] {
        assert!(shown.contains(line), "{shown}");
    }
    assert!(!desk.codex().exists());
    assert_eq!(
        desk.run(&["connect", "codex", "--in", "Docs"], Some("y\n"))
            .0,
        0
    );
    assert!(desk.codex().exists());
}

#[test]
fn an_unusable_default_is_refused_and_says_what_to_do() {
    let desk = Desk::new();
    let (code, shown) = desk.json(&["connect", "codex", "--in", "Payments", "--preview"]);
    assert_eq!(code, 1);
    assert_eq!(shown["error"]["code"], "default_unusable");
    let message = shown["error"]["message"].as_str().unwrap();
    assert!(message.contains("\"Payments\""), "{message}");
    assert!(!desk.codex().exists());
}

/// It works while AIRK is stopped, and it does not start AIRK.
#[test]
fn a_disconnect_needs_no_service() {
    let desk = Desk::new();
    fs::write(
        desk.codex(),
        "model = \"o\"\n\n[mcp_servers.airk]\nurl = \"http://127.0.0.1:4433/mcp\"\n",
    )
    .unwrap();
    let (code, shown, stderr) = desk.run_alone(&["disconnect", "codex"], Some("y\n"));
    assert_eq!((code, stderr.as_str()), (0, ""));
    assert!(shown.contains("After: no AIRK entry\n"), "{shown}");
    assert_eq!(
        fs::read_to_string(desk.codex()).unwrap(),
        "model = \"o\"\n\n"
    );
    let (code, shown, _) = desk.run_alone(&["disconnect", "codex", "--preview"], None);
    assert_eq!(code, 0);
    assert!(
        shown.ends_with("Nothing to change. This file has no AIRK entry.\n"),
        "{shown}"
    );
}

#[test]
fn a_file_that_airk_cannot_edit_leads_to_the_text_to_paste() {
    let desk = Desk::new();
    let source = "secret-key = \"secret-value\n";
    fs::write(desk.codex(), source).unwrap();
    let (code, shown) = desk.json(&["connect", "codex", "--in", "Docs", "--preview"]);
    assert_eq!(code, 1);
    assert_eq!(shown["error"]["code"], "client_file_unreadable");
    let hint = format!("airk mcp config codex --in {DOCS}");
    assert_eq!(shown["error"]["hint"], hint);
    assert!(!shown.to_string().contains("secret"), "{shown}");
    assert_eq!(fs::read_to_string(desk.codex()).unwrap(), source);

    // The hint names everything that the user chose, and works as it is.
    let project = desk.home.path().join("my project");
    fs::create_dir_all(project.join(".codex")).unwrap();
    fs::write(project.join(".codex").join("config.toml"), source).unwrap();
    let folder = project.to_str().unwrap();
    let connect = ["connect", "codex", "--in", "Docs", "--project-folder"];
    let (_, shown) = desk.json(&[&connect[..], &[folder, "--preview"]].concat());
    let real = shown_path(project.canonicalize().unwrap().to_str().unwrap());
    let hint = format!("airk mcp config codex --in {DOCS} --project-folder \"{real}\"");
    assert_eq!(shown["error"]["hint"], hint);

    let (code, shown, _) = desk.run(&["config", "codex", "--in", DOCS], None);
    assert_eq!(code, 0);
    assert_eq!(
        shown,
        format!(
            "Add this to {}\n\n[mcp_servers.airk]\nurl = \"http://127.0.0.1:57429/mcp\"\ntool_timeout_sec = 125\n\n[mcp_servers.airk.http_headers]\n\"X-AIRK-Scope\" = \"{DOCS}\"\n\nAIRK did not see the client use this. Start a new session in the client to check.\n",
            shown_path(desk.codex().to_str().unwrap())
        )
    );
    let (_, shown, _) = desk.run(&["config", "claude", "--in", "Docs"], None);
    assert!(
        shown.contains(
            "Or run Claude Code's own command. AIRK does not run it:\n\n  claude mcp add "
        ),
        "{shown}"
    );
    assert_eq!(fs::read_to_string(desk.codex()).unwrap(), source);
}

/// The service, the default search location or what agents may read changes
/// while the user reads the review.
#[test]
fn a_change_during_the_review_needs_a_new_review() {
    for what in ["address", "name", "availability"] {
        let desk = Desk::new();
        let asked = std::cell::Cell::new(0);
        let service = || {
            asked.set(asked.get() + 1);
            let mut url = URL;
            if asked.get() == 2 {
                match what {
                    "address" => url = "http://127.0.0.1:57430/mcp",
                    "name" => desk.library.groups.borrow_mut()[0].name = "Renamed".into(),
                    _ => {
                        let mut all = desk.library.availability.borrow_mut();
                        let mut more = all[0].clone();
                        more.index_id = PAYMENTS.parse().unwrap();
                        all.push(more);
                    }
                }
            }
            desk.answer(url)
        };
        let connect = ["connect", "codex", "--in", EVERYTHING];
        let (code, stdout, stderr) = desk.run_with(&connect, Some("y\n"), &service);
        assert_eq!((code, asked.get()), (1, 2), "{what}: {stdout}{stderr}");
        assert!(
            stderr.contains("Something is different from this review."),
            "{what}: {stderr}"
        );
        assert!(!desk.codex().exists(), "{what}");
    }
}

fn link_project(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    assert!(
        std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(crate::cli::plain(link.to_path_buf()))
            .arg(crate::cli::plain(target.to_path_buf()))
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
fn a_linked_project_is_reviewed_at_its_real_folder() {
    let desk = Desk::new();
    let target = desk.home.path().join("target");
    let link = desk.home.path().join("project-link");
    fs::create_dir(&target).unwrap();
    link_project(&target, &link);
    let arguments = [
        "connect",
        "codex",
        "--in",
        EVERYTHING,
        "--project-folder",
        link.to_str().unwrap(),
    ];
    let (code, text, error) = desk.run(&[arguments.as_slice(), &["--preview"]].concat(), None);
    assert_eq!(code, 0, "{error}");
    assert!(text.contains("resolved from"), "{text}");
    let (code, preview) = desk.json(&[arguments.as_slice(), &["--preview"]].concat());
    let review = &preview["data"];
    assert_eq!(code, 0, "{preview}");
    let real = crate::cli::plain(target.canonicalize().unwrap());
    assert_eq!(review["project_folder"], real.to_str().unwrap());
    let request = review["request_id"].as_str().unwrap();
    let (code, applied) = desk.json(&[arguments.as_slice(), &["--apply", request]].concat());
    assert_eq!(code, 0, "{applied}");
    assert!(target.join(".codex/config.toml").is_file());
    assert!(!desk.codex().exists());
}

#[test]
fn a_changed_project_link_requires_another_review() {
    let desk = Desk::new();
    let first = desk.home.path().join("first");
    let second = desk.home.path().join("second");
    let link = desk.home.path().join("project-link");
    for folder in [&first, &second] {
        fs::create_dir(folder).unwrap();
    }
    link_project(&first, &link);
    let arguments = [
        "connect",
        "codex",
        "--in",
        EVERYTHING,
        "--project-folder",
        link.to_str().unwrap(),
    ];
    let (code, preview) = desk.json(&[arguments.as_slice(), &["--preview"]].concat());
    assert_eq!(code, 0, "{preview}");
    let request = preview["data"]["request_id"].as_str().unwrap();
    #[cfg(unix)]
    fs::remove_file(&link).unwrap();
    #[cfg(windows)]
    fs::remove_dir(&link).unwrap();
    link_project(&second, &link);
    let (code, result) = desk.json(&[arguments.as_slice(), &["--apply", request]].concat());
    assert_eq!(code, 1, "{result}");
    assert_eq!(result["error"]["code"], "review_changed");
    assert!(!first.join(".codex").exists());
    assert!(!second.join(".codex").exists());
}

#[test]
fn a_link_below_the_resolved_project_is_still_refused() {
    let desk = Desk::new();
    let target = desk.home.path().join("target");
    let outside = desk.home.path().join("outside");
    let link = desk.home.path().join("project-link");
    fs::create_dir(&target).unwrap();
    fs::create_dir(&outside).unwrap();
    link_project(&target, &link);
    link_project(&outside, &target.join(".codex"));
    let (code, preview) = desk.json(&[
        "connect",
        "codex",
        "--in",
        EVERYTHING,
        "--project-folder",
        link.to_str().unwrap(),
        "--preview",
    ]);
    assert_eq!(code, 1, "{preview}");
    assert!(!outside.join("config.toml").exists());
}

/// A folder name can hold characters that would forge a line of the review.
#[test]
fn the_review_shows_a_path_on_one_line() {
    let mut change = ClientChange {
        action: ClientAction::Connect,
        client: Client::Codex,
        scope: airk_core::agent_clients::Scope::User,
        project_folder: None,
        file: "/home/ada\nNothing to change.\u{202e}/config.toml".into(),
        file_exists: true,
        chosen_by: FileChosenBy::CodexHome,
        server_key: None,
        url: None,
        default: None,
        change: EntryChange::Add,
        before: None,
        after: None,
        warnings: Vec::new(),
        other_entries: Vec::new(),
    };
    change
        .other_entries
        .push(airk_core::agent_clients::setup::OtherEntry {
            file: change.file.clone(),
            container_path: Vec::new(),
            server_key: "airk".into(),
        });
    let shown = "/home/ada\\u{a}Nothing to change.\\u{202e}/config.toml";
    for text in [review_text(&change, None), result_text(&change, false)] {
        assert!(text.contains(shown), "{text}");
        assert!(!text.contains("\nNothing to change."), "{text}");
        assert!(!text.contains('\u{202e}'), "{text}");
    }
    assert_eq!(argument(Path::new("/a b/c")), "\"/a b/c\"");
    assert_eq!(argument(Path::new("/a\n b")), "PATH");
    assert_eq!(argument(Path::new("/$(x)")), "PATH");
}

#[test]
fn setup_json_flag_and_review_modes_are_closed() {
    use clap::error::ErrorKind;
    let parse = |flags: &[&str]| {
        Cli::try_parse_from(["airk", "mcp"].into_iter().chain(flags.iter().copied()))
    };
    for subcommand in [
        &["status"][..],
        &["config", "codex"],
        &["connect", "codex", "--in", DOCS, "--preview"],
        &["disconnect", "codex", "--preview"],
    ] {
        assert!(
            matches!(parse(&[subcommand, &["--setup"]].concat()), Err(error)
            if error.kind() == ErrorKind::MissingRequiredArgument)
        );
        assert!(
            parse(&[subcommand, &["--setup", "--json"]].concat()).is_ok(),
            "{subcommand:?}"
        );
    }
    let conflicting = [
        "connect",
        "codex",
        "--in",
        DOCS,
        "--setup",
        "--json",
        "--preview",
        "--apply",
        "id",
    ];
    assert!(
        matches!(parse(&conflicting), Err(error) if error.kind() == ErrorKind::ArgumentConflict)
    );

    let desk = Desk::new();
    for command in [
        &["connect", "codex", "--in", DOCS][..],
        &["disconnect", "codex"],
    ] {
        let (code, stdout, stderr) =
            desk.run_alone(&[command, &["--setup", "--json"]].concat(), None);
        assert_ne!(code, 0);
        assert!(stderr.is_empty());
        let result: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(result["error"]["code"], "review_required");
    }
    assert!(!desk.codex().exists());
}

#[test]
fn setup_conflicts_with_a_project_folder() {
    use clap::error::ErrorKind;
    for command in [
        &["config", "codex"][..],
        &["connect", "codex", "--in", DOCS, "--preview"],
        &["disconnect", "codex", "--preview"],
    ] {
        let args = [
            &["airk", "mcp"][..],
            command,
            &["--setup", "--json", "--project-folder", "."],
        ]
        .concat();
        assert!(
            matches!(Cli::try_parse_from(args), Err(error) if error.kind() == ErrorKind::ArgumentConflict)
        );
    }
}

#[test]
fn setup_refuses_a_file_changed_after_the_review() {
    let desk = Desk::new();
    let command = ["connect", "codex", "--in", DOCS, "--setup"];
    fs::write(desk.codex(), "# Original settings\n").unwrap();
    let (status, review) = desk.json(&[&command[..], &["--preview"]].concat());
    assert_eq!(status, 0, "{review}");
    let id = review["data"]["request_id"].as_str().unwrap();
    assert_eq!(review["data"]["change"], "add");
    let changed = "# A new line in the same settings file\n";
    fs::write(desk.codex(), changed).unwrap();
    let (status, refused) = desk.json(&[&command[..], &["--apply", id]].concat());
    assert_ne!(status, 0, "{refused}");
    assert_eq!(refused["error"]["code"], "review_changed", "{refused}");
    assert_eq!(fs::read_to_string(desk.codex()).unwrap(), changed);
}
