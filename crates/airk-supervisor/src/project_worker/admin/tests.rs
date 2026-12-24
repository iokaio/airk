// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    service::{PROTOCOL_VERSION, WorkerIdentity},
};
use airk_mcp::local::{NativeRead, SettingsView};
use anyhow::Context;

fn identity() -> WorkerIdentity {
    WorkerIdentity {
        service: Incarnation::from_bytes([1; 16]),
        worker: Incarnation::from_bytes([2; 16]),
        project: Sha256Digest::from_bytes([3; 32]),
        fencing_generation: 1,
    }
}
fn grant() -> ConnectionGrant {
    ConnectionGrant {
        protocol: PROTOCOL_VERSION,
        identity: identity(),
        caller: Incarnation::from_bytes([4; 16]),
        token: Sha256Digest::from_bytes([5; 32]),
        ttl_ms: 1000,
        client: airk_core::usage::ClientFamily::Unknown,
        scope: None,
    }
}
fn query(native: Option<NativeRead>, tool: &str) -> protocol::Query {
    protocol::Query {
        read_attempt: None,
        frontend: None,
        tool: tool.into(),
        arguments: Default::default(),
        native,
        status_receipt: Default::default(),
    }
}

#[test]
fn administrative_purpose_accepts_only_native_reads_without_status_slot_camouflage() -> Result<()> {
    let role = SessionPurpose::NativeAdministrativeRead;
    validate_request(
        role,
        &query(
            Some(NativeRead::Settings {
                view: airk_core::native_reads::SettingsView::QuotaPolicy,
                cursor: None,
                max_bytes: 20 << 10,
            }),
            "",
        ),
    )?;
    assert!(validate_request(role, &query(None, "airk_search")).is_err());
    assert!(validate_request(role, &query(None, "airk_status")).is_err());
    assert!(
        validate_request(
            role,
            &query(
                Some(NativeRead::Settings {
                    view: airk_core::native_reads::SettingsView::QuotaPolicy,
                    cursor: None,
                    max_bytes: 20 << 10
                }),
                "airk_status"
            )
        )
        .is_err()
    );
    let mut mixed = query(
        Some(NativeRead::Settings {
            view: airk_core::native_reads::SettingsView::QuotaPolicy,
            cursor: None,
            max_bytes: 20 << 10,
        }),
        "",
    );
    mixed
        .arguments
        .insert("query".into(), serde_json::json!("private evidence"));
    assert!(validate_request(role, &mixed).is_err());
    Ok(())
}

#[test]
fn ordinary_live_scope_none_remains_refused_and_no_wire_role_can_authorize_it() -> Result<()> {
    let mut scopes = scopes::Scopes::new(identity(), true);
    assert!(redeem_scope(&mut scopes, &grant(), SessionPurpose::Evidence).is_err());
    assert!(check_scope(&scopes, None, SessionPurpose::Evidence).is_err());
    assert!(
        redeem_scope(
            &mut scopes,
            &grant(),
            SessionPurpose::NativeAdministrativeRead
        )?
        .is_none()
    );
    check_scope(&scopes, None, SessionPurpose::NativeAdministrativeRead)?;
    let mut wire = serde_json::to_value(grant())?;
    wire["purpose"] = serde_json::json!("native_administrative_read");
    assert!(serde_json::from_value::<ConnectionGrant>(wire).is_err());
    Ok(())
}

