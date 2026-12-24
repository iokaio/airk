// SPDX-License-Identifier: Apache-2.0
//! The commands against a private home folder. What the operation itself
//! guarantees is tested beside it, in `airk_ipc::personal_skills`.
use super::{
    super::{super::Cli, tests::TERMINAL},
    *,
};
use crate::{
    cli::{Command, CommandService, Io, Output},
    contract::literal::hidden,
};
use airk_ipc::test_support::PrivateTempDir;
use clap::Parser;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};

struct Desk {
    root: PrivateTempDir,
}

/// What one command line did: its exit code, stdout and stderr.
type Ran = (u8, String, String);

impl Desk {
    fn new() -> Self {
        let root = PrivateTempDir::new().unwrap();
        for folder in ["home", "state"] {
            airk_ipc::endpoint::prepare_root(&root.path().join(folder)).unwrap();
        }
        Self { root }
    }

    fn home(&self) -> PathBuf {
        self.root.path().join("home")
    }

    /// Codex' personal folder in the private home.
    fn folder(&self) -> PathBuf {
        self.home().join(".agents").join("skills")
    }

    /// Run `airk skills <arguments>`. With `answer` a terminal is there and
    /// types it.
    fn run(&self, arguments: &[&str], answer: Option<&str>) -> Ran {
        run_with(
            arguments,
            answer,
            Some(self.root.path().join("state")),
            &|| Ok(Profile::private(self.home())),
        )
    }

    /// The document of a run with `--json`.
    fn json(&self, arguments: &[&str]) -> (u8, Value) {
        let (code, stdout, stderr) = self.run(&[arguments, &["--json"]].concat(), None);
        assert_eq!(stderr, "", "{arguments:?}");
        (code, serde_json::from_str(&stdout).unwrap())
    }

    /// The request ID of a preview, which must not write.
    fn preview(&self, arguments: &[&str]) -> String {
        let before = files(&self.home());
        let (code, shown) = self.json(&[arguments, &["--preview"]].concat());
        assert_eq!(code, 0, "{shown}");
        assert_eq!(files(&self.home()), before);
        shown["data"]["request_id"].as_str().unwrap().to_owned()
    }
}

fn run_with(
    arguments: &[&str],
    answer: Option<&str>,
    control: Option<PathBuf>,
    profile: &dyn Fn() -> Result<Profile, SkillRefusal>,
) -> Ran {
    let cli = Cli::try_parse_from(["airk", "skills"].iter().chain(arguments)).unwrap();
    let Command::Skills { command } = cli.command else {
        panic!("a skills command");
    };
    let selection = Selection {
        control,
        project: None,
        root: ".".into(),
        data_dir: None,
        collection: "default".into(),
        service: CommandService::default(),
        arguments: Vec::new().into(),
    };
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
    let code = run_for(&mut cx, &selection, command, profile);
    TERMINAL.set(None);
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (code, text(stdout), text(stderr))
}

/// Run a command that must not ask for the profile or an installation.
fn run_alone(arguments: &[&str]) -> Ran {
    run_with(arguments, None, None, &|| {
        panic!("the profile was asked for")
    })
}

#[test]
fn personal_skill_operations_are_not_mcp_commands() {
    for operation in [
        "skills.list",
        "skills.preview",
        "skills.apply",
        "skills.compare",
    ] {
        let error = Cli::try_parse_from(["airk", "mcp", "call", operation])
            .err()
            .expect("the call needs its input");
        assert_eq!(
            error.kind(),
            clap::error::ErrorKind::MissingRequiredArgument
        );

        let cli = Cli::try_parse_from(["airk", "mcp", "call", operation, "--input", "-"]).unwrap();
        let Command::Mcp {
            command: super::super::mcp::McpCommand::Call { tool, .. },
        } = cli.command
        else {
            panic!("expected a parsed MCP call");
        };
        let refused = airk_core::agent_tools::accept(&tool, &Default::default()).unwrap_err();
        assert_eq!(refused.code, "unknown_tool");
    }
}

/// Every file below `root`, by its path with `/`.
fn files(root: &Path) -> Vec<(String, Vec<u8>)> {
    let (mut found, mut folders) = (Vec::new(), vec![root.to_path_buf()]);
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let name = path.strip_prefix(root).unwrap().to_str().unwrap();
                found.push((name.replace('\\', "/"), fs::read(&path).unwrap()));
            }
        }
    }
    found.sort();
    found
}

