// SPDX-License-Identifier: Apache-2.0
//! Service-owned retention changes and cited lexical evidence.
use super::*;
use airk_core::retention::RetainedProfile;

// Keep positive transport flags and exact scoped members before unwrapping.
fn retained_body(reply: &Value, index: IndexId, label: &str) -> Result<Value> {
    airk_core::index_catalog::encoded_size(reply, 3 * airk_core::MAX_RESPONSE_BYTES + 4096)?;
    ensure!(
        reply.is_object()
            && reply
                .get("isError")
                .is_none_or(|flag| flag == &json!(false)),
        "{label} outer error flag; complete bounded reply: {reply}"
    );
    let value = body(reply)?;
    let members = value["members"]
        .as_array()
        .with_context(|| format!("{label} members absent: {reply}"))?;
    ensure!(
        members.len() == 1
            && members[0]["index_id"] == json!(index)
            && members[0]["outcome"] == "complete"
            && members[0]["is_error"] == false,
        "{label} exact positive member changed: {reply}"
    );
    Ok(value)
}
/// U110: a positive one-index open MCP read has no combined member wrapper:
/// its body is the index's own result and its `scope` names that index.
fn retained_mcp_body(wire: &Value, index: IndexId, label: &str) -> Result<Value> {
    airk_core::index_catalog::encoded_size(wire, 3 * airk_core::MAX_RESPONSE_BYTES + 8192)?;
    ensure!(wire.get("error").is_none(), "{label} RPC error: {wire}");
    let reply = wire
        .get("result")
        .filter(|value| value.is_object())
        .with_context(|| format!("{label} RPC result absent: {wire}"))?;
    ensure!(
        reply
            .get("isError")
            .is_none_or(|flag| flag == &json!(false)),
        "{label} outer error flag; complete bounded reply: {reply}"
    );
    let value = body(reply)?;
    ensure!(
        value["read_scope"]["index_ids"] == json!([index]) && value.get("members").is_none(),
        "{label} one-index open read changed: {reply}"
    );
    Ok(value)
}

async fn configure(f: &Fixture, nonce: u8, draft: Value) -> Result<()> {
    let project = f.registrations[2].binding;
    fixture_job(f, 2, airk_core::service::JobKind::Inspect).await?;
    let prepared = Ctl::new()
        .args(["service", "prepare-configuration", "--runtime-dir"])
        .arg(&f.control)
        .arg("--service-project")
        .arg(project.to_string())
        .input(serde_json::to_vec(&draft)?)
        .output()?;
    ensure!(
        prepared.status.success(),
        "configuration was not prepared: {}",
        String::from_utf8_lossy(&prepared.stderr)
    );
    let response = crate::common::registry::request(
        &f.control,
        ControlMethod::ConfigureProject {
            project,
            caller: airk_kernel::service_broker::new_instance_id()?,
            key: super::permanent_trim::policy_key(f, nonce).await?,
            request: Box::new(serde_json::from_slice(&prepared.stdout)?),
        },
    )
    .await?;
    let ControlResponse::Job { job } = response else {
        anyhow::bail!(
            "native retention Configure did not acknowledge exact job: {}",
            serde_json::to_string(&response)?
        );
    };
    let actual = wait_fixture_job(f, job.id).await?;
    ensure!(
        matches!(
            actual.outcome,
            Some(airk_core::service::JobOutcome::Succeeded { .. })
        ),
        "native retention Configure failed: {actual:?}"
    );
    Ok(())
}

#[tokio::test]
async fn usage_counters_rebind_reissues_the_same_read() -> Result<()> {
    let method = ControlMethod::NativeRead {
        project: serde_json::from_value(json!("11".repeat(32)))?,
        usage_client: airk_core::usage::ClientFamily::Unknown,
        request: airk_core::native_reads::NativeRead::UsageReport {
            days: 1,
            cursor: None,
            max_bytes: 20 << 10,
            format: airk_core::native_reads::ReportFormat::Json,
            price: None,
        },
    };
    let exact = serde_json::to_value(&method)?;
    let mut calls = 0;
    let response = crate::common::registry::settle(
        method,
        tokio::time::Instant::now() + Duration::from_secs(1),
        |request| {
            assert_eq!(serde_json::to_value(&request).unwrap(), exact);
            calls += 1;
            std::future::ready(Ok(if calls == 1 {
                ControlResponse::Failure {
                    code: "native_administrative_connection_rebind".into(),
                }
            } else {
                ControlResponse::NativeRead {
                    result: json!({"items": [], "cursor": null}),
                }
            }))
        },
    )
    .await?;
    assert!(matches!(response, ControlResponse::NativeRead { .. }));
    assert_eq!(calls, 2);
    Ok(())
}

