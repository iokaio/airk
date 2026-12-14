// SPDX-License-Identifier: Apache-2.0
//! Launch the packaged browser shell and editor management callback against the fixture.
use super::{Catalog, common, exchange, http_request};
use airk_core::service::{ControlMethod, ControlResponse};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// The saved settings of one index, as the index page reads them.
const SETTINGS: [&str; 7] = [
    "extraction_policy",
    "vector_selection",
    "vector_status",
    "roots",
    "scan_limits",
    "quota_policy",
    "quota_status",
];

pub(super) enum View<'a> {
    Management(&'a Path),
    Exports(u64),
}

pub(super) fn run(
    catalog: &Catalog<'_>,
    service: &common::Service,
    cli: &Path,
    view: View<'_>,
) -> Result<()> {
    let (export_revision, setup) = match view {
        View::Management(root) => (
            None,
            Some(json!({"source":root.join("source"),"data":root.join("data")})),
        ),
        View::Exports(revision) => (Some(revision), None),
    };
    ensure!(
        export_revision.is_none() || std::env::var_os("AIRK_TEST_CATALOG_CLIENT_PORT").is_some(),
        "a rendered export requires a headless client"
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
    let binding = service.project.binding.to_string();
    let settings = read_settings(catalog, &binding)?;
    let others = other_settings(catalog, &binding)?;
    let ControlResponse::Health { observation } = service.request(ControlMethod::Health) else {
        anyhow::bail!("fixture service health unavailable");
    };
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/admin/test");
    let mut descriptor = json!({"launch":launch,"settings":settings,
        "index":service.reviewed_scope().index_id,"binding":service.project.binding,
        "control":service.control,"version":env!("CARGO_PKG_VERSION"),"instance":observation.instance,
        "cli":cli.canonicalize()?,"exportRevision":export_revision,"setup":setup,"members":2});
    if let Ok(port) = std::env::var("AIRK_TEST_CATALOG_CLIENT_PORT") {
        use std::io::Read;
        use std::net::{Ipv4Addr, Shutdown, TcpStream};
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
        if export_revision.is_some() {
            return Ok(());
        }
        // The page offers only the change that applies, so the browser switched
        // meaning-based search off and on again. That publishes this index anew.
        let left = read_settings(catalog, &binding)?;
        changed_index_is_restored(&settings, &left)?;
        let untouched = other_settings(catalog, &binding)?;
        ensure!(!others.is_empty(), "the fixture has a second index");
        for (other, before) in &others {
            let after = untouched
                .get(other)
                .with_context(|| format!("index {other} left the list"))?;
            other_index_is_unchanged(before, after)
                .with_context(|| format!("index {other}, which the browser did not change"))?;
        }
        descriptor["settings"] = json!(left);
        descriptor["launch"] = Value::Null;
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

fn read_settings(catalog: &Catalog<'_>, binding: &str) -> Result<Vec<Value>> {
    SETTINGS
        .iter()
        .map(|view| {
            let input =
                json!({"usage_document":{"project":binding,"read":{"settings":{"view":view}}}});
            let until = Instant::now() + Duration::from_secs(30);
            let mut waits = BTreeMap::<&str, u32>::new();
            loop {
                let (status, output) = catalog.browser("usage.document", &input)?;
                let Some(reason) = settling(&output) else {
                    ensure!(
                        status == 200,
                        "browser settings refused {view} of {binding}: {output}"
                    );
                    if !waits.is_empty() {
                        println!("{view} of {binding} was read again: {waits:?}");
                    }
                    return Ok(json!({"input":input,"output":output}));
                };
                *waits.entry(reason).or_default() += 1;
                ensure!(
                    Instant::now() < until,
                    "{view} of {binding} was read again for 30 seconds: {waits:?}, at last {output}"
                );
                std::thread::sleep(Duration::from_millis(100));
            }
        })
        .collect()
}

/// Two replies say only that AIRK is still at work, so the read is made again:
/// - The native service drops a read without a reply when the catalog changes while it answers.
/// - Space is reserved for a write that has not ended, so the sizes are about to change.
fn settling(output: &Value) -> Option<&'static str> {
    let dropped = json!({
        "message": "native project read failed; see the complete result",
        "native": {"code": "service_request_outcome_unknown", "status": "failure"},
        "status": "usage_read_failed",
    });
    if output["error"]["code"] == "usage_read_failed" && output["error"]["native"] == dropped {
        return Some("dropped read");
    }
    let reserved = &output["result"]["document"]["active_reservations"];
    reserved
        .as_u64()
        .is_some_and(|count| count > 0)
        .then_some("reserved space")
}

/// The saved settings of each other index in the fixture.
fn other_settings(catalog: &Catalog<'_>, changed: &str) -> Result<BTreeMap<String, Vec<Value>>> {
    let (status, list) = catalog.browser(
        "indexes.list",
        &json!({"projects":{"after":null,"revision":null,"limit":32}}),
    )?;
    ensure!(status == 200, "fixture index list: {list}");
    list["result"]["page"]["projects"]
        .as_array()
        .context("fixture index list has no rows")?
        .iter()
        .filter_map(|project| project["registration"]["binding"].as_str())
        .filter(|binding| *binding != changed)
        .map(|binding| Ok((binding.to_owned(), read_settings(catalog, binding)?)))
        .collect()
}

/// Free space on the drive, which other programs change at any time.
const FREE_DISK: [&str; 3] = [
    "quota_status/physical_capacity/available_growth_bytes",
    "quota_status/physical_capacity/available_to_caller_bytes",
    "quota_status/physical_capacity/free_bytes",
];
/// Space in use, which AIRK's own files change: reading an index adds to its usage log.
const USED: [&str; 3] = [
    "quota_status/used_bytes",
    "quota_status/collections/catalog-primary/used_bytes",
    "quota_status/collections/catalog-secondary/used_bytes",
];
/// What the service computes anew when it publishes an index. None of it is a setting.
const PUBLISHED: [&str; 6] = [
    "extraction_policy/publication",
    "vector_selection/publication",
    "roots/generation",
    "vector_status/discovery_readiness/epoch",
    "vector_status/semantic_readiness/first_ready_unix_ms",
    "vector_status/semantic_readiness/fully_ready_unix_ms",
];

/// Every setting is as the browser found it. The index it switched off and on has a newer publication.
fn changed_index_is_restored(before: &[Value], after: &[Value]) -> Result<()> {
    let mut allowed = PUBLISHED.to_vec();
    allowed.extend(FREE_DISK);
    allowed.extend(USED);
    only_differs_in(before, after, &allowed)?;
    storage_is_valid(after, "catalog-primary")?;

    let version = |rows: &[Value], path: &str| {
        field(rows, path)?
            .as_str()
            .and_then(|publication| publication.split(':').nth(2))
            .and_then(|version| version.parse::<u64>().ok())
            .with_context(|| format!("{path} names no version"))
    };
    let number = |rows: &[Value], path: &str| {
        field(rows, path)?
            .as_u64()
            .with_context(|| format!("{path} is not a number"))
    };
    let published = version(after, "extraction_policy/publication")?;
    ensure!(
        published > version(before, "extraction_policy/publication")?,
        "switching meaning-based search off and on published nothing"
    );
    ensure!(
        field(after, "vector_selection/publication")?
            == field(after, "extraction_policy/publication")?
            && number(after, "roots/generation")? == published
            && number(before, "roots/generation")?
                == version(before, "extraction_policy/publication")?,
        "the settings name different versions of one index"
    );
    let epoch = "vector_status/discovery_readiness/epoch";
    let fresh = field(after, epoch)?.as_str().context("no epoch")?;
    ensure!(
        fresh.len() == 32
            && fresh.bytes().all(|byte| byte.is_ascii_hexdigit())
            && field(before, epoch)? != fresh,
        "the new publication kept its epoch: {fresh}"
    );
    for path in [
        "vector_status/semantic_readiness/first_ready_unix_ms",
        "vector_status/semantic_readiness/fully_ready_unix_ms",
    ] {
        ensure!(
            number(after, path)? > number(before, path)?,
            "{path} is not later than before"
        );
    }
    Ok(())
}

/// The browser did not touch this index, so nothing it publishes may change either.
fn other_index_is_unchanged(before: &[Value], after: &[Value]) -> Result<()> {
    let mut allowed = FREE_DISK.to_vec();
    allowed.extend(USED);
    only_differs_in(before, after, &allowed)?;
    storage_is_valid(after, "catalog-secondary")
}

fn storage_is_valid(rows: &[Value], collection: &str) -> Result<()> {
    let own = format!("quota_status/collections/{collection}");
    for (used, limit) in [
        (
            "quota_status/used_bytes".to_owned(),
            "quota_status/root_limit_bytes".to_owned(),
        ),
        (format!("{own}/used_bytes"), format!("{own}/limit_bytes")),
    ] {
        let bytes = field(rows, &used)?.as_u64();
        let most = field(rows, &limit)?.as_u64();
        ensure!(
            bytes.is_some_and(|bytes| bytes > 0) && most.is_some() && bytes <= most,
            "{used} is {bytes:?} of {most:?}"
        );
    }
    for path in FREE_DISK {
        ensure!(field(rows, path)?.is_u64(), "{path} is not a size");
    }
    Ok(())
}

/// One field of the setting `view`, as `view/field/field`.
fn field<'a>(rows: &'a [Value], path: &str) -> Result<&'a Value> {
    let (view, rest) = path.split_once('/').context("a path starts with a view")?;
    let at = SETTINGS
        .iter()
        .position(|setting| *setting == view)
        .with_context(|| format!("unknown view {view}"))?;
    rows[at]["output"]["result"]["document"]
        .pointer(&format!("/{rest}"))
        .with_context(|| format!("{path} was not reported"))
}

