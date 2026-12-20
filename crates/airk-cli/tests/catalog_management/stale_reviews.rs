// SPDX-License-Identifier: Apache-2.0
//! What the real service answers when Management reviews or confirms a change
//! after the catalog moved on (UT-028, decision 155). Both transports of the
//! page are asked: HTTP for the browser, the editor session for VS Code. The
//! page test `managementOtherProject.dom.test.mjs` refuses with the same file,
//! so its stand-in cannot answer something the service never says.
use super::{Catalog, Editor, admin_bearer, admin_url, bookmark_port, common, whole_index_rules};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

const CASES: &str = include_str!("../../../../fixtures/split/i3/stale_review_answers.json");
const RESEARCH: &str = "prj_2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a";
const PAYMENTS: &str = "prj_2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b";

impl Catalog<'_> {
    fn ok(&mut self, operation: &str, input: &Value) -> Result<Value> {
        let (status, envelope) = self.browser(operation, input)?;
        ensure!(
            status == 200 && envelope["ok"] == true,
            "{operation}: {envelope}"
        );
        Ok(envelope)
    }

    fn read(&mut self, kind: &str, id: &str) -> Result<(Value, Value)> {
        let detail = self.ok(
            "catalog.detail",
            &json!({"catalog_detail":{"entity":{"kind":kind,"id":id},"expected_catalog_revision":null}}),
        )?["result"]["detail"]
            .take();
        Ok((detail["revision"].clone(), detail["item"]["value"].clone()))
    }

    /// One reviewed change by somebody else, or the review alone.
    fn prepare(&mut self, operation: &Value) -> Result<Value> {
        let revision = self.revision()?;
        let request = json!({"expected_catalog_revision":revision,"operation":operation});
        let preview = self.ok(
            "catalog.preview",
            &json!({"catalog_preview":{"request":request}}),
        )?;
        Ok(
            json!({"review":preview["review"],"method":{"catalog_apply":{
            "request":request,"preview_digest":preview["result"]["preview_digest"]}}}),
        )
    }

    fn change(&mut self, operation: &Value) -> Result<()> {
        let confirmed = self.prepare(operation)?;
        let applied = self.ok("catalog.apply", &confirmed)?;
        ensure!(
            applied["result"]["status"] == "catalog_applied",
            "{applied}"
        );
        Ok(())
    }

    fn rename(&mut self, id: &str, name: &str) -> Result<()> {
        let (_, project) = self.read("project", id)?;
        self.change(&json!({"operation":"rename_project","id":id,
            "expected_definition_revision":project["definition_revision"],"name":name}))
    }
}

/// The parts of an answer that the page acts on.
fn answer(operation: &str, (status, envelope): (u16, Value)) -> Value {
    json!({"operation":operation,"status":status,"error":{"class":envelope["error"]["class"],
        "code":envelope["error"]["code"],"retryable":envelope["error"]["retryable"]}})
}

