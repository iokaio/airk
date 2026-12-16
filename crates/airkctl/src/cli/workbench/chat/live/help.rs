// SPDX-License-Identifier: Apache-2.0
//! Console presentation for the project-free release Help operation.
use super::{Context, ErrorLine, Output, Scope, console_write, json_line, owner_error};
use airk_core::service::ControlResponse;
use serde::Deserialize;
use serde_json::{Map, Value};
use std::{
    collections::BTreeMap,
    io::{self, Write},
    sync::OnceLock,
};

#[derive(Deserialize)]
struct PublishedHelp<'a> {
    version: &'a str,
    topics: Vec<PublishedTopic>,
    presentation: PublishedPresentation,
}

#[derive(Deserialize)]
struct PublishedTopic {
    id: String,
    text: String,
}

#[derive(Deserialize)]
struct PublishedPresentation {
    previews: BTreeMap<String, String>,
}

impl PublishedHelp<'_> {
    fn excerpt(&self, version: &str, hit: &Hit) -> Option<&str> {
        if self.version != version
            || !self
                .topics
                .iter()
                .any(|topic| topic.id == hit.id && topic.text == hit.text)
        {
            return None;
        }
        self.presentation.previews.get(&hit.id).map(String::as_str)
    }
}

fn published_help() -> &'static PublishedHelp<'static> {
    static RELEASE: OnceLock<PublishedHelp<'static>> = OnceLock::new();
    RELEASE.get_or_init(|| {
        serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../airk-mcp/src/help/content.json"
        )))
        .expect("Rust-emitted Help presentation")
    })
}

#[derive(Default)]
pub(super) struct Help {
    search: Option<Search>,
    page: Option<Page>,
}

#[derive(Deserialize)]
struct Hit {
    id: String,
    title: String,
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
struct Search {
    version: String,
    documents: Vec<Hit>,
    more: Vec<Hit>,
    truncated: bool,
}

impl Search {
    fn hits(&self) -> impl Iterator<Item = &Hit> {
        self.documents.iter().chain(&self.more)
    }

    fn render(&self, out: &mut dyn Write) -> io::Result<()> {
        if self.hits().next().is_some() {
            writeln!(out, "Search results")?;
            for (offset, hit) in self.hits().enumerate() {
                writeln!(out, "{}. {}", offset + 1, hit.title)?;
                if let Some(excerpt) = published_help().excerpt(&self.version, hit) {
                    writeln!(out, "   {excerpt}")?;
                }
            }
            writeln!(out, "Enter /help followed by a guide number.")?;
        } else if !self.truncated {
            writeln!(
                out,
                "No guides match this question. Try a shorter phrase such as “index a folder”."
            )?;
        }
        if self.truncated {
            writeln!(out, "More guides are available. Try a narrower phrase.")?;
        }
        footer(out, &self.version)
    }
}

#[derive(Deserialize)]
struct Page {
    version: String,
    topic: String,
    title: String,
    content: String,
    start_line: usize,
    end_line: usize,
    total_lines: usize,
    next_line: Option<usize>,
}

impl Help {
    pub(super) fn run(
        &mut self,
        cx: &mut Context,
        scope: &Scope,
        input: &str,
    ) -> Result<(), ErrorLine> {
        let question = input.trim();
        if let ("next", Some(current)) = (question, &self.page)
            && let Some(next_line) = current.next_line
        {
            return self.open(cx, scope, current.topic.clone(), next_line);
        }
        if let Ok(number) = question.parse::<usize>()
            && let Some(search) = &self.search
        {
            let hit = number
                .checked_sub(1)
                .and_then(|offset| search.hits().nth(offset))
                .ok_or_else(|| help_problem("Choose one of the guide numbers shown."))?;
            return self.open(cx, scope, hit.id.clone(), 1);
        }
        if question.is_empty() {
            return console_write(writeln!(
                cx.io.stderr,
                "Help\nEnter /help followed by a question, such as “How do I make a folder searchable?”"
            ));
        }

        self.search = None;
        self.page = None;
        let result = read(
            cx,
            scope,
            Map::from_iter([("question".into(), question.into())]),
        )?;
        let search: Search = decode(&result)?;
        console_write(search.render(cx.io.stderr))?;
        self.search = Some(search);
        Ok(())
    }