fn only_differs_in(before: &[Value], after: &[Value], allowed: &[&str]) -> Result<()> {
    let mut found = Vec::new();
    for (view, (before, after)) in SETTINGS.iter().zip(before.iter().zip(after)) {
        ensure!(
            before["input"] == after["input"],
            "the same read is compared"
        );
        let document = |row: &Value| row["output"]["result"]["document"].clone();
        let envelope = |row: &Value| {
            let mut output = row["output"].clone();
            output["result"]["document"] = Value::Null;
            output
        };
        ensure!(
            envelope(before) == envelope(after),
            "the {view} reply changed shape"
        );
        differences(view, &document(before), &document(after), &mut found);
    }
    found.retain(|(path, _)| !allowed.contains(&path.as_str()));
    ensure!(
        found.is_empty(),
        "the browser journey left other changes: {found:?}"
    );
    Ok(())
}

fn differences(path: &str, before: &Value, after: &Value, found: &mut Vec<(String, String)>) {
    if let (Value::Object(one), Value::Object(two)) = (before, after) {
        let keys: BTreeSet<_> = one.keys().chain(two.keys()).collect();
        for key in keys {
            let path = format!("{path}/{key}");
            match (one.get(key), two.get(key)) {
                (Some(before), Some(after)) => differences(&path, before, after, found),
                // A field that appears or disappears is never one of the allowed changes.
                (before, after) => found.push((
                    format!("{path} (missing)"),
                    format!("{before:?} -> {after:?}"),
                )),
            }
        }
    } else if before != after {
        found.push((path.to_owned(), format!("{before} -> {after}")));
    }
}
