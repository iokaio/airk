// SPDX-License-Identifier: Apache-2.0
//! Loopback cache lookup exclusively for the private service test executable.
//! The scorer can return only an order over the native renderer's eligible IDs.
use super::{Context, Located, WorkingFiles, eligible_rows, items, ranking, verified_source};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    net::{Ipv4Addr, SocketAddrV4},
    path::Path,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
};

const MODEL: &str = "Qwen3-Reranker-4B";
const MODEL_SHA256: &str = "6ccaa5d2624041d796617f21437c208dfeecefd82e3ad740645935d95db571f9";
const MAX_REPLY: usize = 8192;

fn digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

struct Broker {
    addr: SocketAddrV4,
    token: String,
}

impl Broker {
    fn scoped(root: &str) -> Option<Self> {
        let addr: SocketAddrV4 = std::env::var("AIRK_STUDY_4B_ADDR").ok()?.parse().ok()?;
        let token = std::env::var("AIRK_STUDY_4B_TOKEN").ok()?;
        let scope = std::fs::canonicalize(std::env::var_os("AIRK_STUDY_4B_SCOPE_ROOT")?).ok()?;
        (addr.ip() == &Ipv4Addr::LOCALHOST
            && addr.port() != 0
            && digest(&token)
            && std::env::var("AIRK_STUDY_4B_MODEL_SHA256").ok().as_deref() == Some(MODEL_SHA256)
            && scope.is_dir()
            && std::fs::canonicalize(root).ok()?.starts_with(scope))
        .then_some(Self { addr, token })
    }
}

#[derive(Debug, PartialEq, Eq)]
enum TopPair {
    Unbounded,
    Tie,
    Strict,
}

type Ranked = (Vec<String>, Value, Option<TopPair>);

#[derive(Debug)]
pub(super) struct Decision {
    target: String,
    query: String,
    publication: Value,
    target_hash: Value,
    ids: Vec<String>,
    binding: String,
    response: Result<Ranked, &'static str>,
}

async fn exchange(
    broker: &Broker,
    arm: &str,
    input: &Value,
    binding: &str,
) -> Result<Value, &'static str> {
    let mut request = serde_json::to_vec(&json!({"schema":"airk.study.4b.request/1","arm":arm,
        "token":broker.token,"binding":binding,"input":input}))
    .map_err(|_| "study_invalid_request")?;
    if request.len() > 64 * 1024 {
        return Err("study_request_size");
    }
    request.push(b'\n');
    let mut stream = TcpStream::connect(broker.addr)
        .await
        .map_err(|_| "study_unavailable")?;
    stream
        .write_all(&request)
        .await
        .map_err(|_| "study_unavailable")?;
    let mut bytes = Vec::new();
    BufReader::new(stream)
        .take((MAX_REPLY + 1) as u64)
        .read_until(b'\n', &mut bytes)
        .await
        .map_err(|_| "study_unavailable")?;
    if bytes.len() > MAX_REPLY || bytes.last() != Some(&b'\n') {
        return Err("study_invalid_response");
    }
    serde_json::from_slice(&bytes).map_err(|_| "study_invalid_response")
}

fn verify(
    response: &Value,
    arm: &str,
    token: &str,
    binding: &str,
    ids: &[String],
) -> Result<Ranked, &'static str> {
    if response["token"] != token || response["binding"] != binding {
        return Err("study_wrong_binding");
    }
    if response["schema"] == "airk.study.4b.miss/1" {
        return Err(if arm == "study-no4b" {
            "study_control"
        } else {
            "study_cache_miss"
        });
    }
    if arm != "study-4b" {
        return Err("study_control");
    }
    if response["schema"] != "airk.study.4b.response/1"
        || response["model"] != MODEL
        || response["model_sha256"] != MODEL_SHA256
        || !response["receipt_sha256"].as_str().is_some_and(digest)
        || !response["scoring_us"].as_u64().is_some_and(|v| v > 0)
    {
        return Err("study_invalid_provenance");
    }
    let order: Vec<String> =
        serde_json::from_value(response["ordered"].clone()).map_err(|_| "study_invalid_order")?;
    if order.len() != ids.len()
        || order.iter().collect::<BTreeSet<_>>() != ids.iter().collect::<BTreeSet<_>>()
    {
        return Err("study_invalid_order");
    }
    // Older frozen brokers report order only and remain eligible for the original single hint.
    let pair = if let Some(raw) = response.get("scores") {
        let values: Vec<f64> =
            serde_json::from_value(raw.clone()).map_err(|_| "study_invalid_scores")?;
        if values.len() != ids.len() || !values.iter().all(|v| (0.0..=1.0).contains(v)) {
            return Err("study_invalid_scores");
        }
        let mut indices: Vec<_> = (0..ids.len()).collect();
        indices.sort_by(|&a, &b| values[b].partial_cmp(&values[a]).unwrap());
        if !indices.iter().map(|&i| &ids[i]).eq(order.iter()) {
            return Err("study_invalid_scores");
        }
        match indices.as_slice() {
            [first, second, rest @ ..]
                if rest
                    .first()
                    .is_none_or(|&next| values[*second] > values[next]) =>
            {
                Some(if values[*first] == values[*second] {
                    TopPair::Tie
                } else {
                    TopPair::Strict
                })
            }
            _ => Some(TopPair::Unbounded),
        }
    } else {
        None
    };
    Ok((
        order,
        json!({"model":MODEL,"model_sha256":MODEL_SHA256,"receipt_sha256":response["receipt_sha256"],
        "scoring_us":response["scoring_us"],"binding":binding}),
        pair,
    ))
}