#[tokio::test]
async fn retention_migration_preserves_scoped_lexical_evidence() -> Result<()> {
    let mut f = Fixture::new(true)?;
    f.session.project_ids = vec![f.projects[2]];
    f.session.index_ids = Some(vec![f.indexes[2]]);
    let registration = &f.registrations[2];
    let sources = ["api", "impl", "private", "api-other"]
        .map(|directory| {
            let path = Path::new(&registration.root)
                .join(directory)
                .join("policy.md");
            Ok::<_, anyhow::Error>((path.clone(), fs::read(path)?))
        })
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    let _service = f.start().await?;
    for (nonce, target) in [(161, RetainedProfile::Lean), (162, RetainedProfile::Rich)] {
        fixture_pause(&f, 2, false).await?;
        configure(
            &f,
            nonce,
            json!({"operation":"retained_profile","target":target}),
        )
        .await?;
        fixture_job(&f, 2, airk_core::service::JobKind::Index).await?;
        pause_quiescent_original(&f, 2).await?;
        at_rest(&f, &[2]).await?;
        let backend = f.resolve(&f.session).await?;
        let args = json!({"query":"boundaryneedle","mode":"lexical","limit":8,"max_bytes":8192,"verification":"off","response_mode":"full"});
        let native = native_read(backend.as_ref(), "airk_search", &args).await?;
        retained_body(&native, f.indexes[2], "retention native lexical")?;
        // U110: MCP reads the session's index whole as an open read and
        // compares in full with the same open read through the pipe.
        let mut mcp = McpSession::start(&f)?;
        let wire = super::open_read_support::mcp_matches_open_pipe(
            &f,
            &mut mcp,
            10,
            "airk_search",
            &args,
            "retention lexical MCP",
        )
        .await?;
        retained_mcp_body(&wire, f.indexes[2], "retention MCP lexical")?;
        // The migrated index exposes the new per-file report
        // through native and actual MCP, with full data.
        let mut reported: Option<Value> = None;
        for (call_id, reply_detail) in [(11, "lean"), (12, "rich")] {
            let info_args = json!({"path":"api/policy.md","reply_detail":reply_detail,"include_profile_families":true,"project_ids":[f.projects[2]],"index_ids":[f.indexes[2]],"member_availability":"require","verification":"off","response_mode":"full"});
            let info = native_read(backend.as_ref(), "airk_file_info", &info_args).await?;
            let wire = super::open_read_support::mcp_matches_open_pipe(
                &f,
                &mut mcp,
                call_id,
                "file_info",
                &info_args,
                "selected FileInfo actual MCP",
            )
            .await?;
            // The MCP read carries the same migrated per-file report.
            let file = retained_mcp_body(&wire, f.indexes[2], "retention MCP FileInfo")?;
            let report = file
                .get("profile_families")
                .with_context(|| format!("MCP FileInfo report absent; complete result: {file}"))?;
            ensure!(
                report["applied_file"]["applied_retention"]["profile"] == json!(target)
                    && report["applied_file"].get("legacy_detail").is_none()
                    && report["families"]
                        .as_array()
                        .is_some_and(|rows| rows.len() == 18)
                    && report["live_source_checked"] == false
                    && report["configured_collection_policy"]["revision"]["retained_profile"]
                        == json!(target)
                    && report["published_collection_policy"]["revision"]["retained_profile"]
                        == json!(target),
                "MCP FileInfo lost the migrated retention report: {report}"
            );
            let complete = retained_body(&info, f.indexes[2], "retention native FileInfo")?;
            let members = complete["members"]
                .as_array()
                .context("selected FileInfo members absent")?;
            ensure!(
                members.len() == 1
                    && members[0]["index_id"] == json!(f.indexes[2])
                    && members[0]["outcome"] == "complete"
                    && members[0]["is_error"] == false,
                "selected FileInfo returned wrong member"
            );
            let file = member_body(&complete, &members[0])?;
            // ConditionalRead flattens the serialized FileInfo payload. Typed
            // Rust .content remains an Option<T>; this is the actual JSON wire.
            let report = file.get("profile_families").with_context(|| {
                format!("flat selected FileInfo report absent; complete member: {file}")
            })?;
            ensure!(
                report["applied_file"]["applied_retention"]["profile"] == json!(target)
                    && report["applied_file"].get("legacy_detail").is_none(),
                "new retention was omitted or reinterpreted as legacy: {report}"
            );
            ensure!(
                report["families"]
                    .as_array()
                    .is_some_and(|rows| rows.len() == 18)
                    && report["live_source_checked"] == false,
                "selected report lost bounded family/saved-source basis"
            );
            ensure!(
                report["configured_collection_policy"]["revision"]["retained_profile"]
                    == json!(target)
                    && report["published_collection_policy"]["revision"]["retained_profile"]
                        == json!(target),
                "collection and applied selected profiles differ: {report}"
            );
            if let Some(previous) = &reported {
                assert_eq!(
                    report, previous,
                    "reply projection changed effective retained profile metadata"
                );
            } else {
                reported = Some(report.clone());
            }
        }
        drop(mcp);
        backend.close();
        backend.shutdown().await?;
    }
    for (path, bytes) in sources {
        ensure!(
            fs::read(path)? == bytes,
            "retention migration modified source bytes"
        );
    }
    Ok(())
}

