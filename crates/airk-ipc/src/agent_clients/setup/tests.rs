// SPDX-License-Identifier: Apache-2.0
//! Reviewed changes in private client folders. Every expected file is written
//! out here.
use super::*;
use crate::agent_clients::{io::with_before_publish, tests::support};
use airk_core::agent_clients::setup::LocationKind;
use std::{fs, path::PathBuf};

const URL: &str = "http://127.0.0.1:57429/mcp";
const NOW: u64 = 1_800_000_000_000;
const ALL: [Client; 6] = [
    Client::Codex,
    Client::Claude,
    Client::Vscode,
    Client::Copilot,
    Client::Grok,
    Client::Antigravity,
];

/// One private home for all clients. Nothing of the account is read.
struct Home {
    folder: tempfile::TempDir,
    settings: ClientSettings,
}

impl Home {
    fn new() -> Self {
        Self::with(|_, _| {})
    }

    fn with(change: impl FnOnce(&Path, &mut UserEnv)) -> Self {
        let folder = support::folder();
        let text = |parts: &[&str]| {
            let root = folder.path().to_owned();
            let path = parts.iter().fold(root, |path, part| path.join(part));
            Some(path.to_str().unwrap().to_owned())
        };
        let mut env = UserEnv {
            home: text(&[]),
            appdata: text(&["AppData", "Roaming"]),
            xdg_config_home: text(&[".config"]),
            ..UserEnv::default()
        };
        change(folder.path(), &mut env);
        let home = Self {
            settings: ClientSettings::new(env),
            folder,
        };
        for client in ALL {
            fs::create_dir_all(home.file(client).parent().unwrap()).unwrap();
        }
        home
    }

    fn file(&self, client: Client) -> PathBuf {
        self.settings.file(client, None).unwrap().path
    }

    fn review(&self, request: &Request) -> Result<ClientReview, SetupRefusal> {
        self.settings.preview(request, NOW)
    }

    fn approve(&self, request: &Request) -> ClientResult {
        let review = self.review(request).unwrap();
        self.settings
            .apply(request, &review.request_id, NOW + 1)
            .unwrap_or_else(|refusal| panic!("{refusal:?}"))
    }
}

fn location() -> DefaultLocation {
    DefaultLocation {
        kind: LocationKind::Folder,
        id: "0123456789abcdef0123456789abcdef".into(),
        name: "Notes".into(),
        folders: 1,
        available: 1,
    }
}

fn connect(client: Client) -> Request {
    Request {
        client,
        project: None,
        connect: Some(Connection {
            url: URL.into(),
            default: location(),
        }),
    }
}