#[test]
fn the_catalog_needs_no_installation_and_no_profile() {
    let (code, stdout, _) = run_alone(&["list", "--json"]);
    let shown: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!((code, &shown["command"]), (0, &json!("skills list")));
    assert_eq!(shown["data"]["release"], env!("CARGO_PKG_VERSION"));
    let skills = shown["data"]["skills"].as_array().unwrap();
    let review = skills
        .iter()
        .find(|skill| skill["name"] == "airk-review")
        .unwrap();
    assert_eq!(review["recommended"], true);
    assert!(review.get("guide").is_none() && review["files"][0].get("text").is_none());

    let (code, text, _) = run_alone(&["list"]);
    assert_eq!(code, 0);
    for skill in skills {
        assert!(text.contains(skill["name"].as_str().unwrap()));
    }

    let (_, stdout, _) = run_alone(&["show", "airk-review", "--guide", "--json"]);
    let guide: Value = serde_json::from_str(&stdout).unwrap();
    let (code, text, _) = run_alone(&["show", "airk-review", "--guide"]);
    assert_eq!(code, 0);
    assert_eq!(guide["data"]["name"], "airk-review");
    assert_eq!(guide["data"]["guide"], text);
    assert!(guide["data"]["requirements"]["tools"].is_array());

    let (code, text, _) = run_alone(&["show", "airk-review"]);
    assert_eq!(code, 0);
    assert!(text.contains("SKILL.md") && text.contains("--guide"));
}

/// The files that `show --files` prints are those that `install` writes, so a
/// copy by hand is a complete one.
#[test]
fn the_shown_files_are_the_installed_ones() {
    let desk = Desk::new();
    let (_, shown) = desk.json(&["show", "airk-plan", "--files"]);
    let mut expected: Vec<_> = shown["data"]["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| {
            let text = file["text"].as_str().unwrap().as_bytes().to_vec();
            assert_eq!(file["bytes"], text.len());
            let path = file["path"].as_str().unwrap();
            (format!("airk-plan/{path}"), text)
        })
        .collect();
    expected.sort();
    assert!(expected.len() > 1);
    let (code, _, _) = desk.run(&["install", "codex", "airk-plan"], Some("y\n"));
    assert_eq!(code, 0);
    assert_eq!(files(&desk.folder()), expected);
}

#[test]
fn a_name_that_is_no_skill_exits_2_without_repeating_it() {
    for (name, code) in [
        ("airk-unknown", "skill_name_unknown"),
        ("../private/notes", "skill_name_invalid"),
    ] {
        for command in [&["show"][..], &["guide", "other"]] {
            let line = [command, &[name, "--json"]].concat();
            let (exit, stdout, _) = run_alone(&line);
            let shown: Value = serde_json::from_str(&stdout).unwrap();
            assert_eq!((exit, &shown["error"]["code"]), (2, &json!(code)));
            assert!(!stdout.contains(name), "{stdout}");
        }
        let desk = Desk::new();
        let (exit, shown) = desk.json(&["install", "codex", name, "--preview"]);
        assert_eq!((exit, &shown["error"]["code"]), (2, &json!(code)));
        assert!(!shown.to_string().contains(name), "{shown}");
    }
    let twice = ["install", "codex", "airk-plan", "airk-plan", "--preview"];
    let (exit, shown) = Desk::new().json(&twice);
    assert_eq!(
        (exit, &shown["error"]["code"]),
        (2, &json!("skill_selection_invalid"))
    );
}

#[test]
fn a_line_names_one_client_and_one_selection() {
    let parses = |line: &[&str]| Cli::try_parse_from(["airk", "skills"].iter().chain(line)).is_ok();
    for good in [
        &["install", "codex", "--all"][..],
        &["update", "claude", "--recommended", "--preview"],
        &["remove", "vscode", "airk-plan", "airk-review"],
        &["list", "--client", "grok", "--shared"],
        &["guide", "antigravity", "airk-plan"],
        &["guide", "other"],
    ] {
        assert!(parses(good), "{good:?}");
    }
    for bad in [
        &["install", "codex"][..],
        &["install", "--all"],
        &["install", "codex", "--all", "--recommended"],
        &["install", "codex", "--all", "airk-plan"],
        &["install", "gemini", "--all"],
        &["install", "other", "--all"],
        &["install", "codex", "--all", "--preview", "--apply", "skl_1"],
        &["remove", "codex", "--all", "--confirm", "codex"],
        &["install", "codex", "--all", "--path", "."],
        &["list", "--shared"],
        &["show"],
        &["show", "airk-plan", "--guide", "--files"],
    ] {
        assert!(!parses(bad), "{bad:?}");
    }
}

