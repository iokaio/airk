// SPDX-License-Identifier: Apache-2.0
//! The behavior cases in `skills/cases/` cite the Payments fixture. An agent
//! runs them in qualification. This test only proves that each case is
//! complete and that its citations are where it says.
use super::{generator::repository, tests::DESIGNED};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    skill: String,
    request: String,
    /// Text that the user pastes with the request.
    supplied: Option<String>,
    /// What the answer has to cite in this run.
    required: Vec<Citation>,
    /// Real text that looks like the answer and is not.
    misleading: Vec<Citation>,
    answer: Judgment,
    unavailable: Unavailable,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Citation {
    folder: String,
    path: String,
    lines: Option<[usize; 2]>,
    sheet: Option<String>,
    range: Option<String>,
    /// Pins a file whose text this test cannot read.
    sha256: Option<String>,
    text: String,
    shows: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Judgment {
    states: Vec<String>,
    never: Vec<String>,
}

/// The same request again with one input missing.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Unavailable {
    withheld: Vec<String>,
    change: Option<String>,
    /// Often a part of the normal set. Empty if the answer is a question.
    required: Vec<Citation>,
    states: Vec<String>,
    never: Vec<String>,
}

fn folder(name: &str) -> &'static str {
    match name {
        "Exporter" => "exporter",
        "Specs" => "payments",
        "Importer" => "importer",
        _ => panic!("{name} is not in the Payments group"),
    }
}

fn verify(citation: &Citation) {
    let path = repository()
        .join("fixtures/workbench-v2/workspace")
        .join(folder(&citation.folder))
        .join(&citation.path);
    let bytes = fs::read(&path).unwrap();
    assert!(!citation.shows.is_empty());
    match (
        citation.lines,
        &citation.sheet,
        &citation.range,
        &citation.sha256,
    ) {
        (Some([first, last]), None, None, None) => {
            assert!(1 <= first && first <= last);
            let text = String::from_utf8(bytes).unwrap();
            let lines: Vec<_> = text.lines().collect();
            assert_eq!(
                lines[first - 1..last].join("\n").trim(),
                citation.text,
                "{} {first}",
                citation.path
            );
        }
        // The cell text was read from the workbook by hand. The digest shows
        // that it is still the same workbook.
        (None, Some(sheet), Some(range), Some(pinned)) => {
            assert_eq!((sheet.as_str(), range.as_str()), ("Payouts", "D18"));
            let found: String = Sha256::digest(&bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            assert_eq!(&found, pinned);
        }
        _ => panic!("{} has no single exact place", citation.path),
    }
}

#[test]
fn skill_cases_cite_the_payments_fixture() {
    let cases = repository().join("skills/cases");
    let mut names = BTreeSet::new();
    for entry in fs::read_dir(cases).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|kind| kind != "json") {
            continue;
        }
        let case: Case = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(path.file_stem().unwrap().to_str().unwrap(), case.skill);
        assert!(!case.request.is_empty());
        assert!(case.supplied.is_none_or(|text| !text.is_empty()));
        assert!(!case.required.is_empty() && !case.misleading.is_empty());
        case.required
            .iter()
            .chain(&case.misleading)
            .chain(&case.unavailable.required)
            .for_each(verify);
        for judgment in [
            (&case.answer.states, &case.answer.never),
            (&case.unavailable.states, &case.unavailable.never),
        ] {
            assert!(!judgment.0.is_empty() && !judgment.1.is_empty());
        }
        // Something is missing: a folder, or what `change` describes.
        assert!(case.unavailable.withheld.is_empty() == case.unavailable.change.is_some());
        for name in &case.unavailable.withheld {
            folder(name);
            assert!(
                case.unavailable
                    .required
                    .iter()
                    .all(|citation| citation.folder != *name),
                "{}: a required place is in {name}, which is withheld",
                case.skill
            );
        }
        names.insert(case.skill);
    }
    let designed: BTreeSet<_> = DESIGNED.iter().map(|(name, _)| name.to_string()).collect();
    assert_eq!(names, designed);
}