pub(super) async fn evaluate(
    cx: &Context<'_>,
    folder: &Located,
    target: &str,
    reply: &Value,
    files: &WorkingFiles,
    returned: Option<&BTreeSet<u32>>,
    query: &str,
) -> Option<Decision> {
    let arm = cx.profile.as_deref()?;
    if !matches!(arm, "study-4b" | "study-no4b")
        || cx.s.prompt_ranking != "literal"
        || query.is_empty()
        || query.len() > 2048
    {
        return None;
    }
    let returned = returned?;
    if returned.is_empty() || returned.len() > 2048 {
        return None;
    }
    let rows = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        eligible_rows(
            &hooks,
            cx.key,
            (&folder.root, target),
            reply,
            files,
            Some(returned),
        )
    };
    if !(2..=16).contains(&rows.len()) {
        return None;
    }
    let proof = |path: &str| {
        items(reply, "links")
            .find(|link| link["path"] == path)?
            .get("content_hash")?
            .as_str()
            .filter(|s| digest(s))
    };
    let mut candidates = Vec::new();
    for row in &rows {
        candidates.push(json!({"id":row.id,"document":row.document,"test_hash":proof(&row.path)?}));
    }
    if !reply["target_hash"].as_str().is_some_and(digest) || !reply["hook_publication"].is_string()
    {
        return None;
    }
    let input = json!({"session":cx.key,"index":folder.index,"root":folder.root,"target":target,
        "publication":reply["hook_publication"],"target_hash":reply["target_hash"],"returned":returned,
        "clues":query,"candidates":candidates});
    let binding = format!("{:x}", Sha256::digest(serde_json::to_vec(&input).ok()?));
    let ids: Vec<_> = rows.iter().map(|row| row.id.clone()).collect();
    let response = if let Some(broker) = Broker::scoped(&folder.root) {
        let limit = Duration::from_millis(cx.s.deadline_after_tool_ms.min(100));
        match tokio::time::timeout(limit, exchange(&broker, arm, &input, &binding)).await {
            Ok(Ok(response)) => verify(&response, arm, &broker.token, &binding, &ids),
            Ok(Err(reason)) => Err(reason),
            Err(_) => Err("study_timeout"),
        }
    } else {
        Err("study_unbound")
    };
    let response = response.and_then(|order| {
        let root = Path::new(&folder.root)
            .canonicalize()
            .map_err(|_| "study_source_drift")?;
        let matches = |name: &str, hash: &str| {
            root.join(name)
                .canonicalize()
                .ok()
                .filter(|path| path.starts_with(&root))
                .and_then(|path| verified_source(path, hash))
                .is_some()
        };
        let paths: BTreeSet<_> = rows.iter().map(|r| r.path.as_str()).collect();
        if !matches(target, reply["target_hash"].as_str().unwrap_or(""))
            || !paths
                .into_iter()
                .all(|p| proof(p).is_some_and(|hash| matches(p, hash)))
        {
            return Err("study_source_drift");
        }
        Ok(order)
    });
    Some(Decision {
        target: target.into(),
        query: query.into(),
        publication: reply["hook_publication"].clone(),
        target_hash: reply["target_hash"].clone(),
        ids,
        binding,
        response,
    })
}

fn ambiguity(
    pair: Option<TopPair>,
    order: &[String],
    scores: &[(usize, &ranking::Candidate)],
) -> Option<&'static str> {
    let [first, second, ..] = order else {
        return None;
    };
    match pair? {
        TopPair::Unbounded => None,
        TopPair::Tie => Some("exact_model_tie"),
        TopPair::Strict => {
            let [(a, winner), (b, runner), rest @ ..] = scores else {
                return None;
            };
            (a > b
                && rest.first().is_none_or(|(c, _)| b > c)
                && winner.id == *second
                && runner.id == *first)
                .then_some("strict_top_two_reversal")
        }
    }
}

