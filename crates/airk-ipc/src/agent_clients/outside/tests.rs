// SPDX-License-Identifier: Apache-2.0
//! The comparison itself, with changes that no editor of AIRK makes, and the
//! editors with comments in every place around an entry.
use super::*;
use crate::agent_clients::{Target, connect, recognize, remove};

const URL: &str = "http://127.0.0.1:57429/mcp";
const OLD: &str = "http://127.0.0.1:4433/mcp";

fn rows(agent: Agent, text: &str) -> Vec<Declaration> {
    recognize::declarations(Parser::of(agent), text)
        .unwrap()
        .into_iter()
        .filter(|row| seen(agent, Scope::User, row).is_some())
        .collect()
}

fn unchanged(agent: Agent, before: &str, after: &str) -> bool {
    is_unchanged(
        agent,
        Scope::User,
        (before, &rows(agent, before)),
        (after, &rows(agent, after)),
    )
    .unwrap()
}

fn entry(agent: Agent) -> Target {
    Target {
        container_path: vec![agent.container().to_owned()],
        server_key: "airk".into(),
    }
}

const AIRK: &str = "\"airk\": { \"type\": \"http\", \"url\": \"http://127.0.0.1:4433/mcp\" }";

/// Every place where a comment can stand beside the entry, with the complete
/// text after AIRK's entry was removed.
#[test]
fn a_comment_beside_the_entry_stays() {
    for (before, after) in [
        // Between the entry before and AIRK's key, on one line.
        (
            "{ \"mcpServers\": { \"docs\": {}, /* mine */ @ } }",
            "{ \"mcpServers\": { \"docs\": {} /* mine */  } }",
        ),
        (
            "{ \"mcpServers\": { \"docs\": {} /* a */ , /* b */ @ /* c */ } }",
            "{ \"mcpServers\": { \"docs\": {} /* a */  /* b */  /* c */ } }",
        ),
        // Between AIRK's entry and its comma, and behind it.
        (
            "{ \"mcpServers\": { @ /* a */ , /* b */ \"docs\": {} } }",
            "{ \"mcpServers\": {  /* a */  /* b */ \"docs\": {} } }",
        ),
        // On lines of their own.
        (
            "{\n  \"mcpServers\": {\n    \"docs\": {}, // docs\n    // airk\n    @, // mine\n    // more\n    \"b\": {}\n  }\n}\n",
            "{\n  \"mcpServers\": {\n    \"docs\": {}, // docs\n    // airk\n     // mine\n    // more\n    \"b\": {}\n  }\n}\n",
        ),
        (
            "{\r\n  \"mcpServers\": {\r\n    \"docs\": {}, // docs\r\n    @\r\n  }\r\n}\r\n",
            "{\r\n  \"mcpServers\": {\r\n    \"docs\": {} // docs\r\n  }\r\n}\r\n",
        ),
        // Alone in its group, with a comment.
        (
            "{ \"mcpServers\": { /* only */ @ } }",
            "{ \"mcpServers\": { /* only */  } }",
        ),
        // Without a comment nothing is left over.
        (
            "{ \"mcpServers\": { \"docs\": {}, @ } }",
            "{ \"mcpServers\": { \"docs\": {} } }",
        ),
        (
            "{ \"mcpServers\": { @, \"docs\": {} } }",
            "{ \"mcpServers\": { \"docs\": {} } }",
        ),
    ] {
        let before = before.replace('@', AIRK);
        let text = remove(Agent::Claude, Scope::User, &before, &entry(Agent::Claude)).unwrap();
        assert_eq!(text, after, "{before}");
        assert!(unchanged(Agent::Claude, &before, after), "{before}");
        // The way back: the entry is added to that text.
        let again = connect(Agent::Claude, Scope::User, Some(after), "airk", URL).unwrap();
        assert!(unchanged(Agent::Claude, after, &again), "{again}");
    }
}

#[test]
fn a_new_group_is_part_of_the_new_entry() {
    for before in [
        "{}",
        "{\n}\n",
        "{ \"a\": 1 }",
        "{\n  \"a\": 1, // one\n}\n",
        "{\n  // nothing\n}\n",
        "{ \"mcpServers\": {} }",
    ] {
        let after = connect(Agent::Claude, Scope::User, Some(before), "airk", URL).unwrap();
        assert!(unchanged(Agent::Claude, before, &after), "{after}");
    }
}