#[test]
fn a_script_previews_applies_and_removes_exactly_what_it_reviewed() {
    let desk = Desk::new();
    let install = ["install", "codex", "airk-plan", "airk-review"];

    let (code, refused) = desk.json(&install);
    assert_eq!(
        (code, &refused["error"]["code"]),
        (1, &json!("review_required"))
    );
    let id = desk.preview(&install);
    assert!(!desk.folder().exists());

    // The ID belongs to this selection.
    let (code, refused) = desk.json(&["install", "codex", "airk-plan", "--apply", &id]);
    assert_eq!(
        (code, &refused["error"]["code"]),
        (1, &json!("review_changed"))
    );
    assert!(!desk.folder().exists());
    let (code, refused) = desk.json(&["install", "codex", "--all", "--apply", "req_01"]);
    assert_eq!(
        (code, &refused["error"]["code"]),
        (2, &json!("invalid_request_id"))
    );

    let apply = [&install[..], &["--apply", &id]].concat();
    let (code, done) = desk.json(&apply);
    assert_eq!((code, &done["ok"]), (0, &json!(true)), "{done}");
    assert_eq!(done["data"]["counts"]["installed"], 2);
    assert_eq!(done["data"]["complete"], true);
    let installed = files(&desk.folder());
    assert!(
        installed
            .iter()
            .any(|(path, _)| path == "airk-review/SKILL.md")
    );

    // After a lost reply the same line succeeds and writes nothing.
    let (code, again) = desk.json(&apply);
    assert_eq!(
        (code, &again["data"]["counts"]["unchanged"]),
        (0, &json!(2))
    );
    assert_eq!(files(&desk.folder()), installed);

    let (code, found) = desk.json(&["list", "--client", "codex"]);
    assert_eq!(code, 0);
    let row = found["data"]["skills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "airk-review")
        .unwrap();
    assert_eq!(
        (&row["state"], &row["managed"]),
        (&json!("current"), &json!(true))
    );

    let remove = ["remove", "codex", "--all"];
    let id = desk.preview(&remove);
    for confirm in [&[][..], &["--confirm", "claude"]] {
        let line = [&remove[..], &["--apply", &id], confirm].concat();
        let (code, refused) = desk.json(&line);
        assert_eq!(
            (code, &refused["error"]["code"]),
            (1, &json!("confirmation_mismatch"))
        );
        assert_eq!(files(&desk.folder()), installed);
    }
    let line = [&remove[..], &["--apply", &id, "--confirm", "codex"]].concat();
    let (code, done) = desk.json(&line);
    assert_eq!((code, &done["data"]["counts"]["removed"]), (0, &json!(2)));
    assert_eq!(files(&desk.folder()), []);
}

#[test]
fn list_and_review_keep_other_folders_in_json_only() {
    let desk = Desk::new();
    let copy = desk.folder().join("airk-navigate");
    fs::create_dir_all(&copy).unwrap();
    // VS Code also reads Claude's folder, but this file blocks the path.
    fs::write(desk.home().join(".claude"), "occupied").unwrap();
    for args in [
        &["list", "--client", "vscode"][..],
        &["install", "vscode", "airk-navigate", "--preview"],
    ] {
        let (code, reply) = desk.json(args);
        assert_eq!(code, 0, "{reply}");
        let data = &reply["data"];
        let row = if args[0] == "list" {
            &data["skills"][0]
        } else {
            &data["changes"][0]["skill"]
        };
        assert_eq!(row["other_copies"][0]["path"], json!(copy));
        assert_eq!(
            data["destination"]["not_checked"].as_array().unwrap().len(),
            1
        );
        let (code, text, _) = desk.run(args, None);
        assert_eq!(code, 0, "{text}");
        assert!(text.contains("airk-navigate") && text.contains("Also read by"));
        for hidden in ["Second copy", "Not checked", ".agents", ".claude"] {
            assert!(!text.contains(hidden), "{text}");
        }
    }
}

#[test]
fn a_person_sees_the_change_and_decides() {
    let desk = Desk::new();
    let install = ["install", "codex", "airk-review"];
    let (code, shown, error) = desk.run(&install, Some("n\n"));
    assert_eq!(code, 1);
    assert!(error.contains("Nothing was changed."), "{error}");
    for part in [
        "Codex",
        desk.folder().to_str().unwrap(),
        "Install        airk-review",
        "Other programs may read it too",
        "[y/N]",
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    assert!(!desk.folder().exists());

    let (code, shown, _) = desk.run(&install, Some("y\n"));
    assert_eq!(code, 0, "{shown}");
    assert!(shown.contains("1 installed    MCP settings unchanged"));
    assert!(shown.contains("AIRK cannot see whether Codex found the skills"));

    // Nothing is left to approve, so nothing is asked.
    let (code, shown, _) = desk.run(&install, Some(""));
    assert_eq!(code, 0, "{shown}");
    assert!(!shown.contains("[y/N]") && shown.contains("1 unchanged"));

    // A removal wants the client's name.
    let remove = ["remove", "codex", "airk-review"];
    let (code, shown, _) = desk.run(&remove, Some("y\n"));
    assert_eq!(code, 1);
    assert!(shown.contains("Type \"codex\""), "{shown}");
    assert!(desk.folder().join("airk-review/SKILL.md").exists());
    let (code, shown, _) = desk.run(&remove, Some("codex\n"));
    assert_eq!(code, 0, "{shown}");
    assert!(shown.contains("1 removed") && !shown.contains("found the skills"));
    assert!(!desk.folder().join("airk-review").exists());
}

/// A folder of the user stays. The command says so and fails, and the other
/// skill is installed.
/// Both sides are the exact bytes, and a name that AIRK does not know opens
/// nothing.
#[test]
fn a_comparison_shows_both_sides_and_changes_nothing() {
    let desk = Desk::new();
    let (code, missing) = desk.json(&["compare", "codex", "airk-review"]);
    assert_eq!(code, 0, "{missing}");
    assert_eq!(missing["data"]["skill"]["state"], "missing");
    let id = desk.preview(&["install", "codex", "airk-review"]);
    let (code, _) = desk.json(&["install", "codex", "airk-review", "--apply", &id]);
    assert_eq!(code, 0);
    let folder = desk.folder().join("airk-review");
    let released = fs::read_to_string(folder.join("SKILL.md")).unwrap();
    fs::write(folder.join("SKILL.md"), "My words\n").unwrap();
    fs::write(folder.join("notes.md"), "My notes\n").unwrap();
    fs::create_dir(desk.folder().join("mine")).unwrap();
    let before = files(&desk.home());

    let (code, found) = desk.json(&["compare", "codex", "airk-review"]);
    assert_eq!(code, 0, "{found}");
    assert_eq!(found["command"], "skills compare");
    let of = |path: &str| {
        let mut rows = found["data"]["files"].as_array().unwrap().iter();
        rows.find(|row| row["path"] == path).unwrap().clone()
    };
    assert_eq!(of("SKILL.md")["release_text"], released);
    assert_eq!(of("SKILL.md")["local_text"], "My words\n");
    assert_eq!(of("SKILL.md")["state"], "changed");
    assert_eq!(of("notes.md")["local_text"], "My notes\n");
    assert_eq!(of("notes.md")["state"], "extra");
    let (code, text, _) = desk.run(&["compare", "codex", "airk-review"], None);
    assert_eq!(code, 0);
    assert!(text.contains("changed after AIRK installed it"), "{text}");
    assert!(text.contains("notes.md"), "{text}");
    assert!(!text.contains("My notes"), "{text}");

    let (code, refused) = desk.json(&["compare", "codex", "mine"]);
    assert_eq!((code, &refused["ok"]), (2, &json!(false)), "{refused}");
    assert_eq!(refused["error"]["code"], "skill_name_unknown");
    assert_eq!(files(&desk.home()), before);
}

#[test]
fn an_incomplete_change_fails_with_every_outcome() {
    let desk = Desk::new();
    let own = desk.folder().join("airk-review").join("SKILL.md");
    fs::create_dir_all(own.parent().unwrap()).unwrap();
    fs::write(&own, "my own review notes").unwrap();
    let install = ["install", "codex", "airk-plan", "airk-review"];

    let id = desk.preview(&install);
    let (code, done) = desk.json(&[&install[..], &["--apply", &id]].concat());
    assert_eq!((code, &done["ok"]), (1, &json!(false)));
    assert_eq!(done["error"]["code"], "skills_incomplete");
    assert_eq!(done["error"]["hint"], "airk skills list --client codex");
    let outcomes: Vec<_> = done["data"]["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["skill"]["name"].clone(), row["outcome"].clone()))
        .collect();
    assert_eq!(
        json!(outcomes),
        json!([["airk-plan", "installed"], ["airk-review", "kept"]])
    );
    assert_eq!(fs::read_to_string(&own).unwrap(), "my own review notes");

    // A person gets the outcomes too, not only the failure.
    let (code, shown, error) = desk.run(&install, Some(""));
    assert_eq!(code, 1);
    assert!(error.contains("Not every selected skill"), "{error}");
    assert!(
        shown.contains("  airk-review         left alone: a folder"),
        "{shown}"
    );
    assert_eq!(fs::read_to_string(&own).unwrap(), "my own review notes");
}

#[test]
fn the_steps_by_hand_name_the_folder_of_each_client_and_write_nothing() {
    let desk = Desk::new();
    for (client, folder) in [
        ("codex", ".agents/skills"),
        ("claude", ".claude/skills"),
        ("vscode", ".copilot/skills"),
        ("copilot", ".copilot/skills"),
        ("grok", ".grok/skills"),
        ("antigravity", ".gemini/config/skills"),
    ] {
        let (code, shown) = desk.json(&["guide", client, "airk-review"]);
        assert_eq!(code, 0, "{shown}");
        let path = folder
            .split('/')
            .fold(desk.home(), |path, part| path.join(part));
        assert_eq!(shown["data"]["path"], path.to_str().unwrap());
        let steps = shown["data"]["instructions"].as_str().unwrap();
        let skill = path.join("airk-review");
        assert!(steps.contains(skill.to_str().unwrap()), "{steps}");
        for part in [
            "keep your own changes and other files",
            "Copy only the files",
            "airk skills show airk-review --files",
            "If you may not write there",
            "airk skills show airk-review --guide",
        ] {
            assert!(steps.contains(part), "{part}: {steps}");
        }
    }
    assert_eq!(files(&desk.home()), []);
    let (code, refused) = desk.json(&["guide", "claude", "--shared"]);
    assert_eq!(
        (code, &refused["error"]["code"]),
        (2, &json!("skill_shared_unsupported"))
    );

    let (code, stdout, _) = run_alone(&["guide", "other", "--json"]);
    let shown: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!((code, &shown["data"]["path"]), (0, &Value::Null));
    let (code, _, _) = run_alone(&["guide", "other", "--shared"]);
    assert_eq!(code, 2);

    // A folder that no operation accepts is not a place to copy to either.
    let (code, stdout, _) = run_with(&["guide", "claude", "--json"], None, None, &|| {
        Ok(Profile::private(desk.home()).with_claude_config_dir("relative".into()))
    });
    let refused: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(
        (code, &refused["error"]["code"]),
        (1, &json!("skill_folder_invalid"))
    );
}

#[test]
fn a_leftover_is_always_shown_and_its_advice_depends_on_a_running_program() {
    let paths = ["/home/ada/.agents/.airk-skills-0123".to_owned()];
    let text = left_text(false, &paths);
    assert!(text.contains(&paths[0]));
    assert!(text.contains(
        "It can hold copies of skills that AIRK moved there. Look into it before you delete it."
    ));
    let text = left_text(true, &paths);
    assert!(text.contains(&paths[0]) && !text.contains("delete"));

    // What a result names stays, whatever a later look finds.
    let desk = Desk::new();
    let personal = PersonalSkills::of_release(
        Profile::private(desk.home()),
        desk.root.path().join("state"),
    );
    let folder = SkillFolder {
        client: SkillClient::Codex,
        shared: false,
    };
    assert_eq!(personal.inventory(folder).unwrap().left_behind, [""; 0]);
    assert!(left_behind(&personal, folder, &paths).contains(&paths[0]));
}

/// A line break, an escape sequence and a direction mark, as far as a file name
/// of the system can have them.
const HOSTILE: &str = if cfg!(windows) {
    "a\u{202e}b"
} else {
    "a\n\u{1b}[2K\u{202e}b"
};

fn has_hidden(text: &str) -> bool {
    text.chars().any(|c| c != '\n' && hidden(c))
}

/// Names of the user cannot forge or hide a line in what a person approves or
/// reads, and JSON has them exactly.
#[test]
fn names_of_the_user_are_shown_with_escapes() {
    let desk = Desk::new();
    let home = desk.home().join(HOSTILE);
    airk_ipc::endpoint::prepare_root(&home).unwrap();
    let run = |arguments: &[&str], answer| {
        run_with(
            arguments,
            answer,
            Some(desk.root.path().join("state")),
            &|| Ok(Profile::private(home.clone())),
        )
    };
    let (code, installed, _) = run(&["install", "codex", "airk-plan"], Some("y\n"));
    assert_eq!(code, 0, "{installed}");
    let own = format!("own{HOSTILE}.md");
    fs::write(home.join(".agents/skills/airk-plan").join(&own), "mine").unwrap();
    let shown = format!("({} extra)", literal(&own));

    let install = ["install", "codex", "airk-plan", "airk-review"];
    let (code, applied, _) = run(&install, Some("y\n"));
    assert_eq!(code, 1);
    let (review, result) = applied.split_once("[y/N]").unwrap();
    let (_, listed, _) = run(&["list", "--client", "codex"], None);
    let (_, guide, _) = run(&["guide", "codex", "airk-plan"], None);
    for text in [review, result, &listed, &guide] {
        assert!(text.contains(r"a\u{") && !has_hidden(text), "{text:?}");
    }
    for text in [review, result, &listed] {
        let line = text.lines().find(|line| line.contains("airk-plan"));
        assert!(line.unwrap().contains(&shown), "{text}");
    }

    let gone = home.join("gone");
    let (code, _, error) = run_with(
        &["list", "--client", "codex"],
        None,
        Some(desk.root.path().join("state")),
        &|| Ok(Profile::private(gone.clone())),
    );
    assert_eq!((code, error.lines().count()), (1, 1), "{error:?}");
    assert!(
        error.contains(r"\u{202e}") && !has_hidden(&error),
        "{error:?}"
    );

    let (_, json, _) = run(&["list", "--client", "codex", "--json"], None);
    assert!(!has_hidden(&json) && json.contains(r"\u202e"), "{json:?}");
    let json: Value = serde_json::from_str(&json).unwrap();
    let rows = json["data"]["skills"].as_array().unwrap();
    let plan = rows.iter().find(|row| row["name"] == "airk-plan").unwrap();
    assert_eq!(plan["files"][0]["path"], own);
    #[cfg(windows)]
    assert_eq!(shown_place(r"\\?\C:\Users\ada b"), r"C:\Users\ada b");
}

/// The texts of the release are printed as they are, so none may have a
/// character that a terminal obeys or hides.
#[test]
fn the_catalog_has_no_hidden_character() {
    fn check(value: &Value) {
        match value {
            Value::String(text) => assert!(!has_hidden(text), "{text:?}"),
            Value::Array(items) => items.iter().for_each(check),
            Value::Object(members) => members.values().for_each(check),
            _ => {}
        }
    }
    check(&serde_json::to_value(catalog()).unwrap());
    for skill in &catalog().skills {
        assert!(!has_hidden(&skill.guide), "{}", skill.name);
        for file in &skill.files {
            assert!(!has_hidden(&file.text), "{} {}", skill.name, file.path);
        }
    }
}

/// `text` tells what `result` holds: the folder, the outcome and error of each
/// skill, and what was left behind.
fn assert_tells(text: &str, result: &Value) {
    let place = shown_place(result["destination"]["path"].as_str().unwrap());
    let (top, rows) = text.split_once(&place).unwrap();
    assert!(top.contains("MCP settings unchanged"));
    let results = result["results"].as_array().unwrap();
    for (row, line) in results.iter().zip(rows.lines().skip(1)) {
        let outcome = match row["outcome"].as_str().unwrap() {
            "kept" => "left alone",
            "pending" => "not attempted",
            same => same,
        };
        let expected = format!("  {:<20}{outcome}", row["skill"]["name"].as_str().unwrap());
        assert!(line.starts_with(&expected), "{line} is not {expected}");
        if let Some(message) = row["error"]["message"].as_str() {
            assert!(line.ends_with(&visible(message)), "{line}");
        }
    }
    for path in result["left_behind"].as_array().unwrap() {
        assert!(
            text.contains(&shown_place(path.as_str().unwrap())),
            "{text}"
        );
    }
}

#[test]
fn a_result_has_a_line_for_every_outcome() {
    let row = |name: &str, state: &str| {
        json!({
            "name": name, "recommended": true, "state": state, "managed": false,
            "files": [], "other_copies": [],
        })
    };
    let error = |code: &str| json!({"code": code, "message": "own\n\u{1b}[2K\u{202e}notes", "retryable": false});
    let result = json!({
        "action": "install",
        "release": "1.10.0",
        "destination": {
            "client": "codex", "shared": false, "path": "/home/ada\n/.agents/skills",
            "chosen_by": "default", "exists": true, "readers": ["codex"], "not_checked": [],
        },
        "results": [
            {"outcome": "installed", "skill": row("airk-a", "current")},
            {"outcome": "installed", "error": error("skill_not_durable"), "skill": row("airk-b", "current")},
            {"outcome": "unchanged", "skill": row("airk-c", "current")},
            {"outcome": "kept", "skill": row("airk-d", "conflicting")},
            {"outcome": "failed", "error": error("skill_changed"), "skill": row("airk-e", "missing")},
            {"outcome": "pending", "skill": row("airk-f", "missing")},
        ],
        "counts": {
            "installed": 2, "updated": 0, "removed": 0, "unchanged": 1, "kept": 1,
            "failed": 1, "pending": 1,
        },
        "complete": false,
        "left_behind": ["/home/ada/.agents/.airk-skills-0123"],
        "checks": {
            "files": "needs_review", "client_discovery": "not_observed",
            "verified_read": "not_observed",
        },
    });
    let native: SkillResult = serde_json::from_value(result.clone()).unwrap();
    for running in [false, true] {
        let text = result_text(&native) + &left_text(running, &native.left_behind);
        assert_tells(&text, &result);
        assert!(!has_hidden(&text), "{text:?}");
    }
}

/// An apply with an ID shows a person what a script gets.
#[test]
fn an_apply_with_an_id_shows_the_same_as_json() {
    let install = ["install", "codex", "airk-plan", "airk-review"];
    let ran = [&[][..], &["--json"]].map(|format| {
        let desk = Desk::new();
        let id = desk.preview(&install);
        let (code, shown, error) =
            desk.run(&[&install[..], &["--apply", &id], format].concat(), None);
        assert_eq!((code, &*error), (0, ""), "{shown}");
        (desk, shown)
    });
    let [(desk, text), (_, json)] = &ran;
    let mut result = serde_json::from_str::<Value>(json).unwrap()["data"].take();
    result["destination"]["path"] = desk.folder().to_str().unwrap().into();
    assert_tells(text, &result);
    assert_eq!(result["results"].as_array().unwrap().len(), 2);
}

/// The records in a state folder prove what AIRK installed, so nobody chooses
/// that folder.
#[test]
fn a_state_folder_on_the_command_line_is_refused_before_it_is_opened() {
    let root = tempfile::tempdir().unwrap();
    let state = root.path().join("state");
    for line in [
        &["list", "--client", "codex"][..],
        &["compare", "codex", "airk-review"],
        &["install", "codex", "--all"],
        &["update", "codex", "--all", "--preview"],
        &["remove", "codex", "--all", "--apply", "skl_1"],
    ] {
        let state = ["--service-runtime-dir", state.to_str().unwrap()];
        let (code, shown) = run_program(&[line, &state].concat());
        assert_eq!((code, &shown["error"]["code"]), (2, &json!("usage")));
    }
    assert!(!state.exists());
}

/// Run the command as the program does.
fn run_program(arguments: &[&str]) -> (u8, Value) {
    let line = ["airk", "skills"]
        .iter()
        .chain(arguments)
        .chain(&["--json"])
        .map(Into::into)
        .collect();
    let mut stdout = Vec::new();
    let mut io = Io {
        read_attempt: None,
        stdin: &mut std::io::empty(),
        stdout: &mut stdout,
        stderr: &mut std::io::sink(),
        full_responses: false,
        window_scope: false,
    };
    let code = crate::cli::run(line, &mut io);
    (code, serde_json::from_slice(&stdout).unwrap())
}

/// A test build refuses to look for the account's profile folder, so no test
/// can reach a real one.
#[test]
fn a_test_build_never_opens_the_real_profile() {
    for line in [
        &["list", "--client", "codex"][..],
        &["guide", "codex"],
        &["install", "codex", "--all", "--preview"],
        &["remove", "claude", "--all", "--preview"],
    ] {
        let (code, shown) = run_program(line);
        assert_eq!(code, 1);
        assert_eq!(shown["error"]["code"], "skill_folder_unavailable");
    }
}
