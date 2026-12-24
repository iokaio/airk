// SPDX-License-Identifier: Apache-2.0
//! `airk help`: the bundled guides and every command's own help, by name or by
//! a question in plain words. It needs neither the service nor a network.
//! `--web` opens the same page in the browser.
use super::{
    super::{Context, Selection, VERSION, help_catalog},
    Answer, JsonOutput, Outcome, finish, internal, open,
};
use crate::contract::reply::CliFailure;
use airk_core::help_search::{Guide, rank};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The generated Help the service serves too. The data file is owned by
/// `airk-mcp`; this client may not depend on that crate.
const CONTENT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../airk-mcp/src/help/content.json"
));

#[derive(Deserialize)]
struct Content {
    topics: Vec<Topic>,
    presentation: Presentation,
}

#[derive(Deserialize)]
struct Presentation {
    search: Search,
}

/// The author's phrases of each guide. The structural topics, such as the
/// list of commands, have none.
#[derive(Deserialize)]
struct Search {
    aliases: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct Topic {
    id: String,
    title: String,
    text: String,
}

#[derive(clap::Args)]
pub(in crate::cli) struct HelpCommand {
    /// A command, such as folder add, a topic from airk help --all, or a question.
    #[arg(value_name = "COMMAND-TOPIC-OR-QUESTION")]
    words: Vec<String>,
    /// List every command and every topic.
    #[arg(long, conflicts_with = "words")]
    all: bool,
    /// Open this page in the browser.
    #[arg(long, conflicts_with = "all")]
    pub web: bool,
    #[command(flatten)]
    output: JsonOutput,
}

pub(in crate::cli) fn run(cx: &mut Context, selection: &Selection, command: &HelpCommand) -> u8 {
    let outcome = page(&command.words, command.all).and_then(|page| {
        if !command.web {
            return page.answer();
        }
        let target = format!("/admin/help/{}", page.address);
        let control = open::serving(selection, true)?;
        open::show(&control, "help", target.trim_end_matches('/'), false, None)
    });
    finish(cx, "help", command.output, outcome)
}

/// One Help page.
struct Page {
    topic: String,
    title: String,
    command: Option<String>,
    content: String,
    /// The last part of the page's browser address.
    address: String,
    topics: Vec<Value>,
}

impl Page {
    fn answer(self) -> Outcome {
        let lines = self.content.lines().count();
        Answer::new(
            json!({
                "schema": 1,
                "version": VERSION,
                "source": "bundled_usage_guidance",
                "topic": self.topic,
                "title": self.title,
                "command": self.command,
                "tool": null,
                "cli_catalog_available": true,
                "content": self.content,
                "start_line": 1,
                "end_line": lines,
                "total_lines": lines,
                "next_line": null,
                "truncated": false,
                "topics": self.topics,
                "documents": [],
            }),
            self.content,
        )
    }
}

/// How many more guides an answer to a question names.
const MORE_GUIDES: usize = 4;

/// A guide wins over a command of the same name, as in the browser; the
/// command's `--help` has its options. Words that name neither are a question.
/// Words are only looked up; nothing is run.
fn page(words: &[String], all: bool) -> Result<Page, CliFailure> {
    let content: Content = serde_json::from_str(CONTENT)
        .map_err(|error| internal(&format!("bundled Help: {error}")))?;
    let commands = help_catalog();
    let words: Vec<_> = words.iter().flat_map(|word| word.split(' ')).collect();
    let words = words.strip_prefix(&["airk"]).unwrap_or(&words);
    if words.is_empty() {
        let mut text = commands.get("").cloned().unwrap_or_default();
        let mut topics = Vec::new();
        if all {
            text = String::from("Commands\n");
            for name in commands.keys().filter(|name| !name.is_empty()) {
                text.push_str(&format!("  airk {name}\n"));
            }
            text.push_str("\nTopics\n");
            for topic in &content.topics {
                text.push_str(&format!("  {}  {}\n", topic.id, topic.title));
                topics.push(json!({"id": topic.id, "title": topic.title}));
            }
        }
        return Ok(Page {
            topic: if all { "topics" } else { "overview" }.into(),
            title: if all {
                "Every command and topic"
            } else {
                "AIRK commands"
            }
            .into(),
            command: None,
            content: text,
            address: String::new(),
            topics,
        });
    }
    let name = words.join(" ");
    let id = name.to_ascii_lowercase().replace([' ', '_'], "-");
    let aliases = &content.presentation.search.aliases;
    if let Some(guide) = content
        .topics
        .iter()
        .find(|topic| topic.id == id && aliases.contains_key(&id))
    {
        return Ok(topic_page(guide, Vec::new()));
    }
    if let Some(help) = commands.get(&name) {
        return Ok(Page {
            topic: "cli".into(),
            title: format!("airk {name}"),
            content: help.clone(),
            address: format!("command.{}", words.join(".")),
            command: Some(name),
            topics: Vec::new(),
        });
    }
    if let Some(topic) = content.topics.iter().find(|topic| topic.id == id) {
        return Ok(topic_page(topic, Vec::new()));
    }
    let searched: Vec<_> = content
        .topics
        .iter()
        .filter_map(|topic| Some((topic, aliases.get(&topic.id)?)))
        .collect();
    let guides: Vec<_> = searched
        .iter()
        .map(|(topic, words)| Guide::new(&topic.id, &topic.title, *words, &topic.text))
        .collect();
    let mut found = rank(&name, &guides)
        .into_iter()
        .map(|(position, _)| searched[position].0);
    match found.next() {
        Some(best) => Ok(topic_page(best, found.take(MORE_GUIDES).collect())),
        None => Err(CliFailure::usage(
            "help_topic_unknown",
            "No command or Help guide matches the given words.",
        )
        .with_hint("airk help --all")),
    }
}

/// One guide, followed by the names of others that match the question.
fn topic_page(topic: &Topic, more: Vec<&Topic>) -> Page {
    let mut content = topic.text.clone();
    if !more.is_empty() {
        content.push_str("\n\nMore guides:\n");
        for topic in &more {
            content.push_str(&format!("  airk help {}  {}\n", topic.id, topic.title));
        }
    }
    Page {
        topic: topic.id.clone(),
        title: topic.title.clone(),
        command: None,
        content,
        address: topic.id.clone(),
        topics: more
            .iter()
            .map(|topic| json!({"id": topic.id, "title": topic.title}))
            .collect(),
    }
}

#[cfg(test)]
mod tests;