fn disconnect(client: Client) -> Request {
    Request {
        client,
        project: None,
        connect: None,
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

/// The complete file of a client that had none.
fn new_file(client: Client) -> &'static str {
    match client {
        Client::Codex => concat!(
            "[mcp_servers.airk]\n",
            "url = \"http://127.0.0.1:57429/mcp\"\n",
            "tool_timeout_sec = 125\n",
            "\n",
            "[mcp_servers.airk.http_headers]\n",
            "\"X-AIRK-Scope\" = \"0123456789abcdef0123456789abcdef\"\n",
        ),
        Client::Grok => concat!(
            "[mcp_servers.airk]\n",
            "url = \"http://127.0.0.1:57429/mcp\"\n",
            "\n",
            "[mcp_servers.airk.headers]\n",
            "\"X-AIRK-Scope\" = \"0123456789abcdef0123456789abcdef\"\n",
        ),
        Client::Claude => concat!(
            "{\n  \"mcpServers\": {\n    \"airk\": {\n",
            "      \"type\": \"http\",\n",
            "      \"url\": \"http://127.0.0.1:57429/mcp\",\n",
            "      \"headers\": {\n",
            "        \"X-AIRK-Scope\": \"0123456789abcdef0123456789abcdef\"\n",
            "      }\n    }\n  }\n}\n",
        ),
        Client::Vscode => concat!(
            "{\n  \"servers\": {\n    \"airk\": {\n",
            "      \"type\": \"http\",\n",
            "      \"url\": \"http://127.0.0.1:57429/mcp\",\n",
            "      \"headers\": {\n",
            "        \"X-AIRK-Scope\": \"0123456789abcdef0123456789abcdef\"\n",
            "      }\n    }\n  }\n}\n",
        ),
        Client::Copilot => concat!(
            "{\n  \"mcpServers\": {\n    \"airk\": {\n",
            "      \"type\": \"http\",\n",
            "      \"url\": \"http://127.0.0.1:57429/mcp\",\n",
            "      \"tools\": [\"*\"],\n",
            "      \"headers\": {\n",
            "        \"X-AIRK-Scope\": \"0123456789abcdef0123456789abcdef\"\n",
            "      }\n    }\n  }\n}\n",
        ),
        Client::Antigravity => concat!(
            "{\n  \"mcpServers\": {\n    \"airk\": {\n",
            "      \"serverUrl\": \"http://127.0.0.1:57429/mcp\",\n",
            "      \"headers\": {\n",
            "        \"X-AIRK-Scope\": \"0123456789abcdef0123456789abcdef\"\n",
            "      }\n    }\n  }\n}\n",
        ),
    }
}

#[test]
fn every_client_gets_one_entry_and_loses_it_again() {
    for client in ALL {
        let home = Home::new();
        let file = home.file(client);
        let request = connect(client);
        let review = home.review(&request).unwrap();
        // A review writes nothing.
        assert!(!file.exists(), "{client:?}");
        let change = &review.change;
        assert_eq!(change.change, EntryChange::Add);
        assert_eq!((change.file_exists, &change.before), (false, &None));
        assert_eq!(change.file, file.to_str().unwrap());
        assert_eq!(change.server_key.as_deref(), Some("airk"));
        assert_eq!(change.url.as_deref(), Some(URL));
        let shown = change.after.as_deref().unwrap();
        assert!(
            shown.contains(URL) && shown.contains(&location().id),
            "{shown}"
        );
        assert!(change.warnings.is_empty());
        let result = home
            .settings
            .apply(&request, &review.request_id, NOW + 1)
            .unwrap();
        assert!(result.changed);
        assert_eq!(result.note, NOT_OBSERVED);
        assert_eq!(result.change, review.change);
        assert_eq!(read(&file), new_file(client), "{client:?}");
        // The text to copy by hand is the same.
        let config = home
            .settings
            .config(client, None, URL, Some(&location().id))
            .unwrap();
        assert_eq!(config.text, new_file(client));
        assert_eq!(config.file, file.to_str().unwrap());

        // Once more changes nothing and adds nothing.
        let again = home.approve(&request);
        assert_eq!(
            (again.change.change, again.changed),
            (EntryChange::None, false)
        );
        assert_eq!(read(&file), new_file(client));

        let removed = home.approve(&disconnect(client));
        assert_eq!(
            (removed.change.change, removed.changed),
            (EntryChange::Remove, true)
        );
        let left = match client {
            Client::Codex | Client::Grok => "",
            Client::Vscode => "{\n  \"servers\": {}\n}\n",
            _ => "{\n  \"mcpServers\": {}\n}\n",
        };
        assert_eq!(read(&file), left, "{client:?}");
        assert!(!home.approve(&disconnect(client)).changed);
    }
}

/// The variable of the client decides, and no second file is written.
#[test]
fn a_moved_folder_of_a_client_gets_the_entry() {
    let home = Home::with(|root, env| {
        let moved = |name: &str| Some(root.join(name).to_str().unwrap().to_owned());
        env.codex_home = moved("codex");
        env.claude_config_dir = moved("claude");
        env.copilot_home = moved("copilot");
        env.vscode_portable = moved("portable");
    });
    let root = home.folder.path();
    let portable = root.join("portable").join("user-data").join("User");
    for (client, path, by) in [
        (
            Client::Codex,
            root.join("codex").join("config.toml"),
            FileChosenBy::CodexHome,
        ),
        (
            Client::Claude,
            root.join("claude").join(".claude.json"),
            FileChosenBy::ClaudeConfigDir,
        ),
        (
            Client::Copilot,
            root.join("copilot").join("mcp-config.json"),
            FileChosenBy::CopilotHome,
        ),
        (
            Client::Vscode,
            portable.join("mcp.json"),
            FileChosenBy::VscodePortable,
        ),
    ] {
        let result = home.approve(&connect(client));
        assert_eq!(result.change.file, path.to_str().unwrap());
        assert_eq!(result.change.chosen_by, by);
        assert_eq!(read(&path), new_file(client));
    }
    assert!(!root.join(".codex").exists() && !root.join(".claude.json").exists());
}

const CLAUDE: &str = "{\r\n  // my servers\r\n  \"mcpServers\": {\r\n    \"docs\": { \"command\": \"npx\", \"env\": { \"KEY\": \"other-secret\" } }, // keep\r\n    \"airk-team\": {\r\n      \"type\": \"http\",\r\n      \"url\": \"http://127.0.0.1:4433/mcp\",\r\n      \"headers\": {\r\n        \"X-AIRK-Response-Mode\": \"terse\",\r\n        \"X-Mine\": \"entry-secret\"\r\n      },\r\n      \"note\": \"entry-note\"\r\n    }\r\n  },\r\n  \"history\": [ 1,2 ],\r\n}\r\n";
const CLAUDE_AFTER: &str = "{\r\n  // my servers\r\n  \"mcpServers\": {\r\n    \"docs\": { \"command\": \"npx\", \"env\": { \"KEY\": \"other-secret\" } }, // keep\r\n    \"airk-team\": {\r\n      \"type\": \"http\",\r\n      \"url\": \"http://127.0.0.1:57429/mcp\",\r\n      \"headers\": {\r\n        \"X-Mine\": \"entry-secret\",\r\n        \"X-AIRK-Scope\": \"0123456789abcdef0123456789abcdef\"\r\n      },\r\n      \"note\": \"entry-note\"\r\n    }\r\n  },\r\n  \"history\": [ 1,2 ],\r\n}\r\n";

/// Other servers, comments, unknown keys and line endings stay byte for byte.
/// The entry of an older AIRK keeps its name and loses the retired header.
#[test]
fn only_the_entry_of_airk_changes() {
    let home = Home::new();
    let file = home.file(Client::Claude);
    fs::write(&file, CLAUDE).unwrap();
    let request = connect(Client::Claude);
    let review = home.review(&request).unwrap();
    assert_eq!(review.change.change, EntryChange::Update);
    assert_eq!(review.change.server_key.as_deref(), Some("airk-team"));
    // The preview shows the settings path, but none of the unrelated contents.
    let mut shown = serde_json::to_value(&review).unwrap();
    assert_eq!(
        shown.as_object_mut().unwrap().remove("file"),
        Some(serde_json::json!(file.to_str().unwrap()))
    );
    let shown = shown.to_string();
    for hidden in [
        "other-secret",
        "entry-secret",
        "entry-note",
        "docs",
        "history",
    ] {
        assert!(!shown.contains(hidden), "{hidden}: {shown}");
    }
    let before = review.change.before.as_deref().unwrap();
    assert!(
        before.contains("\"X-AIRK-Response-Mode\": \"(not shown)\""),
        "{before}"
    );
    assert!(before.contains("\"X-Mine\": \"(not shown)\""), "{before}");
    let after = review.change.after.as_deref().unwrap();
    assert!(!after.contains("Response-Mode"), "{after}");

    home.settings
        .apply(&request, &review.request_id, NOW + 1)
        .unwrap();
    assert_eq!(read(&file), CLAUDE_AFTER);

    let codex = home.file(Client::Codex);
    let source = "# mine\nmodel = \"gpt-5\"   # spacing\n\n[mcp_servers.docs]\ncommand = \"npx\"\n\n[mcp_servers.airk]\nurl = \"http://127.0.0.1:4433/mcp\"\ntool_timeout_sec = 900\n\n[mcp_servers.airk.http_headers]\n\"X-AIRK-Response-Mode\" = \"terse\"\n\"X-AIRK-Scope\" = \"old\"\n\n[profiles.work]\nmodel = \"o\"\n";
    fs::write(&codex, source).unwrap();
    home.approve(&connect(Client::Codex));
    assert_eq!(
        read(&codex),
        "# mine\nmodel = \"gpt-5\"   # spacing\n\n[mcp_servers.docs]\ncommand = \"npx\"\n\n[mcp_servers.airk]\nurl = \"http://127.0.0.1:57429/mcp\"\ntool_timeout_sec = 900\n\n[mcp_servers.airk.http_headers]\n\"X-AIRK-Scope\" = \"0123456789abcdef0123456789abcdef\"\n\n[profiles.work]\nmodel = \"o\"\n"
    );
}

/// AIRK's entry can hold a value of the user in a field that AIRK knows.
#[test]
fn a_review_shows_only_the_values_that_airk_would_write() {
    let entry = json!({
        "type": "secret-type",
        "url": URL,
        "tools": ["secret-tool"],
        "tool_timeout_sec": "secret-time",
        "startup_timeout_sec": "secret-start",
        "enabled": "secret-on",
        "command": "secret-command",
        "headers": {
            "X-AIRK-Scope": "secret\nscope",
            "X-AIRK-Mine": "secret-header",
            "X-AIRK-Response-Mode": "secret-mode",
        },
        "env": { "KEY": "secret-env" },
    });
    let shown = Value::Object(visible(Agent::Claude, entry.as_object().unwrap()));
    assert!(!shown.to_string().contains("secret"), "{shown}");
    assert_eq!(shown["url"], URL);
    let known = json!({
        "type": "http",
        "tools": ["*"],
        "tool_timeout_sec": 125,
        "enabled": false,
        "disabled": true,
        "command": "C:\\AIRK\\bin\\airk.exe",
        "headers": { "x-airk-scope": "group" },
    });
    let shown = Value::Object(visible(Agent::Claude, known.as_object().unwrap()));
    assert_eq!(shown, known);
}

/// A server with AIRK's name in a project file, and a command that is not one
/// of AIRK's programs.
#[test]
fn a_command_entry_with_the_name_of_airk_is_not_airk_s() {
    let home = Home::new();
    let root = support::folder();
    let file = root.path().join(".mcp.json");
    let change = |connect: bool| Request {
        client: Client::Claude,
        project: Some(root.path().to_owned()),
        connect: self::connect(Client::Claude).connect.filter(|_| connect),
    };
    for command in ["npx", "C:/tools/airk-notes.exe", "/opt/airk/run", "my-airk"] {
        let source =
            json!({ "mcpServers": { "airk": { "command": command, "args": ["x"] } } }).to_string();
        fs::write(&file, &source).unwrap();
        let refusal = home.review(&change(true)).unwrap_err();
        assert_eq!(refusal.code, "client_entry_foreign", "{command}");
        assert!(refusal.by_hand());
        let review = home.review(&change(false)).unwrap();
        assert_eq!(review.change.change, EntryChange::None, "{command}");
        assert_eq!(read(&file), source);
    }
    for command in [
        "airk",
        "/opt/airk/bin/airkctl",
        "C:\\AIRK\\AIRK-Launcher.EXE",
    ] {
        let source = json!({ "mcpServers": { "airk": { "command": command } } }).to_string();
        fs::write(&file, &source).unwrap();
        home.approve(&change(true));
        assert_eq!(read(&file).matches(URL).count(), 1, "{command}");
        assert!(!read(&file).contains("command"), "{command}");
    }
}

/// A preview and an apply stop at a file that another change left.
#[test]
fn a_file_of_another_change_stops_the_review_and_the_change() {
    let home = Home::new();
    let file = home.file(Client::Claude);
    fs::write(&file, CLAUDE).unwrap();
    let request = connect(Client::Claude);
    let id = home.review(&request).unwrap().request_id;
    let left = file.with_file_name(".claude.json.airk-old");
    fs::write(&left, "{}").unwrap();
    for refusal in [
        home.review(&request).unwrap_err(),
        home.settings.apply(&request, &id, NOW + 1).unwrap_err(),
    ] {
        assert_eq!(refusal.code, "client_change_unfinished", "{refusal}");
        assert!(
            refusal.message.contains(".claude.json.airk-old"),
            "{refusal}"
        );
    }
    assert_eq!((read(&file), read(&left)), (CLAUDE.into(), "{}".into()));
}

/// Deep or wide input ends with an answer, not with a crash or a long wait.
#[test]
fn a_file_with_too_much_structure_is_refused() {
    let home = Home::new();
    let deep = format!("{}1{}", "{\"a\":".repeat(20_000), "}".repeat(20_000));
    let wide = format!("{{\"a\":[{}1]}}", "1,".repeat(200_000));
    let members: String = (0..60_000).map(|n| format!("\"{n}\":1,")).collect();
    let started = std::time::Instant::now();
    for (client, source) in [
        (Client::Claude, deep.clone()),
        (Client::Claude, wide.clone()),
        (
            Client::Codex,
            format!(
                "mcp_servers.x = {}1{}",
                "{ a.a.a.a.a.a.a.a = ".repeat(9),
                "}".repeat(9)
            ),
        ),
        (
            Client::Codex,
            format!("mcp_servers.x.y = [{}1]", "1,".repeat(200_000)),
        ),
        (Client::Codex, "a=1\n".repeat(200_000)),
    ] {
        let file = home.file(client);
        fs::write(&file, source).unwrap();
        let refusal = home.review(&connect(client)).unwrap_err();
        assert_eq!(refusal.code, "client_file_unreadable", "{refusal}");
    }
    // Many keys in one object are fine, and take no quadratic time.
    fs::write(home.file(Client::Claude), format!("{{{members}\"z\":1}}")).unwrap();
    home.review(&connect(Client::Claude)).unwrap();
    assert!(started.elapsed().as_secs() < 30);
}

/// Some clients write their file all the time.
#[test]
fn a_change_elsewhere_after_the_review_is_kept() {
    let home = Home::new();
    let file = home.file(Client::Claude);
    fs::write(&file, "{\n  \"count\": 1\n}\n").unwrap();
    let request = connect(Client::Claude);
    let review = home.review(&request).unwrap();
    fs::write(&file, "{\n  \"count\": 2\n}\n").unwrap();
    home.settings
        .apply(&request, &review.request_id, NOW + 1)
        .unwrap();
    let text = read(&file);
    assert!(
        text.starts_with("{\n  \"count\": 2,\n  \"mcpServers\": {"),
        "{text}"
    );

    // The file changes while AIRK writes it: that version stands.
    let request = disconnect(Client::Claude);
    let review = home.review(&request).unwrap();
    let theirs = text.replace("\"count\": 2", "\"count\": 3");
    let saved = theirs.clone();
    let refusal = with_before_publish(
        move |path| fs::write(path, saved).unwrap(),
        || home.settings.apply(&request, &review.request_id, NOW + 1),
    )
    .unwrap_err();
    assert_eq!(
        (refusal.code.as_str(), refusal.retryable),
        ("client_file_changed", true)
    );
    assert_eq!(read(&file), theirs);
    // The same review still says what happens now.
    home.settings
        .apply(&request, &review.request_id, NOW + 1)
        .unwrap();
    assert!(read(&file).contains("\"count\": 3"));
}

#[test]
fn a_change_of_the_reviewed_entry_needs_a_new_review() {
    let home = Home::new();
    let file = home.file(Client::Claude);
    fs::write(&file, CLAUDE).unwrap();
    let request = connect(Client::Claude);
    let id = home.review(&request).unwrap().request_id;
    let refuse = |request: &Request, id: &str, now: u64, code: &str| {
        let text = read(&file);
        let refusal = home.settings.apply(request, id, now).unwrap_err();
        assert_eq!(refusal.code, code, "{refusal}");
        assert_eq!(read(&file), text);
    };
    // Also a field that the review does not show.
    fs::write(&file, CLAUDE.replace("entry-note", "entry-note-2")).unwrap();
    refuse(&request, &id, NOW + 1, "review_changed");
    fs::write(&file, CLAUDE).unwrap();
    // Another request, another default, an old or an invented review.
    refuse(&disconnect(Client::Claude), &id, NOW + 1, "review_changed");
    let mut other = request.clone();
    other.connect.as_mut().unwrap().default.available = 0;
    refuse(&other, &id, NOW + 1, "default_unusable");
    let mut other = request.clone();
    other.connect.as_mut().unwrap().default.name = "Renamed".into();
    refuse(&other, &id, NOW + 1, "review_changed");
    refuse(&request, &id, NOW + REVIEW_LASTS_MS, "review_expired");
    refuse(&request, "mcp_12", NOW, "invalid_request_id");
    let end = if id.ends_with('0') { '1' } else { '0' };
    let forged = format!("{}{end}", &id[..id.len() - 1]);
    refuse(&request, &forged, NOW + 1, "review_changed");
}

#[test]
fn two_entries_are_never_guessed_and_a_disconnect_names_both() {
    let home = Home::new();
    let file = home.file(Client::Claude);
    let source = "{\n  \"mcpServers\": {\n    \"airk\": { \"type\": \"http\", \"url\": \"http://127.0.0.1:4433/mcp\" },\n    \"docs\": { \"command\": \"npx\" },\n    \"airk-two\": { \"type\": \"http\", \"url\": \"http://127.0.0.1:5544/mcp\" }\n  }\n}\n";
    fs::write(&file, source).unwrap();
    let refusal = home.review(&connect(Client::Claude)).unwrap_err();
    assert_eq!(refusal.code, "client_entry_ambiguous");
    assert!(refusal.message.contains("airk, airk-two"), "{refusal}");
    assert_eq!(read(&file), source);
    let request = disconnect(Client::Claude);
    let review = home.review(&request).unwrap();
    assert_eq!(review.change.server_key, None);
    let before = review.change.before.as_deref().unwrap();
    assert!(
        before.contains("\"airk\"") && before.contains("\"airk-two\""),
        "{before}"
    );
    home.settings
        .apply(&request, &review.request_id, NOW + 1)
        .unwrap();
    assert_eq!(
        read(&file),
        "{\n  \"mcpServers\": {\n    \"docs\": { \"command\": \"npx\" }\n  }\n}\n"
    );
}

#[test]
fn what_airk_cannot_judge_stays_untouched() {
    let home = Home::new();
    let refuse = |client: Client, source: &str, code: &str| {
        let file = home.file(client);
        fs::write(&file, source).unwrap();
        let refusal = home.review(&connect(client)).unwrap_err();
        assert_eq!(refusal.code, code, "{refusal}");
        assert!(refusal.by_hand());
        // The file's own text never appears, not even in a parse error.
        assert!(!refusal.message.contains("secret"), "{refusal}");
        assert_eq!(read(&file), source);
    };
    for source in [
        "{ \"mcpServers\": { \"secret-server\": { \"secret\": } } }",
        "{ \"secret-key\": 1, \"secret-key\": 2 }",
        "{ secret-word: 1 }",
        "[ \"secret\" ]",
    ] {
        refuse(Client::Claude, source, "client_file_unreadable");
    }
    for source in [
        "secret = \"unclosed-secret\n[x",
        "[secret\nsecret-key == 4\n",
        "secret-word\n",
    ] {
        refuse(Client::Codex, source, "client_file_unreadable");
    }
    refuse(
        Client::Claude,
        "{ \"mcpServers\": { \"airk\": { \"command\": \"secret-program\" } } }",
        "client_entry_foreign",
    );
    // The client was never started on this account.
    let missing = home.file(Client::Grok);
    fs::remove_dir(missing.parent().unwrap()).unwrap();
    let refusal = home.review(&connect(Client::Grok)).unwrap_err();
    assert_eq!(refusal.code, "client_folder_missing");
    assert!(!missing.parent().unwrap().exists());
}

#[test]
fn an_unusable_default_is_refused_and_a_partial_one_is_a_warning() {
    let home = Home::new();
    let request = |available| Request {
        connect: Some(Connection {
            url: URL.into(),
            default: DefaultLocation {
                kind: LocationKind::Group,
                folders: 3,
                available,
                ..location()
            },
        }),
        ..connect(Client::Codex)
    };
    let refusal = home.review(&request(0)).unwrap_err();
    assert_eq!(refusal.code, "default_unusable");
    assert!(!refusal.by_hand());
    let review = home.review(&request(2)).unwrap();
    assert_eq!(review.change.warnings, [SetupWarning::DefaultPartial]);
    assert_eq!(home.review(&request(3)).unwrap().change.warnings, []);
}

/// The user turned the entry off in the client. Connecting does not undo it.
#[test]
fn a_disabled_entry_stays_disabled_and_is_a_warning() {
    let home = Home::new();
    let file = home.file(Client::Codex);
    fs::write(
        &file,
        "[mcp_servers.airk]\nurl = \"http://127.0.0.1:4433/mcp\"\nenabled = false\ntool_timeout_sec = 125\n",
    )
    .unwrap();
    let result = home.approve(&connect(Client::Codex));
    assert_eq!(result.change.warnings, [SetupWarning::EntryDisabled]);
    assert!(read(&file).contains("enabled = false\n"));
}

/// An entry in another profile of VS Code is named and left alone.
#[test]
fn entries_in_other_files_of_the_client_are_named() {
    let home = Home::new();
    let file = home.file(Client::Vscode);
    let profile = file
        .parent()
        .unwrap()
        .join("profiles")
        .join("work")
        .join("mcp.json");
    fs::create_dir_all(profile.parent().unwrap()).unwrap();
    let source = "{ \"servers\": { \"airk\": { \"type\": \"http\", \"url\": \"http://127.0.0.1:4433/mcp\" }, \"private-name\": { \"command\": \"x\" } } }";
    fs::write(&profile, source).unwrap();
    let result = home.approve(&connect(Client::Vscode));
    assert_eq!(
        result.change.other_entries,
        [OtherEntry {
            file: profile.to_str().unwrap().into(),
            container_path: vec!["servers".into()],
            server_key: "airk".into(),
        }]
    );
    assert_eq!(read(&profile), source);
}

fn project(client: Client, root: &Path) -> Option<(Request, PathBuf)> {
    let file = match client {
        Client::Codex => root.join(".codex").join("config.toml"),
        Client::Claude => root.join(".mcp.json"),
        Client::Vscode => root.join(".vscode").join("mcp.json"),
        _ => return None,
    };
    let request = Request {
        project: Some(root.to_owned()),
        ..connect(client)
    };
    Some((request, file))
}

#[test]
fn a_project_folder_gets_the_entry_and_a_linked_folder_is_refused() {
    let home = Home::new();
    for client in ALL {
        let root = support::folder();
        let Some((request, file)) = project(client, root.path()) else {
            let request = Request {
                project: Some(root.path().to_owned()),
                ..connect(client)
            };
            let refusal = home.review(&request).unwrap_err();
            assert_eq!(refusal.code, "client_project_unsupported");
            continue;
        };
        let review = home.review(&request).unwrap();
        // The review makes no folder either.
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
        home.settings
            .apply(&request, &review.request_id, NOW + 1)
            .unwrap();
        assert_eq!(read(&file), new_file(client));
        assert!(!home.file(client).exists());

        // The client's folder leads somewhere else.
        let folder = file.parent().unwrap();
        if folder == root.path() {
            continue;
        }
        let elsewhere = support::folder();
        let outside = elsewhere.path().join(file.file_name().unwrap());
        fs::write(&outside, "").unwrap();
        fs::remove_dir_all(folder).unwrap();
        support::link(elsewhere.path(), folder);
        let refusal = home.review(&request).unwrap_err();
        assert_eq!(refusal.code, "client_file_unreadable", "{refusal}");
        assert_eq!(read(&outside), "");
        // Remove the link first, so that no cleanup follows it.
        #[cfg(windows)]
        fs::remove_dir(folder).unwrap();
        #[cfg(unix)]
        fs::remove_file(folder).unwrap();
    }
}

/// UT-117: a project folder on a shared Windows drive. Everyone who signed in
/// may change its files, and that stays so.
#[cfg(windows)]
#[test]
fn a_shared_project_folder_works_for_every_client_that_has_project_settings() {
    let home = Home::new();
    let mut seen = 0;
    for client in ALL {
        let root = support::folder();
        support::share(root.path());
        let Some((request, file)) = project(client, root.path()) else {
            continue;
        };
        seen += 1;
        let (team, stays) = if client == Client::Codex {
            let text = "[mcp_servers.team]\ncommand = \"npx\" # ours\n";
            (text, text)
        } else {
            (
                "{\n  // ours\n  \"team\": [ 1,2 ]\n}\n",
                "{\n  // ours\n  \"team\": [ 1,2 ]",
            )
        };
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, team).unwrap();
        let before = support::access(&file);
        // The grants came from the folder and let others change the file.
        for group in ["AU", "BU"] {
            assert!(
                before.contains(&format!("(A;ID;0x1301bf;;;{group})")),
                "{before}"
            );
        }
        for connects in [true, false] {
            let request = Request {
                connect: request.connect.clone().filter(|_| connects),
                ..request.clone()
            };
            assert!(home.approve(&request).changed);
            assert_eq!(support::access(&file), before, "{client:?}");
            let folder = file.parent().unwrap();
            assert_eq!(fs::read_dir(folder).unwrap().count(), 1);
            let text = read(&file);
            assert!(text.starts_with(stays), "{text}");
            assert_eq!(text.contains(URL), connects);
        }
    }
    assert_eq!(seen, 3);
}

