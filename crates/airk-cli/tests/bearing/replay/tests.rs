// SPDX-License-Identifier: Apache-2.0
use super::*;
use serde_json::json;
use std::fs;

const BOOK: &str = r#"
schema = "airk.bearing.replay-cases/1"

[sources.private-source-canary]
kind = "synthetic"
fixture = "cover_ranking"

[[cases]]
id = "N2"
subset = "private-subset-canary"
variant = "private-variant-canary"
role = "positive"
purpose = "private purpose canary"
source = "private-source-canary"
client = "claude-code"
grade_from = "private-read-canary"
deadline = "next"
grading_rule = "private rule canary"
events = [
    { name = "purpose", event = { kind = "user_prompt_submit" } },
    { name = "private-read-canary", event = { kind = "post_tool_use", tool = "read", paths = ["private-path-canary.rs"] }, observations = [{ path = "private-path-canary.rs", first_line = 1, last_line = 7 }] },
    { name = "next", event = { kind = "pre_tool_use", tool = "edit", paths = [] } },
]
[cases.expectation]
result = { kind = "cites", facts = ["private label canary"] }
"#;

struct Inputs {
    _dir: tempfile::TempDir,
    checkout: PathBuf,
    book: PathBuf,
    labels: PathBuf,
}

impl Inputs {
    fn write(contents: &str) -> Result<Self> {
        let dir = fixture::directory()?;
        let checkout = dir.path().join("checkout");
        fs::create_dir(&checkout)?;
        let book = dir.path().join("book.toml");
        fs::write(&book, contents)?;
        let labels = dir.path().join("labels.json");
        Ok(Self {
            _dir: dir,
            checkout,
            book,
            labels,
        })
    }

    fn write_labels(&self, keys: &[&str]) -> Result<()> {
        let labels = keys
            .iter()
            .map(|key| {
                (
                    *key,
                    json!({
                        "previously_passing": true,
                        "result": {"kind":"cites", "facts":["external label canary"]}
                    }),
                )
            })
            .collect::<BTreeMap<_, _>>();
        fs::write(
            &self.labels,
            serde_json::to_vec(&json!({
                "schema": EXPECTATION_SCHEMA,
                "expectations": labels
            }))?,
        )?;
        Ok(())
    }

    fn merge(&self, book: &mut CaseBook) -> Result<()> {
        heldout::merge(book, std::slice::from_ref(&self.book), &self.checkout)
    }
}

#[test]
fn merges_both_books_and_selects_and_grades_held_out_aliases() -> Result<()> {
    let inputs = Inputs::write(BOOK)?;
    let mut book = public_book()?;
    let public_cases = book.cases.len();
    let public_sources = book.sources.len();
    inputs.merge(&mut book)?;
    assert_eq!(book.cases.len(), public_cases + 1);
    assert_eq!(book.sources.len(), public_sources + 1);
    assert!(
        book.cases[..public_cases]
            .iter()
            .all(|case| case.held_out_key.is_none())
    );

    let case = &book.cases[public_cases];
    let key = case.key();
    let alias = case.held_out_key.as_deref().context("missing opaque key")?;
    let mut roster: BTreeMap<_, Vec<_>> = ids().map(|id| (id, Vec::new())).collect();
    for scenario in &book.cases {
        roster.get_mut(&scenario.id).unwrap().push(scenario);
    }
    for selector in [&key, alias] {
        let chosen = selected(&roster, Some(selector))?;
        assert_eq!(chosen.len(), 1);
        assert_eq!(chosen[0].1.len(), 1);
        assert_eq!(chosen[0].1[0].key(), key);
        inputs.write_labels(&[selector, "N2.covering-test-link.first-edit"])?;
        let labels = Expectations::load(
            &book,
            std::slice::from_ref(&inputs.labels),
            &inputs.checkout,
        )?;
        assert!(labels.get(case).is_some());
        let public = book
            .cases
            .iter()
            .find(|case| case.key() == "N2.covering-test-link.first-edit")
            .unwrap();
        assert!(labels.get(public).is_some());
    }

    inputs.write_labels(&[&key, alias])?;
    assert!(matches!(
        Expectations::load(&book, std::slice::from_ref(&inputs.labels), &inputs.checkout),
        Err(error) if error.to_string() == "duplicate external case expectation"
    ));
    Ok(())
}

