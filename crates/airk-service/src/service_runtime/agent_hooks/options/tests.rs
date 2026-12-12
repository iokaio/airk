// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::service_runtime::agent_hooks::budget::StopToken;
use airk_core::agent_assist::{hook::line_sha256, settings::AssistSettings};
use std::{fs, sync::atomic::AtomicBool};

const DOC: &str = "results.md";

fn names() -> Vec<String> {
    ["Granite", "Willow", "Quartz"].map(str::to_owned).to_vec()
}

fn scan(cancel: &AtomicBool) -> ScanBudget<'_> {
    ScanBudget::new(StopToken::new(cancel, None), SCAN_LIMITS)
}

fn wording() -> Wording {
    Wording {
        full: false,
        prefix: false,
        wiki: false,
        max_bytes: 4096,
    }
}

fn observed(path: &str, source: &str, first: u32, last: u32) -> Observation {
    Observation {
        path: path.into(),
        first_line: Some(first),
        last_line: Some(last),
        line_sha256: source
            .lines()
            .skip(first as usize - 1)
            .take((last - first + 1) as usize)
            .map(line_sha256)
            .collect(),
    }
}

fn whole(path: &str, source: &str) -> Observation {
    observed(path, source, 1, source.lines().count() as u32)
}

fn run(source: &str) -> Option<String> {
    let tree = airk_host::test_support::tempdir().unwrap();
    fs::write(tree.path().join(DOC), source).unwrap();
    let options = names();
    let returned = [whole(DOC, source)];
    let cancel = AtomicBool::new(false);
    let plan = plan(tree.path(), &options, &returned, &scan(&cancel))?;
    finish(
        tree.path(),
        &options,
        &returned,
        &[],
        &plan,
        wording(),
        &scan(&cancel),
    )
    .map(VerifiedFact::into_text)
}

fn lookup_reply(result_count: usize, total: usize) -> FindReply {
    use airk_core::agent_assist::{
        FileRole,
        tools::{FIND_SCHEMA, FindKind, FindResult, Live},
    };

    let results = (0..result_count)
        .map(|index| FindResult {
            path: format!("lookup-{index}.md"),
            line: 1,
            kind: FindKind::Text,
            role: FileRole::Document,
            name: None,
            range: None,
            live: Live::Current,
            uses: None,
            first_uses: Vec::new(),
            tests: Vec::new(),
            syntax_kind: None,
            signature: None,
        })
        .collect();
    FindReply {
        schema: FIND_SCHEMA.into(),
        query: "Granite".into(),
        kind: Some(FindKind::Text),
        revision: "test".into(),
        outcome: Outcome::Found,
        results,
        total,
        dropped: 0,
        changed: Vec::new(),
        limit_reached: None,
        settings: None,
    }
}

#[test]
fn lookup_refuses_a_full_page_even_when_the_total_matches() {
    assert!(lookup_is_complete(&lookup_reply(
        LOOKUP_LIMIT - 1,
        LOOKUP_LIMIT - 1
    )));
    assert!(!lookup_is_complete(&lookup_reply(
        LOOKUP_LIMIT,
        LOOKUP_LIMIT
    )));
}

#[test]
fn lookup_refuses_a_total_that_differs_from_the_result_count() {
    assert!(lookup_is_complete(&lookup_reply(1, 1)));
    assert!(!lookup_is_complete(&lookup_reply(1, 0)));
    assert!(!lookup_is_complete(&lookup_reply(1, 2)));
}

#[test]
fn options_keep_positive_measurements_constraints_counters_and_unknowns_separate() {
    let source = "\
Granite took 40 ms while Willow has not been measured.
Willow has a limit of 50 ms.
Willow requires PRIVATE_OPTION_CANARY.
Granite is slower than Quartz on startup.
Quartz has no issue on this workload.
";
    let answer = run(source).unwrap();
    for expected in [
        "Granite measurements (results.md:1)",
        "Willow has no measurement in the read evidence: unmeasured",
        "Quartz has no measurement in the read evidence: unmeasured",
        "constraints (results.md:2, results.md:3)",
        "counterevidence (results.md:4)",
    ] {
        assert!(answer.contains(expected), "{expected}\n{answer}");
    }
    for excluded in [
        "40 ms",
        "50 ms",
        "results.md:5",
        "PRIVATE_OPTION_CANARY",
        "recommend",
    ] {
        assert!(!answer.contains(excluded), "{excluded}\n{answer}");
    }
}

#[test]
fn options_use_verified_columns_even_when_the_workload_mentions_another_option() {
    let source = "\
## Linux
| Workload | Granite ms | Willow ms |
| --- | --- | --- |
| Willow startup | 8 | n/a |
";
    let answer = run(source).unwrap();
    assert!(answer.contains("Granite measurements (results.md:4)"));
    assert!(answer.contains("Willow has no measurement in the read evidence: unmeasured"));
    assert!(run(&source.replace("| --- | --- | --- |\n", "")).is_none());
    assert!(run(&source.replace("## Linux", "## Planned budgets")).is_none());
    assert!(run(&source.replace("Willow startup", "Timing limit")).is_none());
    assert!(run("Granite measured memory 12 ms.\n").is_none());
}