/// Text for a person. Vendor commands are shown, never run.
#[test]
fn a_command_of_the_vendor_is_only_text() {
    let settings = Home::new().settings;
    let command = |client, location: Option<&str>| {
        settings
            .config(client, None, URL, location)
            .unwrap()
            .command
    };
    let id = Some("0123456789abcdef0123456789abcdef");
    assert_eq!(
        command(Client::Claude, id).as_deref(),
        Some(
            "claude mcp add --transport http --scope user airk http://127.0.0.1:57429/mcp --header \"X-AIRK-Scope: 0123456789abcdef0123456789abcdef\""
        )
    );
    // The Codex command cannot set the default location.
    assert_eq!(command(Client::Codex, id), None);
    assert_eq!(
        command(Client::Codex, None).as_deref(),
        Some("codex mcp add airk --url http://127.0.0.1:57429/mcp")
    );
    assert_eq!(command(Client::Vscode, id), None);
}

#[test]
fn a_browser_review_exposes_only_airk_and_binds_the_entire_file_and_address() {
    let home = Home::new();
    let file = home.file(Client::Codex);
    let original = "[mcp_servers.other]\nurl = \"https://example.invalid\"\nheaders = { authorization = \"private-value\" }\n";
    fs::write(&file, original).unwrap();
    let request = connect(Client::Codex);
    let review = home
        .settings
        .preview_for_browser(&request, NOW, URL)
        .unwrap();
    assert!(
        !serde_json::to_string(&review)
            .unwrap()
            .contains("private-value")
    );
    assert!(review.change.other_entries.is_empty());
    let changed = original.replace("private-value", "new-private-value");
    fs::write(&file, &changed).unwrap();
    let apply = |endpoint| {
        home.settings
            .apply_for_browser(&request, &review.request_id, NOW + 1, endpoint, &|| true)
    };
    assert_eq!(apply(URL).unwrap_err().code, "review_changed");
    assert_eq!(read(&file), changed);
    fs::write(&file, original).unwrap();
    assert_eq!(
        apply("http://127.0.0.1:57430/mcp").unwrap_err().code,
        "review_changed"
    );
    assert_eq!(read(&file), original);
    assert!(apply(URL).unwrap().changed);
    assert!(read(&file).contains("private-value"));
}

#[test]
fn a_browser_sign_out_after_staging_leaves_only_the_original_settings() {
    use std::{cell::Cell, rc::Rc};
    let home = Home::new();
    let file = home.file(Client::Codex);
    let original = "# personal settings\n";
    fs::write(&file, original).unwrap();
    let request = connect(Client::Codex);
    let review = home
        .settings
        .preview_for_browser(&request, NOW, URL)
        .unwrap();
    let signed_in = Rc::new(Cell::new(true));
    let session = signed_in.clone();
    let result = with_before_publish(
        move |_| session.set(false),
        || {
            home.settings
                .apply_for_browser(&request, &review.request_id, NOW + 1, URL, &|| {
                    signed_in.get()
                })
        },
    );
    assert_eq!(result.unwrap_err().code, "admin_session_invalid");
    assert_eq!(read(&file), original);
    assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
}
