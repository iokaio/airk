// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service_runtime::agent_hooks::budget::StopToken;
use airk_core::agent_assist::hook::line_sha256;
use std::sync::atomic::AtomicBool;

const DOC: &str = "notes/sync.md";

/// A seeded sync: a proposal narrowed later, explicit decisions, owners with and without dates.
const SYNC: &str = concat!(
    "[Platform team] Proposal: move the nightly build to the shared runner on every branch.\n",
    "[lead] Agreed: move the nightly build to the shared runner.\n",
    "[Platform team] The shared runner lacks the signing key for release branches.\n",
    "[lead] Release branches keep their own runner; only main moves.\n",
    "[Platform team] I'll update the runner labels and the pipeline docs by 24 November.\n",
    "[Docs owner] Should we archive the old build logs next week?\n",
    "[lead] No archiving. Keep the logs until the audit closes.\n",
    "[Security lead] I'll take the certificate rotation.\n",
    "[lead] Decision: the audit export stays weekly.\n",
    "[Docs owner] I'll publish the summary page.\n",
);

const STYLE: Style = Style {
    wiki: false,
    prefix: true,
    max_bytes: 1600,
};

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn lines(text: &str, first: u32, last: u32) -> Observation {
    Observation {
        path: DOC.into(),
        first_line: Some(first),
        last_line: Some(last),
        line_sha256: text
            .split('\n')
            .skip(first as usize - 1)
            .take((last - first + 1) as usize)
            .map(line_sha256)
            .collect(),
    }
}

fn count(text: &str) -> u32 {
    text.split('\n').count() as u32 - u32::from(text.ends_with('\n'))
}

fn run_with(text: &str, observed: &[Observation], cancel: &AtomicBool) -> Option<Option<String>> {
    let root = airk_host::test_support::tempdir().unwrap();
    put(root.path(), DOC, text);
    let budget = ScanBudget::new(StopToken::new(cancel, None), SCAN_LIMITS);
    prepare(root.path(), DOC, observed, STYLE, &budget)
        .map(|fact| fact.map(|f| f.text().to_owned()))
}

/// The delivered text of a whole-file read, if any.
fn delivered(text: &str) -> Option<String> {
    run_with(
        text,
        &[lines(text, 1, count(text))],
        &AtomicBool::new(false),
    )?
}

fn at(n: u32) -> String {
    format!("`{DOC}:{n}`")
}

#[test]
fn the_seeded_sync_cites_decisions_and_first_person_owners_without_inferring_approval() {
    let text = delivered(SYNC).unwrap();
    let expected = [
        format!("Who said what in `{DOC}:1-10` (AIRK, read from the working folder):"),
        format!("- proposal by `Platform team` at {} (not a decision or assignment)", at(1)),
        format!("- decision stated by `lead` at {}", at(2)),
        format!("- commitment by `Platform team` at {}: owner `Platform team`, due 24 November", at(5)),
        format!("- question by `Docs owner` at {} (not a decision or assignment)", at(6)),
        format!("- commitment by `Security lead` at {}: owner `Security lead`, no due date stated", at(8)),
        format!("- decision stated by `lead` at {}", at(9)),
        format!("- commitment by `Docs owner` at {}: owner `Docs owner`, no due date stated", at(10)),
        format!("- statements by `Platform team` at {}", at(3)),
        format!("- statements by `lead` at {}, {}", at(4), at(7)),
        "Only explicit decision cues and first-person commitments are attributed; a question or proposal establishes no approval.".to_owned(),
    ];
    assert_eq!(text, expected.join("\n"));
    // The proposal on line 1 is never shown as accepted, and nothing said is quoted.
    for said in [
        "accepted",
        "approved",
        "runner",
        "signing",
        "archive",
        "certificate",
        "audit",
    ] {
        assert!(!text.contains(said), "{said}: {text}");
    }
}