/// Drain ordinary work for one fixture index, then pause it with no pending
/// or running job in the same metadata snapshot.
pub(super) async fn pause_quiescent_original(f: &Fixture, index: usize) -> Result<()> {
    let project = f.registrations[index].binding;
    let sql = Connection::open_with_flags(
        f.control.join("service-1.4.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    sql.busy_timeout(Duration::from_secs(2))?;
    // Progress deliberately reports bounded cached work plus pending jobs. This
    // one read-only SQL statement observes actual Pending/Running and pause in
    // the same metadata snapshot, including a job claimed between observations.
    let counts = || -> Result<(bool, u32, u32)> {
        Ok(sql.query_row("SELECT p.paused,coalesce(sum(j.state='pending'),0),coalesce(sum(j.state='running'),0) FROM projects p LEFT JOIN service_jobs j ON j.project=p.binding AND j.state IN('pending','running') WHERE p.binding=?1 GROUP BY p.paused",
            [project.to_string()],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?)))?)
    };
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut observations = Vec::new();
    for attempt in 0..4 {
        ensure!(
            Instant::now() < deadline,
            "shared90s quiescence budget expired before next explicit attempt: {}",
            json!(observations)
        );
        // These are explicit desired-state changes with observed acknowledgments,
        // never replay of a job mutation or cancellation of ordinary native work.
        fixture_pause(f, index, false).await?;
        let starting =
            crate::common::registry::request(&f.control, ControlMethod::Progress { project })
                .await?;
        eprintln!(
            "quiescence attempt {} unpaused: {}",
            attempt + 1,
            serde_json::to_string(&starting)?
        );
        observations.push(serde_json::to_value(starting)?);
        loop {
            let (paused, pending, running) = counts()?;
            ensure!(
                !paused,
                "fixture original pause changed unexpectedly during native drain"
            );
            if pending == 0 && running == 0 {
                break;
            }
            ensure!(
                Instant::now() < deadline,
                "native ordinary-work drain exceeded shared90s budget;attempt:{};pending:{};running:{};observations:{};service:{}",
                attempt + 1,
                pending,
                running,
                json!(observations),
                fs::read_to_string(f.owner.path().join("service.log")).unwrap_or_default()
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let before =
            crate::common::registry::request(&f.control, ControlMethod::Progress { project })
                .await?;
        fixture_pause(f, index, true).await?;
        let after =
            crate::common::registry::request(&f.control, ControlMethod::Progress { project })
                .await?;
        let actual = counts()?;
        eprintln!(
            "quiescence attempt {} pause+recheck atomic={:?};before:{};after:{}",
            attempt + 1,
            actual,
            serde_json::to_string(&before)?,
            serde_json::to_string(&after)?
        );
        observations.push(json!({"atomic":actual,"before":before,"after":after}));
        if actual == (true, 0, 0) && Instant::now() < deadline {
            return Ok(());
        }
        ensure!(
            Instant::now() < deadline,
            "pause raced actual ordinary work and shared90s drain budget expired: {}",
            json!(observations)
        );
        // A real native admission raced Pause. Preserve it, explicitly unpause
        // on the next bounded attempt and let its ordinary owner finish.
    }
    anyhow::bail!(
        "four explicit drain/Pause observations could not establish actual idle ownership: {}",
        json!(observations)
    )
}
