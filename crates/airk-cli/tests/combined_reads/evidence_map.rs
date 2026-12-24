// SPDX-License-Identifier: Apache-2.0
//! T11: the map, the outline and the references through a running service, real
//! workers and the protected pipe. Group 0 holds `api` of folders 0 and 1, so
//! the exporter in one folder and the importer in the other are one selection
//! and everything else in those folders is outside it. Every expected row is
//! written from the files that a test saves.
use super::{
    super::*,
    evidence_delivery::{Gate, apply, ask},
    evidence_scenarios::{found, location, publish, refusal, set_rules},
};
use airk_core::{
    change_map::{ChangeMapReply, Relationship},
    evidence_read::{
        EvidenceReadError, EvidenceReadReply, EvidenceResult, OutlineRead, ReadOutput,
    },
    evidence_reference::{EvidenceReference, ReferenceOutcome, UncheckedCause, VerifyOutput},
    group_rules::RuleMode,
    result_page::ResultTotal,
    verification::SourceCheckState,
};

const LONG: Duration = Duration::from_secs(60);

const EXPORTER: [(&str, &str); 4] = [
    (
        "api/Cargo.toml",
        "[package]\nname = \"exporter\"\nversion = \"1.0.0\"\n",
    ),
    (
        "api/src/lib.rs",
        r#"use serde::Serialize;

#[derive(Serialize)]
pub struct Row {
    pub settlement_date: String,
}

pub fn export(out: &mut csv::Writer<Vec<u8>>, posted: Option<&str>) {
    if let Some(day) = posted {
        let row = Row { settlement_date: day.to_string() };
        out.serialize(row);
    }
}
"#,
    ),
    (
        "api/tests/test_export.py",
        r#"import pathlib

SOURCE = (pathlib.Path(__file__).resolve().parents[1] / "src" / "lib.rs").read_text()


def test_the_field_is_exported():
    assert "pub settlement_date: String" in SOURCE
"#,
    ),
    // Outside the group.
    (
        "impl/ledger.rs",
        "pub struct Row {\n    pub settlement_date: String,\n}\n",
    ),
];
const IMPORTER: [(&str, &str); 2] = [
    (
        "api/pyproject.toml",
        "[project]\nname = \"importer\"\nversion = \"1.0.0\"\n",
    ),
    (
        "api/load.py",
        r#"import csv


def load(path):
    for row in csv.DictReader(open(path)):
        yield row["settlement_date"]
"#,
    ),
];

fn asked(fixture: &Fixture, operation: Value) -> Value {
    json!({
        "base": {"kind": "named", "name": fixture.projects[0]},
        "operation": operation,
    })
}

fn map(fixture: &Fixture, limit: u32) -> Value {
    asked(
        fixture,
        json!({"op": "map", "input": {
            "subject": {"kind": "target", "target": "Row.settlement_date"}, "limit": limit}}),
    )
}

fn verify(fixture: &Fixture, reference: &str) -> Value {
    asked(
        fixture,
        json!({"op": "verify", "input": {"ref": reference}}),
    )
}

fn mapped(reply: &EvidenceReadReply) -> Result<&ChangeMapReply> {
    match &reply.result {
        EvidenceResult::Map(output) => Ok(output),
        other => anyhow::bail!("a map replied with {other:?}"),
    }
}

fn judged(reply: &EvidenceReadReply) -> Result<&VerifyOutput> {
    match &reply.result {
        EvidenceResult::Verify(output) => Ok(output),
        other => anyhow::bail!("a verification replied with {other:?}"),
    }
}

fn outlined(reply: &EvidenceReadReply) -> Result<&OutlineRead> {
    let EvidenceResult::Read(output) = &reply.result else {
        anyhow::bail!("an outline replied with {:?}", reply.result);
    };
    match output.as_ref() {
        ReadOutput::Outline(outline) => Ok(outline),
        other => anyhow::bail!("an outline read returned {other:?}"),
    }
}

async fn payouts() -> Result<(Fixture, impl Sized)> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let service = fixture.start().await?;
    publish(&fixture, 0, &EXPORTER).await?;
    publish(&fixture, 1, &IMPORTER).await?;
    Ok((fixture, service))
}

/// Role, support, folder, path and first line of each row.
fn rows(fixture: &Fixture, rows: &[Relationship]) -> Vec<String> {
    rows.iter()
        .map(|row| {
            let citation = &row.citations[0];
            let folder = fixture
                .indexes
                .iter()
                .position(|index| *index == citation.at.index_id);
            let line = match citation.location {
                airk_core::DocumentLocation::Lines { start, .. } => start,
                _ => 0,
            };
            let word = |value: Value| value.as_str().unwrap_or_default().to_owned();
            format!(
                "{} {} {}:{}:{line}",
                word(json!(row.role)),
                word(json!(row.support)),
                folder.map_or("?".into(), |folder| folder.to_string()),
                citation.at.path
            )
        })
        .collect()
}

