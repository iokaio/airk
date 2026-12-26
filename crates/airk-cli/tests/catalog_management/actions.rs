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

fn assert_index_name_refused_by_cli(output: &std::process::Output, native: &Value) -> Result<()> {
    let (exit, error, data) = common::ctl::error(output)?;
    assert_eq!(exit, 1, "{error}");
    assert_eq!(error["code"], "index_name_conflict", "{error}");
    assert_eq!(error["retryable"], false, "{error}");
    assert_eq!(&data, native, "the refusal lost its native document");
    Ok(())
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
        let native = self.native_read(op, input.clone())?;
        ensure!(
            native == envelope["result"],
            "native CLI {op} public response differs for {input}"
        );
        Ok(native)
    }

    pub(super) fn native_read(&self, op: &str, input: Value) -> Result<Value> {
        let (code, replies) = self.cli(&["service", "rpc", "--stdin"], &input)?;
        ensure!(
            code == 0 && replies.len() == 1,
            "expected one native CLI response for {op}"
        );
        replies.into_iter().next().context("missing CLI result")
    }

    pub(super) fn before_setup(&mut self, root: &Path) -> Result<()> {
        let path = root.to_str().context("fixture path")?;
        // Only Admin and the editor browse the disk. The generic metadata relay
        // deliberately refuses this filesystem capability.
        for index in 0..=airk_core::folder_browse::MAX_FOLDER_ENTRIES {
            std::fs::create_dir(root.join(format!("page-{index:03}")))?;
        }
        let mut after: Option<String> = None;
        let mut names = std::collections::BTreeSet::new();
        let mut pages = 0;
        loop {
            let mut input = json!({"folder_browse":{"path":path}});
            if let Some(cursor) = &after {
                input["folder_browse"]["after"] = json!(cursor);
            }
            let (status, envelope) = self.both("files.browse", &input)?;
            ensure!(status == 200, "folder listing: {envelope}");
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
        // Both walks of the real service: names, then the start of each file.
        // Measuring names a review and leaves it open for the approval below.
        std::fs::create_dir(duplicate_root.path().join("notes"))?;
        std::fs::write(duplicate_root.path().join("notes/one.txt"), "ten bytes\n")?;
        let measured = self.http_ok(
            "catalog.index_setup_measure",
            json!({"review":stale["review"],"method":{"catalog_index_setup_measure":{
                "draft":stale["result"]["draft"]}}}),
        )?;
        let size = &measured["result"]["size_check"];
        ensure!(
            size["state"] == "fits"
                && size["measured"] == json!({"source_bytes":10,"files":1})
                && size["limits"]["files"] == 100_000
                && size["limits"]["source_bytes"]
                    .as_u64()
                    .is_some_and(|bytes| bytes >= 1 << 28),
            "size of a new folder: {measured}"
        );
        let token = review["review"].as_str().context("setup review token")?;
        let (status, apply) = self.browser("catalog.index_setup_apply",&json!({"review":token,"method":{"catalog_index_setup_apply":{"draft":review["result"]["draft"]}}}))?;
        use common::catalog_receipts::{Review, poll, replies};
        let accepted = &apply["result"]["receipt"];
        let setup = Review::setup(&review["result"]);
        let unknown = setup.recover(&apply)?;
        ensure!(
            (status == 200 && accepted["operation_id"].is_string()) || unknown,
            "setup apply: {apply}"
        );
        let until = Instant::now() + Duration::from_secs(30);
        let body = json!({"review":token,"method":{"catalog_index_setup_receipt":{}}});
        let receipt = poll(
            setup,
            &apply,
            replies(until, || {
                self.browser_once_before("catalog.index_setup_receipt", &body, until)
            }),
        )?
        .context("setup was not prepared")?;
        let current = &receipt["result"]["receipt"];
        ensure!(
            unknown || current["operation_id"] == accepted["operation_id"],
            "crossed setup receipt: {receipt}"
        );
        let id = current["index_id"].as_str().context("created index id")?;
        let result = self.native_read("catalog.detail",json!({"catalog_detail":{"entity":{"kind":"index","id":id},"expected_catalog_revision":null}}))?;
        let created = &result["detail"]["item"]["value"];
        let shown = self.service.ask(&["folder", "show", id])?;
        ensure!(
            shown["folder"]["index"] == *created && created["name"] == selection["name"],
            "folder show and the catalog differ: {shown} {created}"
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
            let output = self
                .service
                .cli()
                .args(["folder", "add"])
                .arg(duplicate_root.path())
                .arg("--storage")
                .arg(&duplicate_data)
                .args(["--name", name, "--watch", "off", "--preview", "--json"])
                .output()?;
            assert_index_name_refused_by_cli(&output, &expected)?;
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
        let output = self
            .service
            .cli()
            .args(["folder", "edit", other_id])
            .args(["--rename", "NEW MANAGEMENT INDEX", "--preview", "--json"])
            .output()?;
        assert_index_name_refused_by_cli(&output, &expected)?;

        assert_eq!(self.revision()?, revision);
        assert!(!duplicate_data.exists());
        Ok(())
    }

    fn source_step(
        &mut self,
        op: &str,
        input: Value,
        index: Value,
        review: Option<common::catalog_receipts::Review<'_>>,
        until: Instant,
    ) -> Result<Option<Value>> {
        let (status, result) = self.editor.call(op, &input)?;
        if status == 200 && result["ok"] == true {
            return Ok(Some(result));
        }
        if let Some(review) = review
            && review.recover(&result)?
        {
            eprintln!(
                "source apply receipt recovery: {}",
                result["error"]["native"]
            );
            let body = json!({"review":input["review"],"method":{"catalog_receipt":{}}});
            return common::catalog_receipts::poll(
                review,
                &result,
                common::catalog_receipts::replies(until, || {
                    self.editor
                        .call_once_before("catalog.receipt", &body, until)
                }),
            );
        }
        let native = &result["error"]["native"];
        let busy = &native["busy"];
        ensure!(
            native["status"] == "source_change_busy"
                && native["code"] == "source_change_jobs_pending"
                && busy["index_id"] == index
                && (busy["pending_jobs"].as_u64().is_some_and(|n| n > 0)
                    || busy["running_jobs"].as_u64().is_some_and(|n| n > 0)),
            "{op} failed without a native busy observation: {result}"
        );
        Ok(None)
    }

    /// The size of an index with an exclusion that nobody applied. The review
    /// stays open, another digest is refused, and the exclusions stay.
    fn a_reviewed_exclusion_is_measured(&mut self, service: &common::Service) -> Result<()> {
        let id = service.reviewed_scope().index_id;
        let sources = json!({"catalog_page":{"request":{"kind":"sources","index_id":id,"project_id":null,
            "after":null,"expected_catalog_revision":self.revision()?,"limit":32,"max_bytes":49152}}});
        let sources = self.compare_read("catalog.page", sources)?;
        let root = (sources["page"]["items"].as_array().context("sources")?)
            .iter()
            .find(|row| row["value"]["owner"] == true)
            .context("first source folder")?["value"]["id"]
            .clone();
        let policy = json!({"catalog_policy_status":{"index_id":id}});
        let before = self.http_ok("catalog.policy_status", policy.clone())?;
        let until = Instant::now() + Duration::from_secs(120);
        let draft = loop {
            ensure!(Instant::now() < until, "the exclusion was never reviewed");
            wait_for_jobs(service)?;
            let input = json!({"catalog_source_mutation_draft":{"selection":{
                "expected_catalog_revision":self.revision()?,"index_id":id,"change":{
                    "operation":"trim_path","source_root_id":root,"kind":"exact","path":"no such file"}}}});
            if let Some(draft) =
                self.source_step("catalog.source_draft", input, json!(id), None, until)?
            {
                break draft;
            }
        };
        let reviewed = &draft["result"]["draft"];
        let measure = |digest: &Value| {
            json!({"review":draft["review"],"method":{"catalog_policy_measure":{
                "request":reviewed["request"],"preview_digest":digest}}})
        };
        let (status, measured) = self.editor.call(
            "catalog.policy_measure",
            &measure(&reviewed["preview_digest"]),
        )?;
        let size = &measured["result"]["size_check"];
        ensure!(
            status == 200
                && size["state"] == "fits"
                && size["measured"]["files"]
                    .as_u64()
                    .is_some_and(|files| files > 0)
                && measured["result"]["request_digest"] == reviewed["preview"]["request_digest"],
            "size with a reviewed exclusion: {measured}"
        );
        let (status, refusal) = self
            .editor
            .call("catalog.policy_measure", &measure(&json!("9".repeat(64))))?;
        ensure!(
            status >= 400 && refusal["result"].is_null(),
            "another review was measured: {refusal}"
        );
        let after = self.http_ok("catalog.policy_status", policy)?;
        ensure!(
            after["result"]["snapshot"] == before["result"]["snapshot"],
            "measuring changed the exclusions: {after}"
        );
        Ok(())
    }

    pub(super) fn source_changes(&mut self, service: &common::Service, extra: &Path) -> Result<()> {
        let id = service.reviewed_scope().index_id;
        // Prevent a scheduled folder watch from starting background indexing
        // between the source review and apply. The manual source jobs still run.
        service.watch_off()?;
        let detail = self.native_read("catalog.detail",json!({"catalog_detail":{"entity":{"kind":"index","id":id},"expected_catalog_revision":null}}))?;
        ensure!(
            detail["detail"]["item"]["value"]["backing"]["binding"]
                == service.project.binding.to_string(),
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
                let Some(draft) =
                    self.source_step("catalog.source_draft", input, json!(id), None, until)?
                else {
                    continue;
                };
                let token = draft["review"].as_str().context("source review token")?;
                let reviewed = &draft["result"]["draft"];
                let input = json!({"review":token,"confirm_text":name,"method":{"catalog_apply":{
                    "request":reviewed["request"],"preview_digest":reviewed["preview_digest"]}}});
                let review = common::catalog_receipts::Review::catalog(
                    &reviewed["preview"],
                    &reviewed["request"],
                    &reviewed["preview_digest"],
                );
                if let Some(applied) =
                    self.source_step("catalog.apply", input, json!(id), Some(review), until)?
                {
                    break (token.to_owned(), applied);
                }
            };
            let receipt = if applied["result"]["status"] == "catalog_receipt" {
                applied
            } else {
                let receipt = self.editor_ok(
                    "catalog.receipt",
                    json!({"review":token,"method":{"catalog_receipt":{}}}),
                )?;
                ensure!(
                    applied["result"]["receipt"] == receipt["result"]["receipt"]
                        && receipt["result"]["receipt"]["operation_id"].is_string(),
                    "original source receipt changed: {applied} / {receipt}"
                );
                receipt
            };
            let begin = &receipt["result"]["receipt"]["operation_id"];
            let observe = json!({"catalog_source_change_observation":{"begin_operation":begin}});
            let until = Instant::now() + Duration::from_secs(60);
            loop {
                let observation =
                    self.native_read("catalog.source_observation", observe.clone())?;
                let saved = &observation["observation"];
                ensure!(
                    saved["begin"]["metadata"]["operation_id"] == *begin,
                    "source change observation differs from the accepted begin: {observation}"
                );
                ensure!(
                    saved["job"]["state"] != "failed",
                    "reviewed source Configure job failed: {observation}"
                );
                if saved["completion"].is_object() {
                    break;
                }
                ensure!(
                    Instant::now() < until,
                    "source change did not complete: {observation}"
                );
            }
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
        self.a_reviewed_exclusion_is_measured(service)
    }
}