#[test]
fn a_question_reply_or_unlabelled_line_never_approves() {
    let notes = "[Ana] Proposal: ship the beta on Friday.\n[Bo] Yes?\nAction: yes, update the draft.\n[Bo] Yes, ship it.\n";
    let text = delivered(notes).unwrap();
    assert!(
        text.contains(&format!(
            "- proposal by `Ana` at {} (not a decision or assignment)",
            at(1)
        )),
        "{text}"
    );
    assert!(
        text.contains(&format!(
            "- question by `Bo` at {} (not a decision or assignment)",
            at(2)
        )),
        "{text}"
    );
    assert!(
        text.contains(&format!("- statements by `Bo` at {}", at(4))),
        "{text}"
    );
    for word in ["accepted", "approved", "decision stated", "owner"] {
        assert!(!text.contains(word), "{word}: {text}");
    }
}

#[test]
fn a_date_never_makes_an_owner_without_a_first_person_commitment() {
    // Third person, group and one-off field labels never assign an owner.
    let notes = "Mina: Sam will deploy by Friday.\nMina: We will deploy by Friday.\n20. **Rollback:** restore by Friday.\n[Kai] We will deploy by Friday.\n";
    let text = delivered(notes).unwrap();
    assert!(
        !text.contains("owner") && !text.contains("Rollback"),
        "{text}"
    );
    assert!(
        text.contains("statements by `Mina`") && text.contains("statements by `Kai`"),
        "{text}"
    );
}

#[test]
fn invalid_alternative_or_negated_deadlines_are_not_dates() {
    let notes = "[Ana] I will deploy by 2026-02-31.\n[Bo] I will deploy by Friday or Monday.\n[Cy] I will not deploy by Friday.\n[Di] I will deploy by 29 February 2028.\n";
    let text = delivered(notes).unwrap();
    assert!(
        text.contains(&format!(
            "- commitment by `Ana` at {}: owner `Ana`, no single valid due date stated",
            at(1)
        )),
        "{text}"
    );
    assert!(
        text.contains(&format!(
            "- commitment by `Bo` at {}: owner `Bo`, no single valid due date stated",
            at(2)
        )),
        "{text}"
    );
    assert!(
        text.contains(&format!("- statements by `Cy` at {}", at(3))),
        "{text}"
    );
    assert!(
        text.contains(&format!(
            "- commitment by `Di` at {}: owner `Di`, due 29 February 2028",
            at(4)
        )),
        "{text}"
    );
    assert_eq!(due("by 29 February 2027"), Due::Unclear);
    assert_eq!(due("by 31 April"), Due::Unclear);
    assert_eq!(
        due("by Nov 3rd, 2026"),
        Due::One(Date::DayMonth {
            day: 3,
            month: 10,
            year: Some(2026)
        })
    );
    assert_eq!(due("on 3 November"), Due::Unclear);
    assert_eq!(due("by then"), Due::None);
}

#[test]
fn only_an_explicit_line_reference_by_the_same_speaker_applies_a_correction() {
    let notes = concat!(
        "[Ana] Proposal: archive results after release.\n",
        "[Bo] Proposal: archive results after release.\n",
        "[Ana] Correction: my proposal at line 1 is withdrawn.\n",
        "[Ana] I'll draft the release note by Friday.\n",
        "[Ana] Withdrawn: the commitment at line 4.\n",
        "[Bo] Correction: archive results later.\n",
        "[Bo] Correction: see line 1.\n",
    );
    let text = delivered(notes).unwrap();
    assert!(text.contains(&format!("- proposal by `Ana` at {}: changed by a later correction at {}, so its owner and date are not repeated", at(1), at(3))), "{text}");
    assert!(
        text.contains(&format!(
            "- proposal by `Bo` at {} (not a decision or assignment)",
            at(2)
        )),
        "{text}"
    );
    assert!(text.contains(&format!("- commitment by `Ana` at {}: withdrawn by its speaker at {}, so it is not a decision or assignment", at(4), at(5))), "{text}");
    assert!(
        text.contains(&format!(
            "- correction by `Bo` at {} (names no earlier line; not applied)",
            at(6)
        )),
        "{text}"
    );
    assert!(text.contains(&format!("- correction by `Bo` at {} (does not name an earlier turn of this speaker; not applied)", at(7))), "{text}");
    assert!(!text.contains("due Friday"), "{text}");
}

#[test]
fn the_public_control_delivers_nothing() {
    // A numbered ledger with one-off bold field labels has no speaker turns.
    let ledger = "## Maintainer decisions (20 November 2026)\n\n20. **Rollback:** by backup restore.\n21. **Lens model:** one owner.\n- **Release evidence**: not required.\n";
    assert_eq!(delivered(ledger), None);
    let prose = "# Notes\n\nWe talked about the release. Nobody owns it yet.\n";
    assert_eq!(delivered(prose), None);
    assert_eq!(delivered("[lead] The release is on track.\n"), None);
}

