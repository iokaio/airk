// SPDX-License-Identifier: Apache-2.0
//! Service-owned retention changes and cited lexical evidence.
use super::*;
use airk_core::retention::RetainedProfile;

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
async fn settings_rebind_reissues_the_same_read() -> Result<()> {
    let method = ControlMethod::NativeRead {
        project: serde_json::from_value(json!("11".repeat(32)))?,
        usage_client: airk_core::usage::ClientFamily::Unknown,
        request: airk_core::native_reads::NativeRead::Settings {
            view: airk_core::native_reads::SettingsView::QuotaPolicy,
            cursor: None,
            max_bytes: 20 << 10,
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
    let f = Fixture::new(true)?;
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
        let scope = f.indexes[2].to_string();
        let arguments = json!({"query":"boundaryneedle","limit":8,"sort":"path"});
        let owner = common::native::owner_evidence(
            &f.control,
            &scope,
            json!({"op":"search","input":{"query":"boundaryneedle","limit":8,"order":"path"}}),
            None,
            None,
        )
        .await?
        .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        let mut mcp = McpSession::start_configured(&f, &scope)?;
        let agent = agent_parity_body(&mcp.call_mcp(10, "search", arguments.clone())?["result"])?;
        let agent_rows = agent["result"]["output"]["results"]
            .as_array()
            .context("agent search rows")?;
        let airk_core::evidence_read::EvidenceResult::Search(search) = owner.result else {
            anyhow::bail!("owner search returned another operation");
        };
        assert_eq!(
            agent_rows,
            serde_json::to_value(&search.results)?.as_array().unwrap()
        );
        assert_eq!(search.results.len(), 4, "{search:?}");
        let expected = [
            "api/policy.md",
            "api-other/policy.md",
            "impl/policy.md",
            "private/policy.md",
        ];
        let mut paths = search
            .results
            .iter()
            .map(|row| row.path.as_str())
            .collect::<Vec<_>>();
        paths.sort_unstable();
        let mut ordered = expected;
        ordered.sort_unstable();
        assert_eq!(paths, ordered);
        for row in &search.results {
            assert_eq!(row.at.index_id, f.indexes[2]);
            let matched = sources
                .iter()
                .find(|(path, _)| path.ends_with(Path::new(&row.path)))
                .context("result is tied to a fixture source")?;
            assert_eq!(
                row.content_hash,
                Sha256Digest::from_bytes(<sha2::Sha256 as sha2::Digest>::digest(&matched.1).into())
            );
        }
        assert_eq!(
            agent["status"]["members"][0]["index_id"],
            json!(f.indexes[2])
        );
        assert_eq!(owner.context.publications.len(), 1);
        assert_eq!(
            agent["status"]["members"][0]["revision"],
            json!(owner.context.publications[0].revision)
        );
        let unoffered = mcp.call_mcp(11, "file_info", json!({"path":"api/policy.md"}))?;
        http::assert_open_read_refused(&unoffered)?;

        // The per-file report remains a kernel metadata read used to qualify the
        // migration. The retired generic tool no longer projects that report.
        let kernel = airk_kernel::Kernel::open_service_collection(
            &registration.root,
            Some(PathBuf::from(&registration.data_root)),
            &registration.collection,
        )?;
        let file = kernel.file_info_with_profile_families("api/policy.md", true)?;
        let report = serde_json::to_value(file.profile_families.context("profile family report")?)?;
        assert_eq!(report["families"].as_array().context("families")?.len(), 18);
        assert_eq!(report["live_source_checked"], false);
        assert!(report["applied_file"].get("legacy_detail").is_none());
        for pointer in [
            "/applied_file/applied_retention/profile",
            "/configured_collection_policy/revision/retained_profile",
            "/published_collection_policy/revision/retained_profile",
        ] {
            assert_eq!(report.pointer(pointer), Some(&json!(target)), "{report}");
        }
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
