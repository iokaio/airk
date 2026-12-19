// SPDX-License-Identifier: Apache-2.0
//! Release Help is the only source for the base instruction and shipped activities.
#[cfg(all(test, any(windows, target_os = "linux", target_os = "macos")))]
use airk_core::workbench_packet::VisibleSkill;

const HELP: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../airk-mcp/src/help/docs.md"
));
pub(super) const RELEASE: &str = env!("CARGO_PKG_VERSION");

pub(super) struct Activity {
    pub id: String,
    pub name: String,
    pub topic: String,
    pub instruction: String,
}

impl Activity {
    pub fn stub(&self) -> String {
        let mut stub = format!(
            "---\nname: {}\ndescription: Use AIRK for the {} activity.\n---\n\nRead the installed guide with `airk help {}` before starting this activity.\n",
            self.id, self.name, self.topic
        );
        if self
            .instruction
            .contains(airk_core::tool_names::READ_DOCUMENT)
        {
            stub.push('\n');
            stub.push_str(&self.instruction);
            stub.push('\n');
        }
        stub
    }
}

fn guide(heading: &str) -> &'static str {
    match heading {
        "Search" => "workbench-search",
        "Context" => "workbench-context",
        "Brief" => "workbench-briefs",
        "Packet preview" => "workbench-preview",
        "Conversation" => "workbench-conversation",
        "Client and permission" => "workbench-client-and-permission",
        "Run activity" => "workbench-run-activity",
        "Read record" => "workbench-read-record",
        "Local records" => "workbench-record-settings",
        "Impact" => "workbench-impact",
        "Help" | "Workbench help" | "Workbench Help" | "Help chat" => "workbench-open-help",
        _ => "workbench-activity-skills",
    }
}

pub(super) fn catalog() -> (&'static str, Vec<Activity>) {
    let mut base = "";
    let mut activities = Vec::new();
    for topic in HELP.split("\n## ").skip(1) {
        let Some((topic, body)) = topic.split_once('\n') else {
            continue;
        };
        let Some(suffix) = topic.strip_prefix("workbench-") else {
            continue;
        };
        for section in body.split("\n### ").skip(1) {
            let Some((heading, content)) = section.split_once('\n') else {
                continue;
            };
            let Some(text) = content.lines().find(|line| !line.trim().is_empty()) else {
                continue;
            };
            if topic == "workbench-instructions" && heading == "Inspect the base instruction" {
                base = text;
            }
            let (name, topic) = if topic == "workbench-activity-skills" {
                (heading.to_owned(), guide(heading))
            } else if heading == "Activity instruction" {
                let mut name = suffix.replace('-', " ");
                if let Some(first) = name.get_mut(..1) {
                    first.make_ascii_uppercase();
                }
                (name, topic)
            } else {
                continue;
            };
            // The Help label changed while installed profiles retain their existing skill key.
            let slug = if name == "Help" {
                "workbench-help".to_owned()
            } else {
                name.to_ascii_lowercase().replace(' ', "-")
            };
            let id = format!("airk-workbench-{slug}");
            activities.push(Activity {
                id,
                name,
                topic: topic.into(),
                instruction: text.into(),
            });
        }
    }
    (base, activities)
}

#[cfg(all(test, any(windows, target_os = "linux", target_os = "macos")))]
pub(crate) fn release_skills() -> (&'static str, Vec<VisibleSkill>) {
    let (base, catalog) = catalog();
    (
        base,
        catalog
            .into_iter()
            .map(|row| VisibleSkill {
                name: row.name,
                text: row.instruction,
            })
            .collect(),
    )
}
