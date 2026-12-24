// SPDX-License-Identifier: Apache-2.0
use super::super::tests::*;
use super::*;
use crate::contract::ExitClass;

fn shown(words: &[&str], all: bool) -> (Value, String) {
    let words: Vec<_> = words.iter().map(|word| (*word).to_owned()).collect();
    match page(&words, all).and_then(Page::answer) {
        Ok(answer) => {
            let text = answer.text.clone();
            (data(Ok(answer)), text)
        }
        Err(failure) => panic!("{words:?}: {}", failure.error.message),
    }
}

/// The document keeps the fields the bundled Help has everywhere.
#[test]
fn a_command_page_is_that_commands_own_help() {
    for words in [
        &["folder", "add"][..],
        &["airk", "folder", "add"],
        &["folder add"],
    ] {
        let (document, text) = shown(words, false);
        let mut fields: Vec<_> = document.as_object().unwrap().keys().cloned().collect();
        fields.sort();
        assert_eq!(
            fields,
            [
                "cli_catalog_available",
                "command",
                "content",
                "documents",
                "end_line",
                "next_line",
                "schema",
                "source",
                "start_line",
                "title",
                "tool",
                "topic",
                "topics",
                "total_lines",
                "truncated",
                "version",
            ]
        );
        assert_eq!(document["command"], "folder add");
        assert_eq!(document["topic"], "cli");
        assert_eq!(document["title"], "airk folder add");
        assert_eq!(document["content"], text);
        assert_eq!(document["truncated"], false);
        assert_eq!(document["end_line"], text.lines().count());
        assert!(text.contains("--watch"), "{text}");
    }
}

#[test]
fn no_words_shows_the_overview_and_all_lists_everything() {
    let (overview, text) = shown(&[], false);
    assert_eq!(overview["topic"], "overview");
    assert_eq!(overview["topics"], json!([]));
    for command in ["search", "read", "folder", "group", "index", "doctor"] {
        assert!(
            text.contains(&format!("\n  {command} ")),
            "{command}\n{text}"
        );
    }
    let (all, text) = shown(&[], true);
    assert_eq!(all["topic"], "topics");
    assert!(all["topics"].as_array().unwrap().len() > 40);
    assert!(text.contains("\n  airk folder add\n"));
    // Hidden families are not advertised.
    assert!(!text.contains("airk editor") && !text.contains("airk session"));
}

#[test]
fn support_guides_are_available_in_terminal_help() {
    for (id, title, url) in [
        (
            "report-a-problem",
            "Report a problem",
            "https://github.com/iokaio/airk-feedback/issues/new",
        ),
        (
            "join-the-community",
            "Join the community",
            "https://discord.gg/hZXq6HgdYx",
        ),
    ] {
        let (document, text) = shown(&[id], false);
        assert_eq!(document["topic"], id);
        assert_eq!(document["title"], title);
        assert_eq!(document["truncated"], false);
        assert!(text.contains(url), "{text}");
    }
}

/// Both spellings of a topic, and its browser address.
#[test]
fn a_topic_is_found_by_its_id() {
    for words in [
        &["getting-started"][..],
        &["Getting", "started"],
        &["getting_started"],
    ] {
        let words: Vec<_> = words.iter().map(|word| (*word).to_owned()).collect();
        let page = page(&words, false)
            .map_err(|failure| failure.error.message)
            .unwrap();
        assert_eq!(page.topic, "getting-started");
        assert_eq!(page.address, "getting-started");
        assert_eq!(page.command, None);
        assert!(!page.content.is_empty());
    }
    let command = page(&["folder".into(), "add".into()], false)
        .map_err(|failure| failure.error.message)
        .unwrap();
    assert_eq!(command.address, "command.folder.add");
}

/// The words of a removed command are a question, too.
#[test]
fn a_question_shows_the_best_guide_and_names_others() {
    for (words, best) in [
        (&["stop the service"][..], "service"),
        (&["remove", "a", "folder"], "index-remove"),
        (&["agents", "connect"], "agents"),
    ] {
        let (document, text) = shown(words, false);
        assert_eq!(document["topic"], best, "{words:?}");
        assert_eq!(document["command"], Value::Null);
        let more = document["topics"].as_array().unwrap();
        assert_eq!(more.len(), 4);
        for topic in more {
            assert_ne!(topic["id"], best);
            assert!(text.contains(&format!(
                "\n  airk help {}  ",
                topic["id"].as_str().unwrap()
            )));
        }
        assert_eq!(document["content"], text);
    }
}

/// A command keeps its name when only a generated topic shares it.
#[test]
fn a_generated_topic_does_not_hide_a_command() {
    let (document, _) = shown(&["overview"], false);
    assert_eq!(document["command"], "overview");
    let (document, _) = shown(&["glossary"], false);
    assert_eq!(document["topic"], "glossary");
}

#[test]
fn an_unknown_word_runs_nothing_and_says_so() {
    for words in [&["zzzz-qqqq"][..], &["the"], &["zzzz", "service --in"]]
        .iter()
        .take(2)
    {
        let words: Vec<_> = words.iter().map(|word| (*word).to_owned()).collect();
        assert_eq!(
            refusal_of(page(&words, false)),
            (ExitClass::Usage, "help_topic_unknown".into())
        );
    }
}