/// The fixed scope refusal and nothing else.
fn fixed(error: &EvidenceReadError) {
    assert_eq!(error.code, "scoped_read_unavailable", "{error:?}");
    assert!(
        error.details.is_none() && error.context.is_none() && !error.retryable,
        "{error:?}"
    );
}

/// The writer in one folder and its possible reader in the other are one map.
/// Its pages join into the whole, a repeated request says the same, and a new
/// publication ends them.
#[tokio::test]
async fn a_map_joins_two_folders_and_a_refresh_ends_its_pages() -> Result<()> {
    let (fixture, _service) = payouts().await?;
    let whole = found(&fixture, map(&fixture, 32)).await?;
    assert_eq!(whole.status.members.len(), 2);
    let every = mapped(&whole)?;
    let expected = [
        "edit_site definition 0:api/src/lib.rs:5",
        "test source_check 0:api/tests/test_export.py:7",
        "possible_consumer shared_field 1:api/load.py:6",
        "edit_site assignment 0:api/src/lib.rs:10",
        "compatibility missing 0:api/src/lib.rs:10",
    ];
    assert_eq!(rows(&fixture, &every.relationships), expected);
    assert_eq!(every.total, ResultTotal::Exact { count: 5 });
    assert_eq!(whole.continuation, None);
    // Each cited file is stated once, and nothing outside the group is.
    let checked: Vec<_> = (every.verification.iter())
        .map(|file| (file.at.path.as_str(), file.check))
        .collect();
    let mut files = [
        (fixture.indexes[0], "api/src/lib.rs"),
        (fixture.indexes[0], "api/tests/test_export.py"),
        (fixture.indexes[1], "api/load.py"),
    ];
    files.sort_unstable();
    assert_eq!(
        checked,
        files
            .iter()
            .map(|(_, path)| (*path, SourceCheckState::Matched))
            .collect::<Vec<_>>()
    );
    ensure!(!serde_json::to_string(&whole)?.contains("ledger"));

    let mut request = map(&fixture, 2);
    let first = found(&fixture, request.clone()).await?;
    let mut joined = mapped(&first)?.relationships.clone();
    let mut token = first.continuation.clone();
    while let Some(next) = token {
        request["continuation"] = json!(next);
        request["context"] = json!(first.context);
        let page = found(&fixture, request.clone()).await?;
        // A repeated page is the same page.
        let again = found(&fixture, request.clone()).await?;
        assert_eq!(mapped(&page)?, mapped(&again)?);
        joined.extend(mapped(&page)?.relationships.clone());
        ensure!(joined.len() <= 5, "the pages do not end");
        token = page.continuation;
    }
    assert_eq!(joined, every.relationships);

    // Page two after a refresh.
    request["continuation"] = json!(first.continuation);
    publish(&fixture, 1, &[("api/extra.py", "EXTRA = 1\n")]).await?;
    let changed = refusal(&fixture, request.clone()).await?;
    assert_eq!(changed.code, "read_context_changed");
    request["context"] = json!(null);
    let stale = refusal(&fixture, request).await?;
    assert_eq!(stale.code, "stale_continuation");
    // The reply names the file that changed after the folders were indexed.
    let root = Path::new(&fixture.registrations[1].root);
    fs::write(root.join("api/load.py"), "def load(path):\n    return []\n")?;
    let edited = found(&fixture, map(&fixture, 32)).await?;
    assert_eq!(
        mapped(&edited)?.relationships.len(),
        5,
        "the rows are the index's"
    );
    let state = |reply: &EvidenceReadReply| -> Result<Vec<SourceCheckState>> {
        Ok((mapped(reply)?.verification.iter())
            .filter(|file| file.at.path == "api/load.py")
            .map(|file| file.check)
            .collect())
    };
    assert_eq!(state(&edited)?, [SourceCheckState::Mismatch]);
    Ok(())
}