pub(super) fn apply(
    cx: &Context<'_>,
    reply: &Value,
    files: &mut WorkingFiles,
    target: &str,
    query: &str,
    rows: &[ranking::Candidate],
) -> Option<Value> {
    let decision = files.study.take()?;
    let arm = cx.profile.as_deref()?;
    let valid = decision.target == target
        && decision.query == query
        && decision.publication == reply["hook_publication"]
        && decision.target_hash == reply["target_hash"]
        && rows.iter().map(|r| &r.id).eq(decision.ids.iter());
    let result = if valid {
        decision.response
    } else {
        Err("study_input_drift")
    };
    let mut ambiguous = None;
    let mut literal = None;
    let (source, reason, model) = match result {
        Ok((order, model, pair)) => {
            if pair.is_some() {
                let scores = ranking::literal_scores(query, rows);
                let by_id: std::collections::BTreeMap<_, _> =
                    scores.iter().map(|(n, row)| (&row.id, n)).collect();
                literal = Some(rows.iter().map(|r| *by_id[&r.id]).collect::<Vec<_>>());
                if cx.s.covering_max_tests >= 2
                    && let Some(reason) = ambiguity(pair, &order, &scores)
                {
                    ambiguous = Some((reason, [order[0].clone(), order[1].clone()]));
                }
            }
            files.order = order
                .iter()
                .filter_map(|id| rows.iter().find(|r| &r.id == id))
                .map(|r| (r.path.clone(), r.test.clone()))
                .collect();
            ("study-4b", "applied", Some(model))
        }
        Err(reason) => ("literal", reason, None),
    };
    let mut audit = ranking::audit(arm, source, rows, &files.order, model, reason);
    audit["binding"] = json!(decision.binding);
    if let Some(scores) = literal {
        audit["literal_scores"] = json!(scores);
    }
    if let Some((reason, pair)) = ambiguous {
        audit["ambiguity"] = json!(reason);
        audit["ambiguous_pair"] = json!(pair);
    }
    Some(audit)
}

#[test]
fn study_order_requires_bound_real_model_evidence_and_an_exact_permutation() {
    let ids = vec!["first".into(), "second".into()];
    let good = json!({"schema":"airk.study.4b.response/1","token":"secret","binding":"request",
        "model":MODEL,"model_sha256":MODEL_SHA256,"receipt_sha256":"1".repeat(64),"scoring_us":7,"ordered":["second","first"]});
    let check = |r: &Value| verify(r, "study-4b", "secret", "request", &ids);
    assert_eq!(check(&good).unwrap().0, ["second", "first"]);
    assert_eq!(
        verify(&good, "study-no4b", "secret", "request", &ids).unwrap_err(),
        "study_control"
    );
    for (key, bad) in [
        ("token", json!("wrong")),
        ("binding", json!("other")),
        ("model_sha256", json!("0".repeat(64))),
        ("receipt_sha256", json!("bad")),
        ("scoring_us", json!(0)),
        ("ordered", json!(["first", "first"])),
        ("ordered", json!(["second"])),
        ("ordered", json!(["second", "foreign"])),
        ("scores", json!([0.7])),
        ("scores", json!([1.2, 0.7])),
        ("scores", json!([0.8, 0.3])),
    ] {
        let mut changed = good.clone();
        changed[key] = bad;
        assert!(check(&changed).is_err(), "accepted tampered {key}");
    }
}