#[tokio::test]
async fn administrative_native_reads_retain_actual_complete_handler_pages() -> Result<()> {
    let root = airk_host::test_support::tempdir()?;
    let base = root.path().canonicalize()?;
    let source = base.join("source");
    std::fs::create_dir(&source)?;
    let kernel = airk_kernel::Kernel::open(&source, Some(base.join("data")))
        .context("admin fixture: open private native Kernel")?;
    // This fresh data root has no configured model. Native initialize creates
    // the canonical empty publication without scanning any source directory;
    // configuring roots is not a substitute for that storage lifecycle step.
    assert!(!kernel.data_dir().join("models/local").exists());
    let initialized = kernel
        .initialize()
        .context("admin fixture: initialize empty native publication before configuring roots")?;
    assert_eq!(initialized.files, 0);
    assert!(initialized.publication.is_some());
    // Real native Roots metadata exceeds the minimum supported page budget.
    // Build sibling sources outside the primary/data roots, without files or
    // an index scan. Unix backslashes are ordinary filename bytes but escape
    // in JSON, retaining the oversized metadata below macOS PATH_MAX. Windows
    // uses canonical extended paths to exercise its long-path support.
    let (depths, padding) = if cfg!(windows) { (8, "x") } else { (4, "\\") };
    let mut external = base.join("external");
    for depth in 0..depths {
        external = external.join(format!("segment-{depth}-{}", padding.repeat(170)));
    }
    for n in 0..16 {
        let path = external.join(format!("root-{n:02}"));
        std::fs::create_dir_all(&path)?;
        kernel
            .add_root(&format!("metadata-source-{n:02}"), &path)
            .with_context(|| format!("admin fixture: configure native source root {n}"))?;
    }
    let project = airk_core::service::ProjectRegistration::new(
        kernel.root().to_str().unwrap().into(),
        kernel.data_dir().to_str().unwrap().into(),
        kernel.collection().into(),
    )?
    .binding;
    let input_path = root.path().join("quota-input.json");
    std::fs::write(
        &input_path,
        serde_json::to_vec(
            &kernel
                .quota_policy()
                .context("admin fixture: read quota input policy")?,
        )?,
    )?;
    let input = airk_host::service_configuration::input(&input_path, 16384)
        .context("admin fixture: capture native settings input")?;
    let roots_document = serde_json::json!({"project":project,"value":kernel.roots().context("admin fixture: capture complete expected Roots body")?});
    assert!(serde_json::to_vec(&roots_document)?.len() > 20 << 10);
    let mut tools = airk_mcp::local::LocalTools::new(kernel)
        .await
        .context("admin fixture: start canonical LocalTools")?;
    for mut native in [
        NativeRead::Settings {
            view: SettingsView::Roots,
            cursor: None,
            max_bytes: 20 << 10,
        },
        NativeRead::Settings {
            view: SettingsView::QuotaStatus,
            cursor: None,
            max_bytes: 20 << 10,
        },
        NativeRead::ValidateSettings {
            view: SettingsView::QuotaPolicy,
            input: input.clone(),
            cursor: None,
            max_bytes: 20 << 10,
        },
    ] {
        let roots = matches!(
            &native,
            NativeRead::Settings {
                view: SettingsView::Roots,
                ..
            }
        );
        let mut assembled = serde_json::Value::Null;
        let mut pages = 0;
        let mut expected_digest = None;
        let family = match &native {
            NativeRead::Settings {
                view: SettingsView::Roots,
                ..
            } => "native Roots",
            NativeRead::Settings {
                view: SettingsView::QuotaStatus,
                ..
            } => "native QuotaStatus",
            NativeRead::ValidateSettings { .. } => "native ValidateSettings",
            _ => "native administrative read",
        };
        loop {
            let request = query(Some(native.clone()), "");
            validate_request(SessionPurpose::NativeAdministrativeRead, &request)?;
            let expected = tools
                .read_native(native.clone(), project)
                .await
                .with_context(|| format!("admin fixture: {family} page {pages}"))?;
            // The actual worker's normal QueryResult path is unchanged; this frame
            // retains the complete canonical NativeRead value, not a report subset.
            let reply = protocol::QueryResult {
                read_admission: None,
                result: expected.clone(),
                status_receipt: tools.status_receipt(),
                rebind: false,
            };
            let mut frame = Vec::new();
            crate::service_ipc::write_frame(&mut frame, &reply)
                .context("admin fixture: serialize complete worker result frame")?;
            let decoded: protocol::QueryResult =
                crate::service_ipc::read_frame(&mut frame.as_slice())
                    .context("admin fixture: decode complete worker result frame")?
                    .unwrap();
            assert_eq!(decoded.result, expected);
            let page: airk_kernel::usage_page::Page = serde_json::from_value(decoded.result)?;
            if let Some(digest) = &expected_digest {
                assert_eq!(digest, &page.digest);
            } else {
                expected_digest = Some(page.digest.clone());
            }
            for record in page.items {
                airk_kernel::usage_page::assemble(&mut assembled, record)?;
            }
            pages += 1;
            if let Some(cursor) = page.cursor {
                match &mut native {
                    NativeRead::Settings { cursor: next, .. }
                    | NativeRead::ValidateSettings { cursor: next, .. } => *next = Some(cursor),
                    _ => anyhow::bail!("unexpected paged native read"),
                }
            } else {
                break;
            }
        }
        if roots {
            assert!(
                pages > 1,
                "real native Roots body did not exercise continuation"
            );
            assert_eq!(assembled, roots_document);
        }
    }
    tools.close().await?;
    Ok(())
}