/// Each of these changes something of the user as well.
#[test]
fn any_other_difference_is_noticed() {
    let before = format!(
        "{{\n  // one\n  \"n\": 1.0,\n  \"mcpServers\": {{\n    \"docs\": {{ \"command\": \"a  b\" }}, // two\n    {AIRK} // three\n  }}\n}}\n"
    );
    let after = remove(Agent::Claude, Scope::User, &before, &entry(Agent::Claude)).unwrap();
    assert!(unchanged(Agent::Claude, &before, &after));
    for (one, other) in [
        ("// one", "//one"),
        ("// one\n", "// one\r\n"),
        ("1.0", "1.00"),
        ("a  b", "a b"),
        ("// two", ""),
        ("// two\n", "// two "),
        ("// three", ""),
        ("\n}\n", "\n}"),
        ("  \"mcp", " \"mcp"),
        ("\"docs\": ", "\"docs\" : "),
    ] {
        let changed = after.replacen(one, other, 1);
        assert_ne!(changed, after);
        let own = rows(Agent::Claude, &before);
        let same = is_unchanged(Agent::Claude, Scope::User, (&before, &own), (&changed, &[]));
        assert!(!matches!(same, Ok(true)), "{one:?} -> {other:?}");
    }
}

/// Only the input that AIRK's own entry names is AIRK's.
#[test]
fn another_credential_input_with_a_similar_name_stays() {
    let ours = "11111111111111111111111111111111";
    let other = "22222222222222222222222222222222";
    let input = |id: &str| {
        format!(
            "{{ \"id\": \"airkToken_{id}\", \"type\": \"command\", \"command\": \"airk.httpCredential\", \"args\": {{ \"connection_id\": \"{id}\" }} }}"
        )
    };
    let entry_text = format!(
        "\"airk\": {{ \"type\": \"http\", \"url\": \"{OLD}\", \"headers\": {{ \"Authorization\": \"Bearer ${{input:airkToken_{ours}}}\" }} }}"
    );
    let text = |entry: &str, inputs: &[String]| {
        format!(
            "{{ \"servers\": {{{entry}}}, \"inputs\": [{}] }}",
            inputs.join(", ")
        )
    };
    let before = text(&format!(" {entry_text} "), &[input(ours), input(other)]);
    let after = remove(Agent::Copilot, Scope::User, &before, &entry(Agent::Copilot)).unwrap();
    assert_eq!(after, text("", &[input(other)]));
    assert!(unchanged(Agent::Copilot, &before, &after));
    let wrong = text("", &[]);
    assert!(!unchanged(Agent::Copilot, &before, &wrong));
}

const TABLES: &str = "# top \r\n[mcp_servers.docs]\ncommand = \"npx\"  # docs  \n\n  # about airk\n[mcp_servers.airk]  # mine\nurl = \"http://127.0.0.1:4433/mcp\"\n\n  tool_timeout_sec = 125\t# long\n# between  \n\n[mcp_servers.airk.http_headers]\n\"X-AIRK-Scope\" = \"old\"\n\n\t# work \n  [profiles.work]\nmodel = \"o\"";

#[test]
fn toml_outside_the_tables_of_airk_stays() {
    let after = remove(Agent::Codex, Scope::User, TABLES, &entry(Agent::Codex)).unwrap();
    assert_eq!(
        after,
        "# top \r\n[mcp_servers.docs]\ncommand = \"npx\"  # docs  \n\n  # about airk\n# mine\n# long\n# between  \n\t# work \n  [profiles.work]\nmodel = \"o\""
    );
    assert!(unchanged(Agent::Codex, TABLES, &after));
    let own = rows(Agent::Codex, TABLES);
    for (one, other) in [
        ("# top \r\n", "# top\r\n"),
        ("# top \r\n", "# top \n"),
        ("npx\"  #", "npx\" #"),
        ("  # about airk", "# about airk"),
        ("# mine", ""),
        ("# between  ", "# between"),
        ("\t# work ", "\t# work"),
        ("model = \"o\"", "model = \"o\"\n"),
        ("# docs  \n", "# docs  "),
    ] {
        let changed = after.replacen(one, other, 1);
        assert_ne!(changed, after);
        let same = is_unchanged(Agent::Codex, Scope::User, (TABLES, &own), (&changed, &[]));
        assert!(!matches!(same, Ok(true)), "{one:?} -> {other:?}");
    }
    // A comment inside a value of the entry: the user decides.
    let inside = "[mcp_servers.airk]\nurl = \"http://127.0.0.1:4433/mcp\"\nenabled_tools = [ # mine\n  \"search\",\n]\n";
    assert!(remove(Agent::Codex, Scope::User, inside, &entry(Agent::Codex)).is_err());
    // A new table: nothing before it changes, with or without a last line break.
    for before in [
        "",
        "a = 1",
        "a = 1 # one",
        "a = 1\r\n",
        "a = 1\n\n",
        "# only",
    ] {
        let text = connect(Agent::Codex, Scope::User, Some(before), "airk", URL).unwrap();
        assert!(unchanged(Agent::Codex, before, &text), "{text}");
    }
}
