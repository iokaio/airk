// SPDX-License-Identifier: Apache-2.0
use super::super::tests::*;
use super::*;

fn words() -> Words {
    let mut root = super::super::super::Cli::command();
    root.build();
    Words::of(&root)
}

#[test]
fn every_public_command_and_no_hidden_one_completes() {
    let words = words();
    let root = &words.commands[""];
    for command in [
        "search",
        "read",
        "map",
        "overview",
        "verify",
        "batch",
        "folder",
        "group",
        "index",
        "job",
        "service",
        "open",
        "doctor",
        "mcp",
        "skills",
        "help",
        "completion",
        "version",
    ] {
        assert!(root.iter().any(|word| word == command), "{command}");
    }
    for hidden in [
        "editor",
        "session",
        "agents",
        "workbench",
        "tools",
        "library",
    ] {
        assert!(!root.iter().any(|word| word == hidden), "{hidden}");
    }
    assert!(!words.commands[" service"].iter().any(|word| word == "rpc"));
    for option in ["--name", "--watch", "--preview", "--apply", "--json"] {
        assert!(
            words.commands[" folder add"]
                .iter()
                .any(|word| word == option),
            "{option}"
        );
    }
    assert_eq!(words.values[" folder add --watch"], ["on", "off"]);
    assert!(
        words.commands[" completion"]
            .starts_with(&["powershell", "bash", "zsh", "fish"].map(str::to_owned))
    );
}

/// Each script is text for one shell. It completes without running AIRK.
#[test]
fn each_shell_gets_its_own_script() {
    for (shell, name, marker) in [
        (
            Shell::Powershell,
            "powershell",
            "Register-ArgumentCompleter -Native -CommandName airk",
        ),
        (Shell::Bash, "bash", "complete -o default -F _airk airk"),
        (Shell::Zsh, "zsh", "compdef _airk airk"),
        (Shell::Fish, "fish", "complete -c airk -a '(__airk_next)'"),
    ] {
        let answer = answer(shell).unwrap();
        let text = answer.text.clone();
        assert!(text.contains(marker), "{name}");
        assert_eq!(data(Ok(answer)), json!({"shell": name, "script": text}));
        // Only words of the parser are put between the quotes.
        for word in words()
            .commands
            .values()
            .chain(words().values.values())
            .flatten()
        {
            assert!(
                word.chars()
                    .all(|letter| letter.is_ascii_alphanumeric() || letter == '-' || letter == '_'),
                "{word}"
            );
        }
        // The only `airk` a script runs is the one the user loads it with.
        for line in text.lines().filter(|line| !line.starts_with('#')) {
            assert!(!line.trim_start().starts_with("airk "), "{line}");
            assert!(!line.contains("$(airk "), "{line}");
        }
    }
}