/// One reference through the life of its file: as cited, edited, moved with and
/// without a new index, and deleted. A place outside the selection answers like
/// one that never existed.
#[tokio::test]
async fn a_reference_is_judged_by_the_files_as_they_are_now() -> Result<()> {
    let (fixture, _service) = payouts().await?;
    let whole = found(&fixture, map(&fixture, 32)).await?;
    let reader = (mapped(&whole)?.relationships.iter())
        .find(|row| row.citations[0].at.path == "api/load.py")
        .context("the reader's row")?;
    let token = reader.reference.clone().context("the reader's reference")?;
    let outcome = async || -> Result<(ReferenceOutcome, Option<String>)> {
        let reply = found(&fixture, verify(&fixture, &token)).await?;
        let output = judged(&reply)?;
        assert_eq!(output.reference, token);
        assert_eq!(output.cited.path, "api/load.py");
        Ok((
            output.outcome,
            output.moved_to.as_ref().map(|place| place.path.clone()),
        ))
    };
    let read = asked(&fixture, json!({"op": "read", "input": {"ref": token}}));
    assert_eq!(outcome().await?, (ReferenceOutcome::Matched, None));
    let passage = found(&fixture, read.clone()).await?;
    let EvidenceResult::Read(output) = &passage.result else {
        anyhow::bail!("a read replied with {:?}", passage.result);
    };
    let ReadOutput::Code(code) = output.as_ref() else {
        anyhow::bail!("a code file was read as {output:?}");
    };
    assert_eq!(code.text, "        yield row[\"settlement_date\"]");
    assert_eq!(code.reference.as_ref(), Some(&token));

    let root = Path::new(&fixture.registrations[1].root).join("api");
    let original = fs::read(root.join("load.py"))?;
    // A change below the cited line is a change of the file. The cited line
    // itself is still in the index.
    fs::write(
        root.join("load.py"),
        [&original[..], b"\n# later\n"].concat(),
    )?;
    assert_eq!(outcome().await?, (ReferenceOutcome::Changed, None));
    found(&fixture, read.clone()).await?;
    publish(&fixture, 1, &[]).await?;
    assert_eq!(outcome().await?, (ReferenceOutcome::Changed, None));
    let refused = refusal(&fixture, read.clone()).await?;
    assert_eq!(refused.code, "reference_changed");

    // The same content elsewhere, once the index knows the place.
    fs::remove_file(root.join("load.py"))?;
    fs::create_dir_all(root.join("old"))?;
    fs::write(root.join("old/reader.py"), &original)?;
    publish(&fixture, 1, &[]).await?;
    let moved = Some("api/old/reader.py".to_owned());
    assert_eq!(outcome().await?, (ReferenceOutcome::Moved, moved));
    // The index still names that place, and the file there is another one now.
    fs::write(root.join("old/reader.py"), "pass\n")?;
    let (stale, place) = outcome().await?;
    assert_eq!((stale, place), (ReferenceOutcome::Missing, None));
    // Two copies are no single place.
    fs::write(root.join("old/reader.py"), &original)?;
    fs::write(root.join("old/second.py"), &original)?;
    publish(&fixture, 1, &[]).await?;
    let reply = found(&fixture, verify(&fixture, &token)).await?;
    assert_eq!(judged(&reply)?.outcome, ReferenceOutcome::Missing);
    assert_eq!(judged(&reply)?.copies, Some(2));
    fs::remove_dir_all(root.join("old"))?;
    publish(&fixture, 1, &[]).await?;
    assert_eq!(outcome().await?, (ReferenceOutcome::Missing, None));
    // A file at the place that the index does not hold is not read, not even
    // when it is the cited one.
    fs::write(root.join("load.py"), &original)?;
    let reply = found(&fixture, verify(&fixture, &token)).await?;
    let (unread, cause) = (judged(&reply)?.outcome, judged(&reply)?.cause);
    assert_eq!(unread, ReferenceOutcome::Unchecked);
    assert_eq!(cause, Some(UncheckedCause::NotIndexed));
    publish(&fixture, 1, &[]).await?;
    assert_eq!(outcome().await?, (ReferenceOutcome::Matched, None));

    // Damage, another selection and a place that never was.
    let mut damaged = token.clone();
    damaged.pop();
    for operation in [
        json!({"op": "verify", "input": {"ref": damaged}}),
        json!({"op": "read", "input": {"ref": damaged}}),
    ] {
        let refused = refusal(&fixture, asked(&fixture, operation)).await?;
        assert_eq!(refused.code, "reference_invalid");
    }
    let forged = |folder: usize, path: &str| -> Result<String> {
        EvidenceReference {
            at: location(&fixture, folder, path),
            ..EvidenceReference::parse(&token)?
        }
        .token()
        .context("a short path")
    };
    let mut answers = Vec::new();
    for (folder, path) in [(0, "impl/ledger.rs"), (0, "impl/never.rs"), (2, "api/a.rs")] {
        for op in ["verify", "read"] {
            let operation = json!({"op": op, "input": {"ref": forged(folder, path)?}});
            let refused = refusal(&fixture, asked(&fixture, operation)).await?;
            ensure!(!serde_json::to_string(&refused)?.contains("impl"));
            answers.push((op, refused.code, refused.message));
        }
    }
    for (op, code, message) in &answers {
        assert_eq!(code, "reference_not_found", "{op}");
        assert_eq!(message, &answers[0].2);
    }
    Ok(())
}