#[test]
fn similar_names_stay_distinct() {
    let notes = "[Dana Lee] I'll draft the plan by Friday.\n[Dana Li] I'll review it.\n";
    let text = delivered(notes).unwrap();
    assert!(
        text.contains(
            "- speakers `Dana Lee` and `Dana Li` have similar labels; they are kept distinct"
        ),
        "{text}"
    );
    assert!(
        text.contains("owner `Dana Lee`, due Friday")
            && text.contains("owner `Dana Li`, no due date stated"),
        "{text}"
    );
}

#[test]
fn disabled_switch_closed_request_or_unranged_read_admits_nothing() {
    let returned = [lines(SYNC, 1, 10)];
    let mut settings = AssistSettings::default();
    assert!(!settings.fact_speaker_attribution);
    assert!(!admitted(&settings, true, &returned));
    settings.fact_speaker_attribution = true;
    assert!(admitted(&settings, true, &returned));
    assert!(!admitted(&settings, false, &returned));
    for path in ["src/lib.rs", "/abs/notes.md", "../notes.md"] {
        let other = Observation {
            path: path.into(),
            ..lines(SYNC, 1, 10)
        };
        assert!(!admitted(&settings, true, &[other]), "{path}");
    }
    let unranged = Observation {
        first_line: None,
        last_line: None,
        line_sha256: Vec::new(),
        ..lines(SYNC, 1, 10)
    };
    assert!(!admitted(&settings, true, &[unranged]));
}

#[test]
fn unusable_evidence_falls_through_to_the_ordinary_path() {
    let cancel = AtomicBool::new(false);
    let stale = Observation {
        line_sha256: vec![line_sha256("other"); 10],
        ..lines(SYNC, 1, 10)
    };
    assert!(run_with(SYNC, &[stale], &cancel).is_none());
    assert!(run_with(SYNC, &[lines(SYNC, 1, 10)], &AtomicBool::new(true)).is_none());
    let root = airk_host::test_support::tempdir().unwrap();
    let budget = ScanBudget::new(StopToken::new(&cancel, None), SCAN_LIMITS);
    assert!(prepare(root.path(), DOC, &[lines(SYNC, 1, 10)], STYLE, &budget).is_none());
}

#[test]
fn over_bound_turns_spans_lines_and_files_deliver_nothing() {
    let many: String = (0..=MAX_TURNS)
        .map(|n| format!("[Speaker{}] Point {n}.\n", n % 2))
        .collect();
    assert_eq!(delivered(&many), None);
    let long: String = (0..=MAX_SPAN_LINES)
        .map(|n| format!("[A] Line {n}\n"))
        .collect();
    assert_eq!(delivered(&long), None);
    let wide = format!("[Ana] I'll {}.\n[Bo] Fine.\n", "do it ".repeat(800));
    assert_eq!(delivered(&wide), None);
    let huge = format!("{SYNC}{}", "x".repeat(MAX_FILE_BYTES as usize));
    assert!(run_with(&huge, &[lines(&huge, 1, 10)], &AtomicBool::new(false)).is_none());
}

#[test]
fn nested_fences_hide_their_examples() {
    let notes = "````text\n```\n[A] I'll do it by Friday.\n```\n[B] Decision: ship.\n````\n";
    assert_eq!(delivered(notes), None);
}

#[test]
fn public_front_matter_and_comments_do_not_establish_turns() {
    let notes = concat!(
        "+++\naudience = 'public'\n+++\n",
        "<!--\n[Ada] Decision: hide this.\n-->\n",
        "[Bo] Decision: keep this.\n",
    );
    let text = delivered(notes).unwrap();
    assert!(
        text.contains(&format!("decision stated by `Bo` at {}", at(7))),
        "{text}"
    );
    assert!(!text.contains("Ada"), "{text}");
}