#[test]
fn second_hint_matches_the_ten_preregistered_ambiguity_examples() {
    // Numeric examples from the prospective independent criterion. Divide ordinal model values
    // by five to use the broker's probability scale; the policy compares order and equality.
    let cases: &[(&[u8], &[usize], bool)] = &[
        (&[3, 3, 1], &[0, 0, 0], true),
        (&[3, 3, 3], &[2, 1, 0], false),
        (&[4, 3, 1], &[2, 5, 1], true),
        (&[4, 3, 1], &[5, 2, 1], false),
        (&[4, 3, 1], &[2, 1, 5], false),
        (&[4, 3, 3], &[2, 5, 1], false),
        (&[4, 3, 1], &[1, 5, 1], false),
        (&[4, 3], &[0, 0], false),
        (&[4, 3], &[0, 1], true),
        (&[5], &[4], false),
    ];
    let clues = ["one", "two", "three", "four", "five"];
    for &(scores, literal, expected) in cases {
        let rows: Vec<_> = literal
            .iter()
            .enumerate()
            .map(|(i, n)| ranking::Candidate {
                id: i.to_string(),
                path: "tests".into(),
                test: i.to_string(),
                document: clues[..*n].join(" "),
            })
            .collect();
        let ids: Vec<_> = rows.iter().map(|row| row.id.clone()).collect();
        let values: Vec<_> = scores.iter().map(|&v| f64::from(v) / 5.0).collect();
        let response = json!({"schema":"airk.study.4b.response/1","token":"token","binding":"request",
            "model":MODEL,"model_sha256":MODEL_SHA256,"receipt_sha256":"1".repeat(64),"scoring_us":1,
            "ordered":ids,"scores":values});
        let (order, _, pair) = verify(&response, "study-4b", "token", "request", &ids).unwrap();
        assert_eq!(
            ambiguity(
                pair,
                &order,
                &ranking::literal_scores(&clues.join(" "), &rows)
            )
            .is_some(),
            expected,
            "model={scores:?}, literal={literal:?}"
        );
    }
}

/// A fresh service libtest host for actor-visible 4B study hooks. Startup uses the
/// same first-start identity and catalog transaction as the native fixture.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "private 4B actor study host"]
async fn private_4b_actor_host() -> anyhow::Result<()> {
    use airk_core::service::{ControlMethod, ControlResponse};
    use airk_process::directory::OpenedDirectory;
    use anyhow::{Context as _, ensure};
    use std::ffi::OsStr;
    use std::io::Write;

    let root = std::fs::canonicalize(
        std::env::var_os("AIRK_STUDY_4B_HOST").context("missing study host")?,
    )?;
    let artifacts = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts")
        .canonicalize()?;
    ensure!(
        root.starts_with(&artifacts) && std::fs::read_dir(&root)?.next().is_none(),
        "expected a fresh private study directory"
    );
    let scope = std::fs::canonicalize(
        std::env::var_os("AIRK_STUDY_4B_SCOPE_ROOT").context("missing study scope")?,
    )?;
    ensure!(
        Broker::scoped(scope.to_str().context("non-UTF8 scope")?).is_some(),
        "missing scoped study broker"
    );
    let image = airk_host::runtime_pair::current_executable_sha256()?;
    ensure!(
        std::env::var("AIRK_STUDY_4B_HOST_SHA256")? == image,
        "private service executable pin differs"
    );
    let host = OpenedDirectory::open(&root)?;
    let state = crate::ipc::endpoint::create_root_at(&host, OsStr::new("state"))?;
    let _control = crate::ipc::endpoint::create_root_at(&state, OsStr::new("control"))?;
    let control = root.join("state/control");
    let lease = airk_store::service::ServiceLease::acquire(&control)?;
    drop(crate::service_runtime::first_start::ensure_catalog(lease)?);
    let root_for_service = control.clone();
    let mut service =
        tokio::spawn(async move { crate::service_runtime::serve(&root_for_service).await });
    let ready = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Ok(ControlResponse::Health { observation }) = crate::ipc::control::request_once(
                &control,
                ControlMethod::Health,
                env!("CARGO_PKG_VERSION"),
                None,
            )
            .await
            {
                return observation;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    });
    let health = tokio::select! {
        value=ready=>value.context("private service readiness deadline")?,
        value=&mut service=>{value??; anyhow::bail!("study service exited before readiness")}
    };
    ensure!(
        health.process_id == std::process::id()
            && health.executable_sha256 == image
            && health.catalog_clock.is_some(),
        "private host health diverged from activated study catalog"
    );
    let mut receipt = tempfile::NamedTempFile::new_in(&root)?;
    serde_json::to_writer(
        &mut receipt,
        &json!({"schema":"airk.study.4b.host/1","control":control,
        "pid":health.process_id,"image_sha256":image,"instance":health.instance,"clock":health.catalog_clock}),
    )?;
    receipt.flush()?;
    receipt.as_file().sync_all()?;
    receipt.persist_noclobber(root.join("ready.json"))?;
    match tokio::time::timeout(Duration::from_secs(21600), &mut service).await {
        Ok(result) => result??,
        Err(_) => {
            let result = crate::ipc::control::request_once(
                &control,
                ControlMethod::Shutdown,
                env!("CARGO_PKG_VERSION"),
                Some(health.instance),
            )
            .await?;
            ensure!(
                matches!(result, ControlResponse::Stopping),
                "study shutdown refused"
            );
            tokio::time::timeout(Duration::from_secs(60), service).await???;
        }
    }
    Ok(())
}