/// The two folders of a map in the order in which it asks them.
async fn ordered(fixture: &Fixture) -> Result<[usize; 2]> {
    let mut order = [0, 1];
    order.sort_by_key(|folder| fixture.indexes[*folder]);
    publish(fixture, order[0], &EXPORTER).await?;
    publish(fixture, order[1], &IMPORTER).await?;
    Ok(order)
}

/// A folder that does not answer in time takes nothing from what another one
/// said, and nothing is unique, exact or continued without it.
#[tokio::test]
async fn a_map_keeps_what_one_folder_said_when_another_one_stalls() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    let order = ordered(&fixture).await?;
    let short = Duration::from_secs(12);
    let request = map(&fixture, 1);
    let read = async |request: &Value| -> Result<EvidenceReadReply> {
        gate.through(ask(&fixture, request.clone(), short))
            .await?
            .map_err(|error| anyhow::anyhow!("{request} was refused: {error:?}"))
    };
    let unavailable = |folder: usize| json!({"reason": "member_unavailable", "index_id": fixture.indexes[folder]});
    let budget = json!({"evidence": "coverage", "gap": "budget", "check": "narrow_request"});

    // The writer's folder answered the first question. The other folder never
    // answers, so no later question of either one starts.
    {
        let _held = gate.hold_folder(fixture.indexes[order[1]])?;
        let cut = read(&request).await?;
        let output = mapped(&cut)?;
        let targets: Vec<_> = (output.targets.iter())
            .map(|target| (target.at.index_id, target.name.as_str()))
            .collect();
        assert_eq!(targets, [(fixture.indexes[order[0]], "settlement_date")]);
        assert_eq!(output.relationships.len(), 1);
        assert_eq!(output.total, ResultTotal::AtLeast { count: 1 });
        assert_eq!(cut.continuation, None);
        assert!(
            serde_json::to_value(&output.missing)?
                .as_array()
                .is_some_and(|missing| missing.contains(&budget))
        );
        let status = serde_json::to_value(&cut.status)?;
        assert_eq!(status["members"].as_array().map(Vec::len), Some(1));
        let gaps = status["coverage_gaps"].as_array().context("the gaps")?;
        assert!(gaps.contains(&unavailable(order[1])), "{status}");
        assert!(gaps.contains(&json!({"reason": "time_budget"})), "{status}");
    }
    // The folder that comes first stalls. The other one was never asked, so it
    // is a cut and not away.
    {
        let _held = gate.hold_folder(fixture.indexes[order[0]])?;
        let cut = read(&request).await?;
        let output = mapped(&cut)?;
        assert!(output.targets.is_empty() && output.relationships.is_empty());
        assert_eq!(output.total, ResultTotal::Unknown {});
        assert_eq!(cut.continuation, None);
        let status = serde_json::to_value(&cut.status)?;
        assert_eq!(
            status["members"][0]["index_id"],
            json!(fixture.indexes[order[1]])
        );
        let gaps = status["coverage_gaps"].as_array().context("the gaps")?;
        assert!(gaps.contains(&unavailable(order[0])), "{status}");
        assert!(!gaps.contains(&unavailable(order[1])), "{status}");
    }
    // Every row is there, and one folder keeps the live check waiting.
    {
        let every = map(&fixture, 32);
        let checks = gate.hold("checks")?;
        let (cut, _held) = tokio::try_join!(read(&every), async {
            checks.wait().await?;
            let held = gate.hold_folder(fixture.indexes[order[1]])?;
            drop(checks);
            Ok(held)
        })?;
        let output = mapped(&cut)?;
        assert_eq!(output.total, ResultTotal::Exact { count: 5 });
        for file in &output.verification {
            let expected = if file.at.index_id == fixture.indexes[order[1]] {
                SourceCheckState::BudgetExhausted
            } else {
                SourceCheckState::Matched
            };
            assert_eq!(file.check, expected, "{file:?}");
        }
        assert_eq!(output.verification.len(), 3);
    }
    // When the read itself runs out of time there is no answer to keep.
    // The read's own limit ends it here, long before the client stops waiting.
    let held = gate.hold("members")?;
    let mut ends = request.clone();
    ends["limits"] = json!({"time_ms": 2_000});
    let (late, _) = tokio::try_join!(ask(&fixture, ends, Duration::from_secs(60)), held.wait())?;
    let late = late
        .err()
        .context("a read past its deadline was answered")?;
    assert_eq!(
        (late.code.as_str(), late.retryable),
        ("read_attempt_expired", true)
    );
    Ok(())
}