#[test]
fn credential_looking_text_never_appears() {
    let canary = "sk-live-CANARY0123456789";
    let notes = format!(
        "[{canary}] I'll ship it by Friday.\n[Ops] I'll rotate CANARYTOKEN0123456789 by Friday.\n[Ops] Token {canary} is retired?\n[Dev] Decision: retire it.\n"
    );
    let text = delivered(&notes).unwrap();
    assert!(text.contains("owner `Ops`, due Friday"), "{text}");
    assert!(!text.contains("CANARY") && !text.contains("sk-"), "{text}");
}

#[test]
fn lower_bounds_and_repeated_dates_leave_the_deadline_unclear() {
    for note in [
        "[Ada] I will deploy later than Friday.",
        "[Ada] I will stage before Monday and deliver after Monday.",
    ] {
        let text = delivered(note).unwrap();
        assert!(text.contains("no single valid due date stated"), "{text}");
    }
    let text = delivered("[Ada] I will deploy no later than Friday.").unwrap();
    assert!(text.contains("due Friday"), "{text}");
}

#[test]
fn negated_commitments_and_task_markers_do_not_establish_assignments() {
    for note in [
        "[Ada] I will definitely   not deploy by Friday.",
        "[Ada] I will definitely, despite the request, not deploy by Friday.",
        "+++\naudience = 'internal'\n+++\n[Ada] I will deploy by Friday.",
        "[Ada] I will `not` deploy by Friday.",
        "[Ada] I will deploy, but not by Friday.",
        "- [x] Decision: move the cache.",
        "- [X] Decision: move the cache.",
        "> [Ada] Decision: move the cache.",
        "[Ada] \"Decision: move the cache.\"",
        "    [Ada] Decision: move the cache.",
        "---\n[Ada] Decision: move the cache.\n---",
        "<!--\n[Ada] Decision: move the cache.\n-->",
    ] {
        assert!(delivered(note).is_none(), "{note}");
    }
}

#[test]
fn corrections_cannot_name_a_signed_target_or_range() {
    for target in ["line -1", "line 1-4", "line 1 through 4", "line 1, 4"] {
        let notes = format!(
            "[Ada] I will deploy by Friday.\n[Ada] Correction: {target} needs renumbering."
        );
        let text = delivered(&notes).unwrap();
        assert!(text.contains("owner \x60Ada\x60, due Friday"), "{text}");
        assert!(!text.contains("changed by"), "{text}");
    }
}

#[test]
fn competing_corrections_and_unobserved_gaps_decline_the_fact() {
    let notes = concat!(
        "[Ada] I will deploy by Friday.\n",
        "[Ada] Correction: line 1 moves the deadline.\n",
        "[Ada] I withdraw line 1.\n",
    );
    assert!(delivered(notes).is_none());
    let notes = concat!(
        "[Ada] I will deploy by Friday.\n",
        "[Ada] Withdrawn: the commitment at line 1.\n",
        "[Lee] Decision: keep the branch.\n",
    );
    let text = delivered(notes).unwrap();
    assert!(text.contains("withdrawn by its speaker"), "{text}");
    assert!(
        run_with(
            notes,
            &[lines(notes, 1, 1), lines(notes, 3, 3)],
            &AtomicBool::new(false),
        )
        .is_none()
    );
}

#[test]
fn context_and_pair_scans_consume_the_shared_budget() {
    let cancel = AtomicBool::new(false);
    let token = StopToken::new(&cancel, None);
    let budget = ScanBudget::new(
        token,
        ScanLimits {
            matches: 20,
            bytes: 32,
        },
    );
    let doc =
        "An unobserved fence prelude longer than the remaining byte budget.\n[Ada] Decision: go.";
    assert!(scan(DOC, doc, &[2], &budget).is_none());

    let doc = "[Ada Lane] Decision: go.\n[Ada Lanez] I will deploy.";
    let with_matches = |matches| {
        ScanBudget::new(
            token,
            ScanLimits {
                matches,
                bytes: 1024,
            },
        )
    };
    // Two live spans and two turn inspections fit, but the comparison needs another match.
    assert!(scan(DOC, doc, &[1, 2], &with_matches(4)).is_none());
    let Some(Scanned::Turns(found)) = scan(DOC, doc, &[1, 2], &with_matches(5)) else {
        panic!("the comparison should fit with one more match");
    };
    assert_eq!(
        found.similar,
        vec![("Ada Lane".to_owned(), "Ada Lanez".to_owned())]
    );
}
