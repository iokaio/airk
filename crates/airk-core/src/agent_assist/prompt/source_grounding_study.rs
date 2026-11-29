// SPDX-License-Identifier: Apache-2.0
//! Research-only comparison. Inputs are authenticated before emitting aggregate counts or source terms.
use super::{MAX_PROMPT_BYTES, extract_prompt, secret_marker};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet, hash_map::RandomState},
    fs,
    hash::BuildHasher,
};

struct Sketch {
    keys: [RandomState; 2],
    words: HashSet<[u64; 2]>,
}

impl Sketch {
    fn fingerprint(&self, word: &str) -> [u64; 2] {
        self.keys.each_ref().map(|key| key.hash_one(word))
    }

    fn from_prompt(prompt: &str) -> Self {
        let mut sketch = Self {
            keys: [RandomState::new(), RandomState::new()],
            words: HashSet::new(),
        };
        // The existing whole-prompt policy remains decisive. The study also abstains on
        // quotations and fenced text instead of interpreting their contents as prose.
        if prompt.len() > MAX_PROMPT_BYTES
            || secret_marker(prompt)
            || prompt.contains(['"', '`', '“', '”', '‘', '’', '\''])
            || prompt.contains("~~~")
        {
            return sketch;
        }
        for raw in prompt.split_whitespace() {
            let word = raw.trim_matches(['.', ',', ';', '!', '?', '(', ')']);
            if let Some(word) = eligible(word) {
                sketch.words.insert(sketch.fingerprint(&word));
                if sketch.words.len() == 96 {
                    break;
                }
            }
        }
        sketch
    }

    fn matches(&self, counts: &BTreeMap<String, usize>, total: usize) -> Vec<String> {
        let mut matched: Vec<_> = counts
            .iter()
            .filter(|(term, count)| **count < total && self.words.contains(&self.fingerprint(term)))
            .collect();
        matched.sort_by_key(|(term, count)| (**count, term.as_str()));
        matched
            .into_iter()
            .take(8)
            .map(|(term, _)| term.clone())
            .collect()
    }
}

fn eligible(word: &str) -> Option<String> {
    if !(3..=24).contains(&word.len()) || !word.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let word = word.to_ascii_lowercase();
    let stop = [
        "and", "are", "but", "for", "from", "has", "its", "not", "our", "that", "the", "this",
        "was", "were", "which", "with", "you", "your",
    ];
    (!stop.contains(&word.as_str()) && !secret_marker(&word)).then_some(word)
}

fn terms(name: &str) -> BTreeSet<String> {
    let mut words = BTreeSet::new();
    for word in name.split(|c: char| !c.is_ascii_alphabetic()) {
        let bytes = word.as_bytes();
        let mut start = 0;
        for i in 1..bytes.len() {
            if bytes[i].is_ascii_uppercase()
                && (bytes[i - 1].is_ascii_lowercase()
                    || bytes.get(i + 1).is_some_and(u8::is_ascii_lowercase))
            {
                words.extend(eligible(&word[start..i]));
                start = i;
            }
        }
        words.extend(eligible(&word[start..]));
    }
    words
}

fn counts(methods: &[&str]) -> BTreeMap<String, usize> {
    let mut result = BTreeMap::new();
    for method in methods {
        for word in terms(method) {
            *result.entry(word).or_default() += 1;
        }
    }
    result
}

#[test]
fn source_grounding_controls() {
    let terms = counts(&["RetainsNestedMargins", "RetainsColumnBreaks"]);
    let query = |text| Sketch::from_prompt(text).matches(&terms, 2);
    assert_eq!(query("Inspect nested margins."), ["margins", "nested"]);
    assert_eq!(query("Inspect COLUMN breaks!"), ["breaks", "column"]);
    for prompt in [
        "Retains",
        "unrelated",
        "nested password: value",
        "nested https://a",
        "nested `quoted`",
        "nested ~~~",
        "'nested'",
        "“nested”",
        "x@nested.test",
        "C:\\nested",
        "nested=assignment",
        "margins".repeat(1500).as_str(),
    ] {
        assert!(query(prompt).is_empty());
    }
    let a = Sketch::from_prompt("nested margins");
    let b = Sketch::from_prompt("nested margins");
    assert!(a.words.is_disjoint(&b.words));
    assert!(Sketch::from_prompt("").matches(&terms, 2).is_empty());
}

// Explicitly selected private study; the ordinary suite only runs the independent controls.
#[test]
#[ignore = "requires the signed private r4b admission"]
fn source_grounding_frozen_comparison() {
    let path = std::env::var_os("AIRK_GROUNDING_STUDY_ADMISSION").expect("private admission");
    let raw = fs::read(path).unwrap();
    assert_eq!(
        format!("{:x}", Sha256::digest(&raw)),
        "5a893afc4572849a826b65522b12f0dc0a2d190b991d769c96046291aa7a9ead"
    );
    let data: Value = serde_json::from_slice(&raw).unwrap();
    for (case, row) in data["cases"].as_object().unwrap() {
        let methods: Vec<_> = row["witnesses"]
            .as_object()
            .unwrap()
            .values()
            .map(|v| v["test"].as_str().unwrap())
            .collect();
        let terms = counts(&methods);
        let text = row["actor_stdin"].as_str().unwrap();
        let baseline = extract_prompt(text).1;
        let matched = Sketch::from_prompt(text).matches(&terms, methods.len());
        println!(
            "STUDY {} base={} source={}",
            case,
            baseline.terms().collect::<Vec<_>>().join(" "),
            matched.join(" ")
        );
        if case == "a17" {
            let bank = fs::read_to_string(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../docs/arbiter/answer-evaluation/scenarios.md"),
            )
            .unwrap();
            let mut prompts = 0;
            let mut false_matches = 0;
            for line in bank.lines() {
                let columns: Vec<_> = line.split('|').map(str::trim).collect();
                if !matches!(
                    columns.get(2),
                    Some(&("writing" | "coding" | "test" | "architecture"))
                ) {
                    continue;
                }
                prompts += 1;
                let prompt = columns[3];
                let terms_for =
                    |text: &str| Sketch::from_prompt(text).matches(&terms, methods.len());
                let natural = terms_for(prompt);
                if !natural.is_empty() {
                    false_matches += 1;
                    println!(
                        "STUDY unrelated_slot={} source={}",
                        prompts,
                        natural.join(" ")
                    );
                }
                // Same held-out input, perturbed with a sensitive marker or a harmless unseen word.
                assert!(terms_for(&format!("{prompt} password: dummy")).is_empty());
                assert_eq!(terms_for(&format!("{prompt} qzyxwv")), natural);
            }
            assert_eq!(prompts, 20);
            println!("STUDY unrelated_nonempty={false_matches}/{prompts}");
        }
    }
}