/// A selected or excluded place in a folder that cannot start: what the other
/// folder says stays, and nothing about it is the whole.
#[tokio::test]
async fn a_map_of_a_place_that_nobody_can_prove_is_never_complete() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let engine = airk_cli::runtime_pair::engine_identity_at(&fixture.candidate)?;
    {
        let binding = fixture.registrations[1].binding.to_string();
        let namespace = ServiceRegistry::open_saved(&fixture.control)?.incarnation()?;
        let mut registry = ServiceRegistry::open(&fixture.control, namespace)?;
        for attempt in 1..=3 {
            registry.recovery_failed(&binding, engine, attempt)?;
        }
    }
    let _service = fixture.start().await?;
    publish(&fixture, 0, &EXPORTER).await?;
    let at = |folder: usize| json!({"folder": fixture.indexes[folder], "path": "api"});
    let row = |folder: usize| json!({"mode": "subtree", "at": at(folder)});
    let status = json!({"evidence": "coverage", "gap": "no_supporting_evidence",
        "check": "folder_status"});
    for locations in [
        json!({"include": [row(0), row(1)]}),
        json!({"include": [row(0)], "exclude": [at(1)]}),
    ] {
        let mut request = map(&fixture, 1);
        request["locations"] = locations.clone();
        let reply = found(&fixture, request).await?;
        let output = mapped(&reply)?;
        assert_eq!(output.relationships.len(), 1, "{locations}");
        assert!(
            matches!(output.total, ResultTotal::AtLeast { count } if count > 1),
            "{locations}: {:?}",
            output.total
        );
        assert_eq!(reply.continuation, None, "{locations}");
        assert!(
            serde_json::to_value(&output.missing)?
                .as_array()
                .is_some_and(|missing| missing.contains(&status)),
            "{locations}: {:?}",
            output.missing
        );
        assert_eq!(
            serde_json::to_value(&reply.status)?["coverage_gaps"],
            json!([{"reason": "member_unavailable", "index_id": fixture.indexes[1]}]),
            "{locations}"
        );
    }
    Ok(())
}

/// A folder that leaves the group between the check and the delivery takes the
/// whole answer with it, and a new publication does not.
#[tokio::test]
async fn a_map_and_a_reference_lose_a_folder_before_delivery() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    publish(&fixture, 0, &EXPORTER).await?;
    publish(&fixture, 1, &IMPORTER).await?;
    let read = async |request: &Value| -> Result<EvidenceReadReply> {
        gate.through(ask(&fixture, request.clone(), LONG))
            .await?
            .map_err(|error| anyhow::anyhow!("{request} was refused: {error:?}"))
    };
    let request = map(&fixture, 32);
    let unchanged = read(&request).await?;
    let token = (mapped(&unchanged)?.relationships.iter())
        .find(|row| row.citations[0].at.path == "api/load.py")
        .and_then(|row| row.reference.clone())
        .context("the reader's reference")?;
    let moved = gate
        .across(
            ask(&fixture, request.clone(), LONG),
            publish(&fixture, 1, &[("api/late.py", "LATE = 1\n")]),
        )
        .await?
        .map_err(|error| anyhow::anyhow!("a new publication refused the map: {error:?}"))?;
    assert_eq!(moved.context, unchanged.context);
    assert_eq!(mapped(&moved)?, mapped(&unchanged)?);

    let (one, both) = (
        [(0, "api", RuleMode::Subtree)],
        [(0, "api", RuleMode::Subtree), (1, "api", RuleMode::Subtree)],
    );
    let mut change = 0;
    for request in [
        request,
        verify(&fixture, &token),
        asked(&fixture, json!({"op": "read", "input": {"ref": token}})),
    ] {
        let lost = gate
            .across(
                ask(&fixture, request.clone(), LONG),
                set_rules(&fixture, change + 1, 0, &one),
            )
            .await?;
        fixed(&lost.err().context("a lost folder was delivered")?);
        if request["operation"]["op"] != "map" {
            // From then on it is a place that never was.
            let refused = refusal(&fixture, request).await?;
            assert_eq!(refused.code, "reference_not_found");
        }
        set_rules(&fixture, change + 2, 0, &both).await?;
        change += 2;
    }
    Ok(())
}