#[test]
fn refuses_case_source_and_checkout_collisions_without_private_details() -> Result<()> {
    for (contents, message) in [
        (
            BOOK.replace("private-variant-canary", "first-edit"),
            "held-out case ID/variant collision",
        ),
        (
            BOOK.replace("private-source-canary", "cover-ranking"),
            "held-out source name collision",
        ),
        (
            BOOK.replace("private-path-canary.rs", "../private-path-canary.rs"),
            "invalid held-out case book",
        ),
        (
            format!("{BOOK}\nmalformed-private-label-canary"),
            "invalid held-out case book",
        ),
    ] {
        let inputs = Inputs::write(&contents)?;
        let mut book = public_book()?;
        assert!(matches!(inputs.merge(&mut book), Err(error) if format!("{error:?}") == message));
    }
    let inputs = Inputs::write(BOOK)?;
    let mut book = public_book()?;
    let inside = inputs.checkout.join("private-name-canary.toml");
    fs::copy(&inputs.book, &inside)?;
    assert!(matches!(
        heldout::merge(&mut book, std::slice::from_ref(&inside), &inputs.checkout),
        Err(error) if error.to_string() == "held-out case book must be outside the checkout"
    ));
    assert!(matches!(
        Expectations::load(&book, std::slice::from_ref(&inside), &inputs.checkout),
        Err(error) if error.to_string() == "expectation file must be outside the checkout"
    ));

    #[cfg(unix)]
    {
        let alias = inputs.book.with_extension("symlink");
        std::os::unix::fs::symlink(&inside, &alias)?;
        assert!(matches!(
            heldout::merge(&mut book, std::slice::from_ref(&alias), &inputs.checkout),
            Err(error) if error.to_string() == "held-out case book must be outside the checkout"
        ));
    }
    Ok(())
}

#[test]
fn absent_book_keeps_the_public_run() -> Result<()> {
    let mut book = public_book()?;
    let cases: Vec<_> = book.cases.iter().map(Case::key).collect();
    let sources: Vec<_> = book.sources.keys().cloned().collect();
    heldout::merge(&mut book, &[], &checkout())?;
    assert_eq!(book.cases.iter().map(Case::key).collect::<Vec<_>>(), cases);
    assert_eq!(book.sources.keys().cloned().collect::<Vec<_>>(), sources);
    assert!(book.cases.iter().all(|case| case.held_out_key.is_none()));
    assert!(matches!(
        Expectations::load(&book, &[], &checkout())?,
        Expectations::Public
    ));
    Ok(())
}

#[test]
fn report_uses_only_the_opaque_key_and_status_for_private_rows() -> Result<()> {
    const TEST_CHECKOUT: &str = "AIRK_BEARING_TEST_CHECKOUT";
    if let Some(checkout) = env::var_os(TEST_CHECKOUT) {
        return run_in(Path::new(&checkout));
    }

    let inputs = Inputs::write(BOOK)?;
    let mut book = public_book()?;
    inputs.merge(&mut book)?;
    let case = book.cases.last().context("missing private case")?;
    let alias = case.held_out_key.as_deref().context("missing opaque key")?;

    // A subsequent change to its purpose, path or label must not change the key.
    let revised = Inputs::write(
        &BOOK
            .replace("canary", "canary-revised")
            .replace("private-subset-canary-revised", "private-subset-canary")
            .replace("private-variant-canary-revised", "private-variant-canary"),
    )?;
    let mut revised_book = public_book()?;
    revised.merge(&mut revised_book)?;
    assert_eq!(
        revised_book.cases.last().unwrap().held_out_key.as_deref(),
        Some(alias)
    );

    inputs.write_labels(&[alias, "N2.covering-test-link.first-edit"])?;
    for external in [false, true] {
        let mut command = replay_command()?;
        command
            .args(["--exact", "bearing::replay::tests::report_uses_only_the_opaque_key_and_status_for_private_rows", "--nocapture"])
            .env_remove(PRIVATE_REPLAY)
            .env_remove(graded::GRADE_ENV)
            .env_remove(EXPECTATIONS_ENV)
            .env(TEST_CHECKOUT, &inputs.checkout)
            .env(CASES_ENV, &inputs.book)
            .env("AIRK_BEARING_SELECT", format!("{alias},N2.covering-test-link.first-edit"));
        if external {
            command.env(EXPECTATIONS_ENV, &inputs.labels);
        }
        let report = command.output()?;
        assert!(report.status.success());
        let output = String::from_utf8(report.stdout)?;
        assert!(
            output
                .lines()
                .any(|line| line == format!("N2 {alias} unavailable"))
        );
        assert!(!output.contains("canary"));
        assert!(report.stderr.is_empty());
        let public_line = if external {
            "N2 N2.covering-test-link.first-edit unavailable"
        } else {
            "N2.covering-test-link.first-edit unavailable (reviewed fixture requires embedded inference)"
        };
        assert!(output.lines().any(|line| line == public_line));
    }
    Ok(())
}