#[test]
fn private_admin_grant_request_retains_exact_worker_and_nonce() -> Result<()> {
    let nonce = Incarnation::from_bytes([6; 16]);
    let command = protocol::Command::GrantAdmin {
        identity: identity(),
        caller: grant().caller,
        nonce,
    };
    let mut frame = Vec::new();
    crate::service_ipc::write_frame(&mut frame, &command)?;
    let parsed: protocol::Command = crate::service_ipc::read_frame(&mut frame.as_slice())?.unwrap();
    assert!(
        matches!(parsed,protocol::Command::GrantAdmin {identity:worker,nonce:observed,..} if worker==identity() && observed==nonce)
    );
    Ok(())
}

/// The tree uses the installed authority of one folder and one live attempt.
#[test]
fn a_location_tree_needs_the_installed_folder_and_an_evidence_session() -> Result<()> {
    let member = |index: &str| -> Result<NativeRead> {
        Ok(serde_json::from_value(
            serde_json::json!({"location_tree": {
                "index_id": index,
                "roots": [{"source_root_id": "src_33333333333333333333333333333333", "aliases": []}],
                "include": [], "exclude": [], "required": [], "repositories": [],
                "parent": null, "depth": 1, "repositories_only": false, "position": 0,
                "limit": 32, "max_bytes": 262_144, "directories": 1024, "gaps": 16,
            }}),
        )?)
    };
    let index = "idx_11111111111111111111111111111111";
    let service = Incarnation::from_bytes([1; 16]);
    let authority = airk_core::service::ScopedReadRef {
        schema: 1,
        lease_generation: 1,
        index_id: index.parse()?,
        selection: airk_core::scoped_reads::SelectionScopeRef {
            owner: airk_core::scoped_reads::SelectionOwnerKind::Agent,
            grant_nonce: Incarnation::from_bytes([6; 16]),
            service_instance: service,
            scope_identity: Sha256Digest::from_bytes([7; 32]),
            catalog_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
        },
        fingerprint: Sha256Digest::from_bytes([8; 32]),
    };
    let attempt = serde_json::from_value(serde_json::json!({
        "schema": 1, "request_id": "11111111111111111111111111111111",
        "clock": "unix_monotonic", "expires_monotonic_ns": 9, "remaining_ns": 9,
    }))?;
    let mut request = query(Some(member(index)?), "");
    request.read_attempt = Some(attempt);
    validate_request(SessionPurpose::Evidence, &request)?;
    validate_native_allocations(&request, Some(authority))?;

    assert!(validate_request(SessionPurpose::NativeAdministrativeRead, &request).is_err());
    let mut named = query(Some(member(index)?), "airk_status");
    named.read_attempt = request.read_attempt;
    assert!(validate_request(SessionPurpose::Evidence, &named).is_err());
    assert!(validate_native_allocations(&request, None).is_err());
    let mut foreign = query(Some(member("idx_22222222222222222222222222222222")?), "");
    foreign.read_attempt = request.read_attempt;
    assert!(validate_native_allocations(&foreign, Some(authority)).is_err());
    request.read_attempt = None;
    assert!(validate_native_allocations(&request, Some(authority)).is_err());
    Ok(())
}