/// A long outline has pages of the file's own order, and a file without a
/// definition has an empty one.
#[tokio::test]
async fn an_outline_has_pages_that_a_refresh_ends() -> Result<()> {
    let (fixture, _service) = payouts().await?;
    let functions: String = (0..130)
        .map(|n| format!("pub fn f{n:03}() {{}}\n"))
        .collect();
    let files = [
        ("api/many.rs", functions.as_str()),
        ("api/bare.rs", "// nothing is defined here\n"),
        ("api/plan.md", "# One\n\ntext\n\n## Two\n\ntext\n"),
    ];
    publish(&fixture, 1, &files).await?;
    let outline = |path: &str| {
        asked(
            &fixture,
            json!({"op": "read", "input": {
                "folder": fixture.indexes[1], "path": path, "outline": true}}),
        )
    };
    let names = |reply: &EvidenceReadReply| -> Result<Vec<(u32, String)>> {
        Ok((outlined(reply)?.entries.iter())
            .map(|entry| (entry.level, entry.name.clone()))
            .collect())
    };
    let first = found(&fixture, outline("api/many.rs")).await?;
    let mut next = outline("api/many.rs");
    next["continuation"] = json!(first.continuation.as_ref().context("a second page")?);
    let second = found(&fixture, next.clone()).await?;
    assert_eq!(second.continuation, None);
    let expected = |range: std::ops::Range<u32>| -> Vec<(u32, String)> {
        range.map(|n| (0, format!("f{n:03}"))).collect()
    };
    assert_eq!(names(&first)?, expected(0..100));
    assert_eq!(names(&second)?, expected(100..130));
    for page in [&first, &second] {
        assert_eq!(outlined(page)?.total, ResultTotal::Exact { count: 130 });
        assert_eq!(outlined(page)?.verification, SourceCheckState::Matched);
    }
    assert_eq!(names(&found(&fixture, outline("api/bare.rs")).await?)?, []);
    assert_eq!(
        names(&found(&fixture, outline("api/plan.md")).await?)?,
        [(0, "One".to_owned()), (1, "Two".to_owned())]
    );
    publish(&fixture, 1, &[("api/late.py", "LATE = 1\n")]).await?;
    assert_eq!(refusal(&fixture, next).await?.code, "stale_continuation");
    Ok(())
}

/// A pending directory answer is a retryable refusal both before Map starts
/// and when its result is ready. Releasing it restores the same native route.
#[tokio::test]
async fn an_agent_map_waiting_for_a_drive_is_retryable_before_lookup_and_delivery() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    publish(&fixture, 0, &EXPORTER).await?;
    publish(&fixture, 1, &IMPORTER).await?;

    apply(
        &fixture,
        1,
        airk_core::catalog_management::CatalogOperation::SetAgentAvailability {
            id: fixture.indexes[0],
            expected_revision: Some(CatalogRevision::INITIAL),
            enabled: true,
            exclusions: vec![location(&fixture, 0, "impl")],
        },
    )
    .await?;
    let call = async |deadline_ms| {
        use airk_cli::local_ipc;
        use airk_core::service::{ControlRequest, PROTOCOL_VERSION};

        // Keep the observer open to receive the service's terminal refusal.
        // The attempt sent to the service still has the original deadline.
        let mut stream =
            local_ipc::connect(&local_ipc::endpoint(&fixture.control, "control")?).await?;
        let method = ControlMethod::AgentTool {
            name: "map_change".into(),
            arguments: serde_json::from_value(json!({
                "target":"Row.settlement_date", "limit":32
            }))?,
            scope: Some(fixture.projects[0].to_string()),
            workspace: None,
            usage_client: airk_core::usage::ClientFamily::Unknown,
            read_attempt: common::registry::read_attempt(
                Instant::now() + Duration::from_millis(deadline_ms),
            )?,
        };
        let observer_timeout = Duration::from_secs(15);
        local_ipc::write_message(
            &mut stream,
            &ControlRequest {
                protocol: PROTOCOL_VERSION,
                expected_instance: None,
                method,
            },
            observer_timeout,
        )
        .await?;
        let response = local_ipc::read_message(&mut stream, observer_timeout)
            .await?
            .context("the service closed the pipe without a map reply")?;
        let ControlResponse::ToolResult { result } = response else {
            anyhow::bail!(
                "expected a typed map reply: {}",
                serde_json::to_string(&response)?
            );
        };
        Ok(result)
    };
    let retryable = |reply: Value| {
        assert_eq!(reply["isError"], true);
        let body = &reply["structuredContent"];
        assert!(body.get("result").is_none() && body.get("status").is_none());
        let refused = &body["error"];
        assert!(
            matches!(
                refused["code"].as_str(),
                Some("registry_busy" | "read_attempt_expired")
            ) && refused["retryable"] == true,
            "{refused}"
        );
    };
    let holding_before = gate.hold("availability-look")?;
    let (before, left) = tokio::try_join!(call(3_000), holding_before.wait())?;
    assert!(left <= Duration::from_secs(3), "{left:?}");
    retryable(before);
    drop(holding_before);

    let mut holding_after = None;
    let after = gate
        .across(call(6_000), async {
            holding_after = Some(gate.hold("availability-look")?);
            Ok(())
        })
        .await?;
    let holding_after = holding_after.context("map did not reach its delivery check")?;
    holding_after.wait().await?;
    retryable(after);
    drop(holding_after);

    let whole = gate.through(call(10_000)).await?;
    assert_eq!(whole["isError"], false, "{whole}");
    assert_eq!(body(&whole)?["result"]["output"]["total"]["kind"], "exact");
    Ok(())
}