#[test]
fn private_supervision_discards_both_streams_and_panic_payloads() -> Result<()> {
    const PROBE: &str = "AIRK_BEARING_TEST_DIAGNOSTICS";
    const NAME: &str =
        "bearing::replay::tests::private_supervision_discards_both_streams_and_panic_payloads";
    let command = || -> io::Result<Command> {
        let mut command = replay_command()?;
        command.args(["--exact", NAME, "--nocapture"]);
        Ok(command)
    };
    match env::var(PROBE).as_deref() {
        Ok("diagnostics") => {
            println!("rendered addition canary");
            eprintln!("observation canary");
            panic!("private path and label canary");
        }
        Ok("supervisor") => {
            let mut command = command()?;
            command.env(PROBE, "diagnostics");
            assert_eq!(supervise_private(command, &[]), Status::Fail);
            println!("private diagnostic probe completed");
        }
        _ => {
            let report = command()?.env(PROBE, "supervisor").output()?;
            assert!(report.status.success());
            let output = String::from_utf8(report.stdout)?;
            assert!(output.contains("private diagnostic probe completed"));
            assert!(!output.contains("canary"));
            assert!(report.stderr.is_empty());
        }
    }
    Ok(())
}

#[test]
fn private_worker_returns_only_the_grade_status() -> Result<()> {
    let inputs = Inputs::write(BOOK)?;
    let mut book = public_book()?;
    inputs.merge(&mut book)?;
    let case = book.cases.last().context("missing private case")?;
    let alias = case.held_out_key.as_deref().context("missing opaque key")?;
    let label = case.expectation.as_ref().context("missing private label")?;
    let source = format::Source::External {
        repository: format::Repository::Munarium,
        commit: "0".repeat(40),
        files: vec!["private-path-canary.rs".into()],
        composed: Default::default(),
    };
    assert_eq!(
        private_replay(case, &source, label, alias, None),
        Status::Unavailable
    );
    Ok(())
}

#[test]
fn merges_evaluator_batches_and_reports_status_counts_without_scenario_details() -> Result<()> {
    const CHECKOUT: &str = "AIRK_BEARING_TEST_GRADE_CHECKOUT";
    if let Some(checkout) = env::var_os(CHECKOUT) {
        return run_in(Path::new(&checkout));
    }

    let contents = BOOK.replace(
        "role = \"positive\"",
        "role = \"positive\"\nopen = true\nrequires_setting = \"hooks.facts.coveringTests\"",
    );
    let earlier = Inputs::write(&contents
        .replace("\n[sources.private-source-canary]\nkind = \"synthetic\"\nfixture = \"cover_ranking\"\n", "\n[sources]\n")
        .replace("private-variant-canary", "earlier-variant-canary"))?;
    let later = Inputs::write(&contents)?;
    let books = [earlier.book.clone(), later.book.clone()];
    let mut book = public_book()?;
    heldout::merge(&mut book, &books, &earlier.checkout)?;

    let earlier_case = &book.cases[book.cases.len() - 2];
    let later_case = book.cases.last().unwrap();
    let earlier_alias = earlier_case.held_out_key.as_deref().unwrap();
    let later_alias = later_case.held_out_key.as_deref().unwrap();
    earlier.write_labels(&[earlier_alias])?;
    // Use a second expectation file with the original private key.
    later.write_labels(&[&later_case.key()])?;
    let labels = [earlier.labels.clone(), later.labels.clone()];
    let expectations = Expectations::load(&book, &labels, &earlier.checkout)?;
    assert!(expectations.get(earlier_case).is_some());
    assert!(expectations.get(later_case).is_some());

    later.write_labels(&[&earlier_case.key()])?;
    assert!(matches!(
        Expectations::load(&book, &labels, &earlier.checkout),
        Err(error) if error.to_string() == "duplicate external case expectation"
    ));
    let mut duplicate = public_book()?;
    assert!(matches!(
        heldout::merge(&mut duplicate, &[earlier.book.clone(), earlier.book.clone(), later.book.clone()],
                       &earlier.checkout),
        Err(error) if error.to_string() == "held-out case ID/variant collision"
    ));

    // This row has no external label and must stay open. Its inline label
    // cannot make it eligible during an evaluator run.
    later.write_labels(&[])?;
    let output = replay_command()?
        .args([
            "--exact",
            "bearing::replay::tests::merges_evaluator_batches_and_reports_status_counts_without_scenario_details",
            "--nocapture",
        ])
        .env_remove(PRIVATE_REPLAY)
        .env(CHECKOUT, &earlier.checkout)
        .env(graded::GRADE_ENV, "1")
        .env(CASES_ENV, env::join_paths(&books)?)
        .env(EXPECTATIONS_ENV, env::join_paths(&labels)?)
        .env("AIRK_BEARING_SELECT", format!("{earlier_alias},{later_alias}"))
        .output()?;
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout)?;
    assert!(!stdout.contains("canary"));
    let report = stdout
        .lines()
        .find_map(|line| line.strip_prefix("BEARING_GRADE_REPORT "))
        .context("missing evaluator report")?;
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(report)?,
        json!({
            "schema": "airk.bearing.grade/1",
            "cases": [{
                "id": "N2", "status": "unavailable", "scenarios": 2,
                "pass": 0, "fail": 0, "unavailable": 1, "open": 1, "failed_scenarios": []
            }]
        })
    );
    Ok(())
}
