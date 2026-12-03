// SPDX-License-Identifier: Apache-2.0
//! Launch the packaged browser shell and editor management callback against the fixture.
use super::{Catalog, common, exchange, http_request};
use airk_core::service::{ControlMethod, ControlResponse};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::{
    path::Path,
    process::{Command, Stdio},
};

pub(super) enum View<'a> {
    Management(&'a Path),
    Exports(u64),
    Recovery(&'a serde_json::Value),
}

pub(super) fn run(
    catalog: &Catalog<'_>,
    service: &common::Service,
    cli: &Path,
    view: View<'_>,
) -> Result<()> {
    let (export_revision, setup, recovery) = match view {
        View::Management(root) => (
            None,
            Some(json!({"source":root.join("source"),"data":root.join("data")})),
            None,
        ),
        View::Exports(revision) => (Some(revision), None, None),
        View::Recovery(snapshot) => (None, None, Some(snapshot)),
    };
    ensure!(
        (export_revision.is_none() && recovery.is_none())
            || std::env::var_os("AIRK_TEST_CATALOG_CLIENT_PORT").is_some(),
        "a rendered export or recovery requires a headless client"
    );
    let launch = if std::env::var_os("AIRK_TEST_CATALOG_CLIENT_PORT").is_some() {
        let host = format!("127.0.0.1:{}", catalog.port);
        let origin = format!("http://{host}");
        let target = "/admin/spaces/service/manage/index-library";
        let reply = exchange(
            catalog.port,
            http_request(
                "POST",
                airk_ipc::http_access::LAUNCH_PATH,
                &[
                    ("Host", &host),
                    ("Origin", &origin),
                    ("Sec-Fetch-Site", "same-origin"),
                    ("Authorization", &catalog.bearer),
                    ("X-AIRK-Request", "1"),
                    ("Content-Type", "application/json"),
                ],
                &json!({"target":target}).to_string(),
            ),
        )?;
        ensure!(
            reply.status == 200,
            "browser launch admission returned {}",
            reply.status
        );
        let response = reply.json();
        let proof = response["proof"]
            .as_str()
            .context("missing single-use browser launch proof")?;
        Some(format!(
            "{origin}{}?l={proof}",
            airk_ipc::http_access::ENTER_PATH
        ))
    } else {
        None
    };
    let mut settings = Vec::new();
    for view in [
        "extraction_policy",
        "vector_selection",
        "vector_status",
        "roots",
        "scan_limits",
        "quota_policy",
        "quota_status",
    ] {
        let input = json!({"usage_document":{"project":service.project.binding,"read":{"settings":{"view":view}}}});
        let (status, output) = catalog.browser("usage.document", &input)?;
        ensure!(status == 200, "browser settings refused {view}");
        settings.push(json!({"input":input,"output":output}));
    }
    let ControlResponse::Health { observation } = service.request(ControlMethod::Health) else {
        anyhow::bail!("fixture service health unavailable");
    };
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/admin/test");
    let mut descriptor = json!({"launch":launch,"settings":settings,
        "index":service.reviewed_scope().index_id,"binding":service.project.binding,
        "control":service.control,"version":env!("CARGO_PKG_VERSION"),"instance":observation.instance,
        "cli":cli.canonicalize()?,"exportRevision":export_revision,"setup":setup,"recoverSnapshot":recovery,"members":2});
    if let Ok(port) = std::env::var("AIRK_TEST_CATALOG_CLIENT_PORT") {
        use std::io::Read;
        use std::net::{Ipv4Addr, Shutdown, TcpStream};
        use std::time::{Duration, Instant};
        let port: u16 = port.parse()?;
        let peer = (Ipv4Addr::LOCALHOST, port).into();
        let mut stream = TcpStream::connect_timeout(&peer, Duration::from_secs(5))?;
        let local = stream.local_addr()?;
        let deadline = Instant::now() + Duration::from_secs(3);
        while !airk_ipc::tcp_peer::recheck(peer, local) {
            ensure!(
                airk_ipc::tcp_peer::account(peer, local) != airk_ipc::tcp_peer::Account::Foreign
                    && Instant::now() < deadline,
                "browser client ownership unavailable"
            );
            std::thread::yield_now();
        }
        descriptor["nonce"] = json!(std::env::var("AIRK_TEST_CATALOG_CLIENT_NONCE")?);
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        stream.set_read_timeout(Some(Duration::from_secs(120)))?;
        serde_json::to_writer(&mut stream, &descriptor)?;
        stream.shutdown(Shutdown::Write)?;
        let mut outcome = String::new();
        stream.take(128).read_to_string(&mut outcome)?;
        ensure!(
            outcome == "ok",
            "independent headless browser client: {outcome}"
        );
        descriptor
            .as_object_mut()
            .context("fixture descriptor")?
            .remove("nonce");
        if export_revision.is_some() || recovery.is_some() {
            return Ok(());
        }
        descriptor["launch"] = serde_json::Value::Null;
        descriptor["members"] = json!(3);
    }
    let mut child = Command::new("node")
        .arg(directory.join("catalogJourney.mjs"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    serde_json::to_writer(
        child.stdin.take().context("browser fixture input closed")?,
        &descriptor,
    )?;
    let done = child.wait_with_output()?;
    ensure!(
        done.status.success(),
        "catalog browser/editor journey: {}",
        String::from_utf8_lossy(&done.stderr)
    );
    Ok(())
}