/// The agent's `map_change` is the same map. What the owner keeps from
/// agents changes none of its rows, its total or what is missing, and is not
/// named: the reply is the one of folders that never held it.
#[tokio::test]
async fn an_agent_maps_the_same_change_and_is_told_nothing_of_a_withheld_part() -> Result<()> {
    let (fixture, _service) = payouts().await?;

    apply(
        &fixture,
        1,
        airk_core::catalog_management::CatalogOperation::SetAgentAvailability {
            id: fixture.indexes[0],
            expected_revision: Some(CatalogRevision::INITIAL),
            enabled: true,
            exclusions: vec![location(&fixture, 0, "impl")],
        },
    )
    .await?;
    let agent = async |target: &str| -> Result<Value> {
        let open = open_selection(&[], &[&fixture.projects[0].to_string()]);
        let reply = pipe_read(
            &fixture,
            open,
            "map_change",
            &json!({"target": target, "limit": 32}),
        )
        .await?
        .map_err(|refused| anyhow::anyhow!("{refused}"))?;
        body(&reply)
    };
    // `Row` of the withheld file would make the name ambiguous.
    let typed = |reply: &Value| -> Result<ChangeMapReply> {
        assert_eq!(reply["result"]["op"], "map", "{reply}");
        Ok(serde_json::from_value(reply["result"]["output"].clone())?)
    };
    let kept = agent("Row.settlement_date").await?;
    let map = typed(&kept)?;
    assert_eq!(
        rows(&fixture, &map.relationships),
        [
            "edit_site definition 0:api/src/lib.rs:5",
            "test source_check 0:api/tests/test_export.py:7",
            "possible_consumer shared_field 1:api/load.py:6",
            "edit_site assignment 0:api/src/lib.rs:10",
            "compatibility missing 0:api/src/lib.rs:10",
        ],
        "{kept}"
    );
    assert_eq!(map.total, ResultTotal::Exact { count: 5 });
    let hidden = agent("impl/ledger.rs").await?;
    let absent = agent("impl/absent.rs").await?;
    assert_eq!(hidden["result"], absent["result"], "{hidden}");
    assert_eq!(
        hidden["status"]["coverage_gaps"],
        absent["status"]["coverage_gaps"]
    );
    for reply in [&kept, &hidden] {
        ensure!(!reply["result"].to_string().contains("ledger"), "{reply}");
        ensure!(!reply["status"].to_string().contains("impl"), "{reply}");
    }

    // The same folders without the withheld file.
    let root = Path::new(&fixture.registrations[0].root);
    fs::remove_file(root.join("impl/ledger.rs"))?;
    publish(&fixture, 0, &[]).await?;
    let without = agent("Row.settlement_date").await?;
    let published = map.relationships[0].citations[0].revision;
    let mut expected = map;
    let mut found = typed(&without)?;
    for map in [&mut expected, &mut found] {
        // Only the publication may differ.
        for row in &mut map.relationships {
            for citation in row.citations.iter_mut().chain(&mut row.target_citations) {
                citation.revision = published;
            }
        }
    }
    assert_eq!(expected, found);
    assert_eq!(
        kept["status"]["coverage_gaps"],
        without["status"]["coverage_gaps"]
    );
    Ok(())
}

