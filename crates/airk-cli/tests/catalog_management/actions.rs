// SPDX-License-Identifier: Apache-2.0
use super::{Catalog, common};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    path::Path,
    time::{Duration, Instant},
};

fn assert_index_name_refusal(status: u16, envelope: &Value, native: &Value) {
    assert_eq!(status, 409, "{envelope}");
    assert_eq!(envelope["ok"], false, "{envelope}");
    assert_eq!(
        envelope["error"]["code"], "index_name_conflict",
        "{envelope}"
    );
    assert_eq!(envelope["error"]["retryable"], false, "{envelope}");
    assert_eq!(&envelope["error"]["native"], native, "{envelope}");
}

// I3 public projection removes only the original native request keys and their
// adjacent callers. Keep every other field, including opaque job extensions.
fn source_public(mut raw: Value) -> Result<Value> {
    let mut keys = Vec::new();
    for path in [
        "/observation/begin/request/key",
        "/observation/begin/metadata/key",
        "/observation/completion/key",
    ] {
        if let Some(key) = raw.pointer(path) {
            serde_json::from_value::<airk_core::service::RequestKey>(key.clone())?;
            keys.push(key.clone());
        }
    }
    fn remove_private(value: &mut Value, keys: &[Value]) {
        match value {
            Value::Object(row) => {
                let mut matched = false;
                for field in ["key", "request_key"] {
                    if row.get(field).is_some_and(|value| keys.contains(value)) {
                        row.remove(field);
                        matched = true;
                    }
                }
                if matched {
                    row.remove("caller");
                }
                for child in row.values_mut() {
                    remove_private(child, keys);
                }
            }
            Value::Array(items) => {
                for item in items {
                    remove_private(item, keys);
                }
            }
            _ => {}
        }
    }
    remove_private(&mut raw, &keys);
    Ok(raw)
}

// Catalog source movement invalidates the previous evidence scope. Management
// admission depends on quiet native jobs and their queued background phases.
pub(super) fn wait_for_jobs(service: &common::Service) -> Result<()> {
    use airk_core::service::{ControlMethod, ControlResponse, JobState};
    let until = Instant::now() + Duration::from_secs(120);
    let project = service.project.binding;
    loop {
        ensure!(
            Instant::now() < until,
            "project jobs did not settle for a catalog mutation"
        );
        let registry = airk_store::service::registry::ServiceRegistry::open_saved_before(
            &service.control,
            Some(until),
        )?;
        let queued = registry.queued_jobs_observation(project, 32)?;
        drop(registry);
        if let Some(job) = queued.first() {
            service.wait_outcome_until(job.id, until);
            continue;
        }
        let ControlResponse::Progress {
            pending_job,
            queued_jobs,
            queue_truncated,
            observation,
            ..
        } = service.request_until(ControlMethod::Progress { project }, until)?
        else {
            anyhow::bail!("project progress unavailable")
        };
        if let Some(job) = pending_job.as_ref().or_else(|| queued_jobs.first()) {
            service.wait_outcome_until(job.id, until);
        } else if queue_truncated == Some(false)
            && observation.as_ref().is_none_or(|sample| {
                !matches!(sample.job.state, JobState::Running | JobState::Pending)
            })
            && !service.background_pending_until(project, until)?
        {
            return Ok(());
        }
    }
}