#[test]
fn a_review_of_an_older_catalog_says_that_the_catalog_changed() -> Result<()> {
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let other = tempfile::tempdir()?;
    std::fs::write(source.path().join("notes.md"), "Field notes.\n")?;
    let service = common::Service::reviewed(source.path(), data.path(), "stale-review");
    let result = (|| -> Result<()> {
        let (code, url, err) = admin_url(&service.control);
        ensure!(code == 0 && err.is_empty(), "fixture Admin URL: {err}");
        let mut catalog = Catalog {
            service: &service,
            port: bookmark_port(&url),
            bearer: admin_bearer(&service)?,
            editor: Editor::open(&service.control, service.fixture_discovery())?,
        };
        let rules = whole_index_rules(|input| catalog.ok("catalog.page", input))?;
        for (id, name) in [(RESEARCH, "Research"), (PAYMENTS, "Payments")] {
            catalog
                .change(&json!({"operation":"create_group","id":id,"name":name,"rules":rules}))?;
        }
        let indexes = catalog.ok(
            "catalog.page",
            &json!({"catalog_page":{"request":{"kind":"indexes","index_id":null,"project_id":null,
                "after":null,"expected_catalog_revision":null,"limit":32,"max_bytes":49152}}}),
        )?;
        let index = indexes["result"]["page"]["items"][0]["value"].clone();
        let index_id = index["id"].as_str().context("fixture index")?.to_owned();

        // The page opens here. Then somebody else renames Payments.
        let (opened, research) = catalog.read("project", RESEARCH)?;
        catalog.rename(PAYMENTS, "Payouts")?;
        let (revision, now) = catalog.read("project", RESEARCH)?;
        ensure!(
            revision != opened && now == research,
            "Research must stay as it was: {now}"
        );

        let project = json!({"id":RESEARCH,
            "expected_definition_revision":research["definition_revision"]});
        let with = |operation: &str, more: Value| {
            let mut value = project.clone();
            value["operation"] = json!(operation);
            for (key, item) in more.as_object().expect("operation fields") {
                value[key] = item.clone();
            }
            value
        };
        let previews = [
            with("rename_project", json!({"name":"Field research"})),
            with(
                "delete_project",
                json!({"expected_scope_revision":research["scope_revision"],
                "expected_defaults_revision":research["defaults_revision"]}),
            ),
            json!({"operation":"set_project_defaults","project_id":RESEARCH,
                "expected_defaults_revision":research["defaults_revision"],"index_ids":[]}),
            json!({"operation":"create_group","id":"prj_2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c","name":"Month-end close",
                "rules":rules}),
            json!({"operation":"rename_index","id":index_id,
                "expected_definition_revision":index["definition_revision"],"name":"Notes"}),
        ];
        let mut seen = Vec::new();
        let mut note = |name: &str, operation: &str, reply: (u16, Value)| {
            let mut row = answer(operation, reply);
            row["review"] = json!(name);
            seen.push(row);
        };
        for operation in &previews {
            let name = operation["operation"].as_str().context("operation name")?;
            note(
                name,
                "catalog.preview",
                catalog.both(
                    "catalog.preview",
                    &json!({"catalog_preview":{
                "request":{"expected_catalog_revision":opened,"operation":operation}}}),
                )?,
            );
        }
        for change in [
            json!({"operation":"add_root","path":other.path(),"alias":"extra"}),
            json!({"operation":"retire_index"}),
        ] {
            let name = change["operation"].as_str().context("change name")?;
            note(
                name,
                "catalog.source_draft",
                catalog.both(
                    "catalog.source_draft",
                    &json!({"catalog_source_mutation_draft":{"selection":{
                    "expected_catalog_revision":opened,"index_id":index_id,"change":change}}}),
                )?,
            );
        }
        note("index_setup", "catalog.index_setup_draft", catalog.both("catalog.index_setup_draft",
            &json!({"catalog_index_setup_draft":{"selection":{"expected_catalog_revision":opened,
                "name":"Orders","primary_root":other.path(),"data_root":data.path().join("orders"),
                "collection":"orders","additional_roots":[],"setup_watch":false}}}))?);

        // Reviewed at the current revision, and changed before it is confirmed.
        for (name, operation) in [
            ("rename_project", &previews[0]),
            ("delete_project", &previews[1]),
        ] {
            let mut confirmed = catalog.prepare(operation)?;
            if name == "delete_project" {
                confirmed["confirm_text"] = json!("Research");
            }
            catalog.rename(PAYMENTS, &format!("Before {name}"))?;
            let reply = catalog.browser("catalog.apply", &confirmed)?;
            note(name, "catalog.apply", reply);
        }
        ensure!(
            catalog.read("project", RESEARCH)?.1 == research,
            "a refused change had an effect"
        );

        // What the page compares: a change of one part moves the revision of that part only.
        catalog.change(&json!({"operation":"rename_project","id":RESEARCH,
            "expected_definition_revision":research["definition_revision"],"name":"Field research"}))?;
        let (_, renamed) = catalog.read("project", RESEARCH)?;
        ensure!(
            renamed["definition_revision"] != research["definition_revision"]
                && renamed["scope_revision"] == research["scope_revision"]
                && renamed["defaults_revision"] == research["defaults_revision"],
            "{research} {renamed}"
        );

        let expected: Value = serde_json::from_str(CASES)?;
        ensure!(
            expected["answers"] == json!(seen),
            "the service answers {:#}\nthe page test expects {:#}",
            json!(seen),
            expected["answers"]
        );
        Ok(())
    })();
    service.shutdown_reviewed()?;
    result
}