#[tokio::test]
async fn queued_native_notice_changes_only_its_folder_in_combined_evidence() -> Result<()> {
    use airk_core::{
        index_freshness::IndexFreshness, service::JobKind, service_watch::WatchBackend,
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const TARGET: &str = "api/tests/test_export.py";
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    for (index, files) in [&EXPORTER[..3], IMPORTER.as_slice()]
        .into_iter()
        .enumerate()
    {
        let root = Path::new(&fixture.registrations[index].root);
        for (relative, text) in files {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().context("fixture file parent")?)?;
            fs::write(path, text)?;
        }
    }
    // The same cited test participates in the Rust change map and in the
    // Python test-runner evidence gathered by Overview.
    fs::write(
        Path::new(&fixture.registrations[0].root).join("api/pyproject.toml"),
        "[project]\nname = \"exporter-tests\"\nversion = \"1.0.0\"\n",
    )?;
    let tests = Path::new(&fixture.registrations[1].root).join("api/tests");
    fs::create_dir(&tests)?;
    fs::write(
        tests.join("test_import.py"),
        "def test_import():\n    assert 'settlement_date'\n",
    )?;

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let _service = fixture
        .start_with_env(&[
            (
                "AIRK_TEST_WATCH_HOLD_PORT",
                listener.local_addr()?.port().to_string(),
            ),
            ("AIRK_TEST_WATCH_HOLD_TARGET", TARGET.into()),
        ])
        .await?;
    let (mut hold, _) = tokio::time::timeout(LONG, listener.accept()).await??;
    set_rules(
        &fixture,
        72,
        0,
        &[(0, "", RuleMode::Subtree), (1, "", RuleMode::Subtree)],
    )
    .await?;
    for registration in &fixture.registrations[..2] {
        // Native worker activation publishes the configured roots. Start that
        // owner before expecting the watch to have observed its binding.
        let ready = common::registry::request(
            &fixture.control,
            ControlMethod::IndexStatus {
                project: registration.binding,
                read_attempt: common::registry::read_attempt(
                    Instant::now() + Duration::from_secs(5),
                )?,
            },
        )
        .await?;
        ensure!(
            matches!(ready, ControlResponse::ToolResult { .. }),
            "index status did not start the watch owner"
        );
        let configured = common::registry::request(
            &fixture.control,
            ControlMethod::ConfigureWatch {
                project: registration.binding,
                enabled: true,
            },
        )
        .await?;
        ensure!(
            matches!(configured, ControlResponse::Watch { observation, .. } if observation.enabled)
        );
    }
    for index in 0..2 {
        let deadline = Instant::now() + LONG;
        loop {
            let response = common::registry::request(
                &fixture.control,
                ControlMethod::Watch {
                    project: fixture.registrations[index].binding,
                },
            )
            .await?;
            let ControlResponse::Watch { observation, .. } = response else {
                anyhow::bail!("watch observation was refused");
            };
            if observation.native_roots == 1 && observation.backend == WatchBackend::Native {
                break;
            }
            ensure!(
                Instant::now() < deadline,
                "watch {} did not establish: {observation:?}",
                index
            );
            tokio::task::yield_now().await;
        }
        fixture_pause(&fixture, index, false).await?;
        fixture_job(&fixture, index, JobKind::Index).await?;
    }

    let requests = [
        asked(
            &fixture,
            json!({"op":"search","input":{"query":"settlement_date","limit":32}}),
        ),
        map(&fixture, 32),
        asked(
            &fixture,
            json!({"op":"overview","input":{"focus":"tests","limit":32}}),
        ),
    ];
    let assert_folders = |answer: &EvidenceReadReply, changed| -> Result<()> {
        assert_eq!(answer.status.members.len(), 2);
        assert_eq!(answer.status.folders.len(), 2);
        for (index, expected) in [
            (
                fixture.indexes[0],
                if changed {
                    IndexFreshness::ChangesDetected
                } else {
                    IndexFreshness::Current
                },
            ),
            (fixture.indexes[1], IndexFreshness::Current),
        ] {
            let row = answer
                .status
                .folders
                .iter()
                .find(|row| row.index_id == Some(index))
                .context("combined result omitted a folder")?;
            assert_eq!(row.state, expected, "{row:?}");
        }
        let sources = match &answer.result {
            EvidenceResult::Search(output) => &output.verification,
            EvidenceResult::Map(output) => &output.verification,
            EvidenceResult::Overview(output) => &output.verification,
            other => anyhow::bail!("unexpected verification answer: {other:?}"),
        };
        let checked = sources
            .iter()
            .find(|source| source.at.index_id == fixture.indexes[0] && source.at.path == TARGET)
            .with_context(|| format!("operation omitted {TARGET}: {sources:?}"))?;
        assert_eq!(
            checked.check,
            if changed {
                SourceCheckState::Mismatch
            } else {
                SourceCheckState::Matched
            }
        );
        Ok(())
    };
    let deadline = Instant::now() + LONG;
    loop {
        let answer = found(&fixture, requests[0].clone()).await?;
        if answer.status.folders.len() == 2
            && answer
                .status
                .folders
                .iter()
                .all(|folder| folder.state == IndexFreshness::Current)
        {
            break;
        }
        ensure!(
            Instant::now() < deadline,
            "two-folder baseline did not become current: {:?}",
            answer.status
        );
        tokio::task::yield_now().await;
    }
    for request in &requests {
        assert_folders(&found(&fixture, request.clone()).await?, false)?;
    }

    hold.write_all(b"h").await?;
    assert_eq!(tokio::time::timeout(LONG, hold.read_u8()).await??, b'h');
    let target = Path::new(&fixture.registrations[0].root).join(TARGET);
    let original = fs::read_to_string(&target)?;
    fs::write(
        &target,
        format!("{original}\n# h2 changed the saved source\n"),
    )?;
    assert_eq!(tokio::time::timeout(LONG, hold.read_u8()).await??, b'n');
    for request in &requests {
        assert_folders(&found(&fixture, request.clone()).await?, true)?;
        eprintln!(
            "{} verified the queued edit and kept the other folder current",
            request["operation"]["op"]
        );
    }
    hold.write_all(b"r").await?;
    Ok(())
}