    fn open(
        &mut self,
        cx: &mut Context,
        scope: &Scope,
        topic: String,
        line: usize,
    ) -> Result<(), ErrorLine> {
        let result = read(
            cx,
            scope,
            Map::from_iter([
                ("topic".into(), Value::String(topic.clone())),
                ("start_line".into(), line.into()),
            ]),
        )?;
        let page: Page = decode(&result)?;
        let matches_search = self
            .search
            .as_ref()
            .is_none_or(|search| search.version == page.version);
        let matches_previous = line == 1
            || self.page.as_ref().is_some_and(|previous| {
                previous.total_lines == page.total_lines
                    && previous.version == page.version
                    && previous.next_line == Some(line)
            });
        if page.topic != topic || page.start_line != line || !matches_search || !matches_previous {
            return Err(help_problem(
                "The guide has changed. Search the release guides again.",
            ));
        }
        console_write(writeln!(cx.io.stderr, "{}\n\n{}", page.title, page.content))?;
        if page.next_line.is_some() {
            console_write(writeln!(
                cx.io.stderr,
                "Read through line {} of {}. Enter /help next to read the next section.",
                page.end_line, page.total_lines
            ))?;
        }
        console_write(footer(cx.io.stderr, &page.version))?;
        self.page = Some(page);
        Ok(())
    }
}

fn footer(out: &mut dyn Write, version: &str) -> io::Result<()> {
    writeln!(out, "AIRK {version} · Report a problem with /feedback.")
}

fn read(
    cx: &mut Context,
    scope: &Scope,
    arguments: Map<String, Value>,
) -> Result<Value, ErrorLine> {
    let read_failed = || help_problem("We couldn’t read the release guides. Try Help again.");
    let ControlResponse::ToolResult { result } =
        scope.release_help(arguments).map_err(|_| read_failed())?
    else {
        return Err(read_failed());
    };
    if cx.output == Output::Json {
        super::check_output(json_line(cx, &result))?;
    }
    if result["isError"] == true {
        return Err(read_failed());
    }
    Ok(result)
}

fn decode<T: serde::de::DeserializeOwned>(result: &Value) -> Result<T, ErrorLine> {
    serde_json::from_value(super::super::super::native_body(result).into_owned())
        .map_err(|_| help_problem("We couldn’t read this Help result. Run the search again."))
}

fn help_problem(message: &str) -> ErrorLine {
    owner_error("workbench_help_unavailable", message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn console_help_lists_numbered_titles_and_keeps_selectors_out_of_output() {
        let release = published_help();
        let guide = release
            .topics
            .iter()
            .find(|topic| topic.id == "index-folder")
            .unwrap();
        let result = json!({"structuredContent":{
            "version":release.version,
            "documents":[{"id":"index-folder","title":"Create your first index","text":guide.text}],
            "more":[{"id":"index-progress","title":"Check indexing progress"}],
            "truncated":true
        }});
        let search: Search = decode(&result).unwrap();
        assert_eq!(search.hits().nth(1).unwrap().id, "index-progress");
        let mut output = Vec::new();
        search.render(&mut output).unwrap();
        assert_eq!(
            String::from_utf8(output).unwrap(),
            concat!(
                "Search results\n",
                "1. Create your first index\n",
                "   Choose a folder on this computer so AIRK can find passages in its files.\n",
                "2. Check indexing progress\n",
                "Enter /help followed by a guide number.\n",
                "More guides are available. Try a narrower phrase.\n",
                "AIRK ",
                env!("CARGO_PKG_VERSION"),
                " · Report a problem with /feedback.\n"
            )
        );
    }
}