impl Catalog<'_> {
    pub(super) fn revision(&self) -> Result<Value> {
        let page = self.http_ok(
            "catalog.page",
            json!({"catalog_page":{"request":{"kind":"indexes","index_id":null,"project_id":null,
            "after":null,"expected_catalog_revision":null,"limit":32,"max_bytes":49152}}}),
        )?;
        Ok(page["result"]["page"]["revision"]
            .as_u64()
            .context("catalog revision")?
            .into())
    }
    fn http_ok(&self, op: &str, input: Value) -> Result<Value> {
        let (status, envelope) = self.browser(op, &input)?;
        ensure!(
            status == 200 && envelope["ok"] == true,
            "{op} refused: {envelope}"
        );
        Ok(envelope)
    }
    fn editor_ok(&mut self, op: &str, input: Value) -> Result<Value> {
        let (status, envelope) = self.editor.call(op, &input)?;
        ensure!(
            status == 200 && envelope["ok"] == true,
            "{op} refused: {envelope}"
        );
        Ok(envelope)
    }
    fn compare_read(&mut self, op: &str, input: Value) -> Result<Value> {
        let (status, envelope) = self.both(op, &input)?;
        ensure!(status == 200, "{op} refused: {envelope}");
        let (code, rpc) = self.cli(&["service", "rpc", "--stdin"], &input)?;
        ensure!(
            code == 0 && rpc.len() == 1,
            "expected one native CLI response for {op}"
        );
        let raw = rpc.into_iter().next().context("missing CLI result")?;
        let public = if op == "catalog.source_observation" {
            source_public(raw)?
        } else {
            raw
        };
        ensure!(
            public == envelope["result"],
            "native CLI {op} public response differs for {input}"
        );
        Ok(envelope["result"].clone())
    }

    pub(super) fn before_setup(&mut self, root: &Path) -> Result<()> {
        let path = root.to_str().context("fixture path")?;
        // Use the named owner command for folder browsing. The generic metadata
        // relay deliberately refuses this filesystem capability.
        for index in 0..=airk_core::folder_browse::MAX_FOLDER_ENTRIES {
            std::fs::create_dir(root.join(format!("page-{index:03}")))?;
        }
        let mut after: Option<String> = None;
        let mut names = std::collections::BTreeSet::new();
        let mut pages = 0;
        loop {
            let mut input = json!({"folder_browse":{"path":path}});
            let mut args = vec!["folders", path];
            if let Some(cursor) = &after {
                input["folder_browse"]["after"] = json!(cursor);
                args.extend(["--after", cursor]);
            }
            let (status, envelope) = self.both("files.browse", &input)?;
            let (code, named) = self.cli(&args, &Value::Null)?;
            ensure!(
                status == 200 && code == 0 && named == [envelope["result"].clone()],
                "folder CLI and Admin listings differ"
            );
            let listing: airk_core::folder_browse::FolderListing =
                serde_json::from_value(envelope["result"]["listing"].clone())?;
            for entry in listing.entries {
                ensure!(
                    names.insert(entry.name),
                    "folder repeated across native pages"
                );
            }
            pages += 1;
            after = listing.continuation;
            if after.is_none() {
                break;
            }
        }
        ensure!(pages >= 2 && names.len() == airk_core::folder_browse::MAX_FOLDER_ENTRIES + 1);
        let (status, envelope) = self.both("models.catalog", &json!({"model_catalog":{}}))?;
        ensure!(status == 200);
        let model = &envelope["result"];
        let (code, named) = self.cli(&["model-catalog"], &Value::Null)?;
        ensure!(
            code == 0 && named == [model["document"].clone()],
            "model catalog CLI differs"
        );
        Ok(())
    }

    pub(super) fn index_setup(&mut self, root: &Path, data: &Path) -> Result<()> {
        let selection = json!({"expected_catalog_revision":self.revision()?,"name":"New management index","primary_root":root,"data_root":data,
            "collection":"catalog-setup","additional_roots":[],"setup_watch":false});
        let duplicate_root = tempfile::tempdir()?;
        let duplicate_data = tempfile::tempdir()?;
        let duplicate_data = duplicate_data.path().join("index");
        let mut duplicate = selection.clone();
        duplicate["primary_root"] = json!(duplicate_root.path());
        duplicate["data_root"] = json!(duplicate_data);
        duplicate["collection"] = json!("duplicate-setup");
        let stale = self.http_ok(
            "catalog.index_setup_draft",
            json!({"catalog_index_setup_draft":{"selection":duplicate}}),
        )?;
        let review = self.http_ok(
            "catalog.index_setup_draft",
            json!({"catalog_index_setup_draft":{"selection":selection}}),
        )?;
        let token = review["review"].as_str().context("setup review token")?;
        let (status, apply) = self.browser("catalog.index_setup_apply",&json!({"review":token,"method":{"catalog_index_setup_apply":{"draft":review["result"]["draft"]}}}))?;
        let accepted = &apply["result"]["receipt"];
        let unknown = super::registry_unknown(&apply);
        ensure!(
            (status == 200 && accepted["operation_id"].is_string()) || unknown,
            "setup apply: {apply}"
        );
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            let receipt = self.http_ok(
                "catalog.index_setup_receipt",
                json!({"review":token,"method":{"catalog_index_setup_receipt":{}}}),
            )?;
            let current = &receipt["result"]["receipt"];
            if !current.is_null() {
                ensure!(
                    current["request"] == review["result"]["draft"]["request"]
                        && current["request_digest"] == review["result"]["request_digest"]
                        && (unknown || current["operation_id"] == accepted["operation_id"]),
                    "crossed setup receipt"
                );
            }
            if current["stage"] == "ready" {
                let id = current["index_id"].as_str().context("created index id")?;
                let result = self.compare_read("catalog.detail",json!({"catalog_detail":{"entity":{"kind":"index","id":id},"expected_catalog_revision":null}}))?;
                let (code, show) = self.cli(&["library", "show", "--index", id], &Value::Null)?;
                ensure!(
                    code == 0
                        && show == [result]
                        && show[0]["detail"]["item"]["value"]["name"] == selection["name"]
                );
                let revision = self.revision()?;
                let expected = json!({"status":"catalog_index_name_conflict",
                    "code":"index_name_conflict","index_id":id});
                let (status, refusal) = self.browser(
                    "catalog.index_setup_apply",
                    &json!({"review":stale["review"],"method":{"catalog_index_setup_apply":{
                        "draft":stale["result"]["draft"]}}}),
                )?;
                assert_index_name_refusal(status, &refusal, &expected);

                duplicate["expected_catalog_revision"] = json!(revision);
                for name in ["New management index", "NEW MANAGEMENT INDEX"] {
                    duplicate["name"] = json!(name);
                    let (status, refusal) = self.both(
                        "catalog.index_setup_draft",
                        &json!({"catalog_index_setup_draft":{"selection":duplicate}}),
                    )?;
                    assert_index_name_refusal(status, &refusal, &expected);
                    let (code, responses) = self.cli(
                        &[
                            "--root",
                            duplicate_root.path().to_str().unwrap(),
                            "--data-dir",
                            duplicate_data.to_str().unwrap(),
                            "library",
                            "setup",
                            "--name",
                            name,
                            "--apply",
                        ],
                        &Value::Null,
                    )?;
                    assert_eq!(code, airkctl::contract::ExitClass::Refused.code());
                    assert_eq!(responses.as_slice(), std::slice::from_ref(&expected));
                }
                let indexes = self.http_ok(
                    "catalog.page",
                    json!({"catalog_page":{"request":{
                    "kind":"indexes","index_id":null,"project_id":null,"after":null,
                    "expected_catalog_revision":revision,"limit":32,"max_bytes":49152}}}),
                )?;
                let other = indexes["result"]["page"]["items"]
                    .as_array()
                    .context("catalog index page")?
                    .iter()
                    .map(|item| &item["value"])
                    .find(|value| value["id"].is_string() && value["id"] != id)
                    .context("rename target distinct from the newly created index")?;
                let other_id = other["id"].as_str().context("rename target ID")?;
                let rename = json!({"catalog_preview":{"request":{"expected_catalog_revision":revision,
                    "operation":{"operation":"rename_index","id":other_id,
                        "expected_definition_revision":other["definition_revision"],"name":"NEW MANAGEMENT INDEX"}}}});
                let (status, refusal) = self.both("catalog.preview", &rename)?;
                assert_index_name_refusal(status, &refusal, &expected);
                let (code, responses) = self.cli(
                    &[
                        "library",
                        "rename",
                        "--index",
                        other_id,
                        "--name",
                        "NEW MANAGEMENT INDEX",
                    ],
                    &Value::Null,
                )?;
                assert_eq!(code, airkctl::contract::ExitClass::Refused.code());
                assert_eq!(responses, [expected]);

                assert_eq!(self.revision()?, revision);
                assert!(!duplicate_data.exists());
                return Ok(());
            }
            ensure!(
                Instant::now() < until,
                "setup never reported ready: {receipt}"
            );
        }
    }

    fn source_step(&mut self, op: &str, input: Value, index: Value) -> Result<Option<Value>> {
        let (status, result) = self.editor.call(op, &input)?;
        if status == 200 && result["ok"] == true {
            return Ok(Some(result));
        }
        if op == "catalog.apply" && super::registry_unknown(&result) {
            let receipt = self.editor_ok(
                "catalog.receipt",
                json!({"review":input["review"],"method":{"catalog_receipt":{}}}),
            )?;
            ensure!(
                receipt["result"]["receipt"]["operation_id"].is_string(),
                "source apply receipt: {receipt}"
            );
            return Ok(Some(receipt));
        }
        let native = &result["error"]["native"];
        let busy = &native["busy"];
        ensure!(
            native["status"] == "source_change_busy"
                && native["code"] == "source_change_jobs_pending"
                && busy["index_id"] == index
                && (busy["pending_jobs"].as_u64().is_some_and(|n| n > 0)
                    || busy["running_jobs"].as_u64().is_some_and(|n| n > 0)),
            "{op} failed without a native busy observation: {}",
            result["error"]["code"]
        );
        Ok(None)
    }

    pub(super) fn source_changes(&mut self, service: &common::Service, extra: &Path) -> Result<()> {
        let id = service.reviewed_scope().index_id;
        // Prevent a scheduled folder watch from starting background indexing
        // between the source review and apply. The manual source jobs still run.
        let binding = service.project.binding.to_string();
        let (code, watch) = self.cli(
            &["--service-project", &binding, "index", "watch", "off"],
            &Value::Null,
        )?;
        ensure!(
            code == 0 && watch.len() == 1 && watch[0]["status"] != "failure",
            "disable fixture watch before changing source roots: exit={code}, {watch:?}"
        );
        let detail = self.compare_read("catalog.detail",json!({"catalog_detail":{"entity":{"kind":"index","id":id},"expected_catalog_revision":null}}))?;
        ensure!(
            detail["detail"]["item"]["value"]["backing"]["binding"] == binding,
            "catalog source target differs from native project"
        );
        let name = &detail["detail"]["item"]["value"]["name"];
        let mut old_page = None;
        for change in [
            json!({"operation":"add_root","path":extra,"alias":"extra"}),
            json!({"operation":"remove_root","alias":"extra"}),
        ] {
            let until = Instant::now() + Duration::from_secs(120);
            let (token, applied) = loop {
                ensure!(
                    Instant::now() < until,
                    "native source admission stayed busy for {}",
                    change["operation"]
                );
                wait_for_jobs(service)?;
                let revision = self.revision()?;
                let input = json!({"catalog_source_mutation_draft":{"selection":{
                    "expected_catalog_revision":revision,"index_id":id,"change":change}}});
                let Some(draft) = self.source_step("catalog.source_draft", input, json!(id))?
                else {
                    continue;
                };
                let token = draft["review"].as_str().context("source review token")?;
                let reviewed = &draft["result"]["draft"];
                let input = json!({"review":token,"confirm_text":name,"method":{"catalog_apply":{
                    "request":reviewed["request"],"preview_digest":reviewed["preview_digest"]}}});
                if let Some(applied) = self.source_step("catalog.apply", input, json!(id))? {
                    break (token.to_owned(), applied);
                }
            };
            let receipt = self.editor_ok(
                "catalog.receipt",
                json!({"review":token,"method":{"catalog_receipt":{}}}),
            )?;
            ensure!(
                applied["result"]["receipt"] == receipt["result"]["receipt"]
                    && receipt["result"]["receipt"]["operation_id"].is_string()
            );
            let begin = &receipt["result"]["receipt"]["operation_id"];
            let observe = json!({"catalog_source_change_observation":{"begin_operation":begin}});
            let until = Instant::now() + Duration::from_secs(60);
            loop {
                let observation = self.http_ok("catalog.source_observation", observe.clone())?;
                let finished = &observation["result"]["observation"]["completion"];
                if finished.is_object() {
                    break;
                }
                ensure!(
                    Instant::now() < until,
                    "source change did not complete: {observation}"
                );
                let job = &observation["result"]["observation"]["job"];
                if job["state"] == "succeeded" {
                    let (status, mut resolved) = self.editor.call(
                        "catalog.source_resolve",
                        &json!({"catalog_source_change_resolve":{"begin_operation":begin}}),
                    )?;
                    if super::registry_unknown(&resolved) {
                        resolved = self.http_ok("catalog.source_observation", observe.clone())?;
                    } else {
                        ensure!(
                            status == 200 && resolved["ok"] == true,
                            "source resolution refused: {resolved}"
                        );
                    }
                    ensure!(
                        resolved["result"]["observation"]["completion"].is_object(),
                        "source resolution omitted the saved completion: {resolved}"
                    );
                    break;
                }
            }
            self.compare_read("catalog.source_observation", observe)?;
            let page_input = json!({"catalog_page":{"request":{"kind":"sources","index_id":id,"project_id":null,
                "after":null,"expected_catalog_revision":self.revision()?,"limit":32,"max_bytes":49152}}});
            let page = self.compare_read("catalog.page", page_input.clone())?;
            let present = page["page"]["items"]
                .as_array()
                .context("source rows")?
                .iter()
                .any(|r| {
                    r["value"]["enabled"] == true
                        && r["value"]["aliases"]
                            .as_array()
                            .is_some_and(|aliases| aliases.contains(&json!("extra")))
                });
            ensure!(
                present == (change["operation"] == "add_root"),
                "source listing did not follow reviewed mutation: {page}"
            );
            if let Some(previous) = old_page.take() {
                let (status, refusal) = self.both("catalog.page", &previous)?;
                ensure!(
                    status >= 400 && refusal["error"]["native"].is_object(),
                    "source movement did not invalidate the pinned reload"
                );
            }
            old_page = Some(page_input);
        }
        Ok(())
    }
}