#[test]
fn options_keep_parent_platform_and_cite_the_actual_mismatching_pair() {
    let source = "\
## Linux
### Results
Granite took 12 ms under load.
Willow took 13 ms under load.
## Windows
### Results
Willow took 15 ms under load.
";
    let answer = run(source).unwrap();
    assert!(answer.contains(
        "measurements for Granite and Willow use different metrics, units or conditions (results.md:3, results.md:7): not directly comparable."
    ));
    let answer = run("Granite measured cpu 13 ms.\nWillow measured latency 13 ms.\n").unwrap();
    assert!(answer.contains("(results.md:1, results.md:2): not directly comparable."));
}

#[test]
fn options_ignore_inner_short_fences_comments_and_non_assertions() {
    let source = r#"
````markdown
```
Willow took 30 ms.
Willow requires a token.
```
````
<!--
Willow has a regression.
-->
<pre>
Willow took 5 ms.
</pre>
> Willow took 10 ms.
Willow has no issue on this workload.
Willow would fail if the service timed out.
Granite took 20 ms.
"#;
    let answer = run(source).unwrap();
    assert!(
        answer.contains("Granite measurements (results.md:17)"),
        "{answer}"
    );
    assert!(answer.contains("Willow has no measurement in the read evidence: unmeasured"));
    assert!(!answer.contains("constraints ("));
    assert!(!answer.contains("counterevidence ("));
}

#[test]
fn options_reopen_anchors_and_refuse_missing_nominated_documents() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let source = "## Linux\nGranite took 18 ms.\n";
    fs::write(tree.path().join(DOC), source).unwrap();
    let options = names();
    let anchor = [observed(DOC, source, 2, 2)];
    let cancel = AtomicBool::new(false);
    let planned = plan(tree.path(), &options, &anchor, &scan(&cancel)).unwrap();
    assert_eq!(planned.unmeasured, ["Willow", "Quartz"]);
    let extra = ["next.md".to_owned()];
    assert!(
        finish(
            tree.path(),
            &options,
            &anchor,
            &extra,
            &planned,
            wording(),
            &scan(&cancel)
        )
        .is_none()
    );

    fs::write(tree.path().join("next.md"), "Willow took 21 ms on Linux.\n").unwrap();
    let result = finish(
        tree.path(),
        &options,
        &anchor,
        &extra,
        &planned,
        wording(),
        &scan(&cancel),
    )
    .unwrap()
    .into_text();
    assert!(result.contains("Willow measurements (next.md:1)"));

    fs::write(tree.path().join(DOC), source.replace("Linux", "Windows")).unwrap();
    assert!(
        finish(
            tree.path(),
            &options,
            &anchor,
            &extra,
            &planned,
            wording(),
            &scan(&cancel)
        )
        .is_none()
    );
    let stale = [whole(DOC, source)];
    assert!(plan(tree.path(), &options, &stale, &scan(&cancel)).is_none());
}

#[test]
fn options_decline_credential_paths_names_and_disabled_reads() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let source = "Granite took 18 ms.\n";
    let path = "ghp_SYNTHETIC123.md";
    fs::write(tree.path().join(path), source).unwrap();
    let observed = [whole(path, source)];
    assert!(!eligible(
        AssistSettings::default().fact_option_evidence,
        &observed
    ));
    let cancel = AtomicBool::new(false);
    assert!(plan(tree.path(), &names(), &observed, &scan(&cancel)).is_none());

    fs::write(tree.path().join(DOC), source).unwrap();
    let anchor = [whole(DOC, source)];
    let mut options = names();
    options[2] = "ghp_SYNTHETIC123".into();
    assert!(plan(tree.path(), &options, &anchor, &scan(&cancel)).is_none());
    options = names();
    let planned = plan(tree.path(), &options, &anchor, &scan(&cancel)).unwrap();
    assert!(
        finish(
            tree.path(),
            &options,
            &anchor,
            &[path.to_owned()],
            &planned,
            wording(),
            &scan(&cancel)
        )
        .is_none()
    );
}

#[test]
fn options_refuse_before_overcollecting_and_respect_scan_cancellation() {
    assert!(run(&"Granite took 10 ms.\n".repeat(MAX_MENTIONS + 1)).is_none());
    assert!(run(&"Granite took 10 ms.\n".repeat(4000)).is_none());
    assert!(run("This is a comparison with no supported evidence.\n").is_none());
    let tree = airk_host::test_support::tempdir().unwrap();
    let source = "Granite took 18 ms.\n";
    fs::write(tree.path().join(DOC), source).unwrap();
    let cancel = AtomicBool::new(true);
    assert!(plan(tree.path(), &names(), &[whole(DOC, source)], &scan(&cancel)).is_none());
}

#[test]
fn options_dispatch_holds_only_a_pointer() {
    fn inline_bytes<F: std::future::Future>(
        _: impl FnOnce(&'static Context<'static>) -> F,
    ) -> usize {
        std::mem::size_of::<F>()
    }
    assert_eq!(
        inline_bytes(|cx| after_read(cx, "", "", &[], Instant::now())),
        std::mem::size_of::<usize>()
    );
}
