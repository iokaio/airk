// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service_runtime::agent_hooks::budget::StopToken;
use airk_core::agent_assist::hook::line_sha256;
use std::sync::atomic::AtomicBool;

const MAX_SPAN_LINES: usize = 400;
const STYLE: Style = Style {
    wiki: false,
    prefix: true,
    max_bytes: 1_600,
};
const LAB: &str = "docs/example/session.md";
const GUIDE: &str = "docs/guides/escalation.md";

/// A keyless lab: prerequisites under a heading, pinned and unpinned installs, visible outcomes.
const LAB_TEXT: &str = concat!(
    "# Lab\n",
    "\n",
    "The lab takes about fifteen minutes.\n",
    "\n",
    "## Prerequisites\n",
    "\n",
    "- Docker Desktop in Linux container mode, or any Docker Engine with Compose v2.\n",
    "- Python 3.11 or newer, standard library only.\n",
    "- Optional, for the model-backed grades: a local model server or a provider key.\n",
    "\n",
    "## 1. Bring up the rig\n",
    "\n",
    "```console\n",
    "pip install requests==2.32.3\n",
    "dotnet add package Example.Client\n",
    "docker pull example/server:1.27\n",
    "curl -s http://127.0.0.1:8080/readyz\n",
    "```\n",
    "\n",
    "Validation should report `\"valid\": true` with no findings.\n",
    "\n",
    "```text\n",
    "ledger PASS\n",
    "```\n",
);

/// A path that needs a hosted, billed account, a GPU workstation and Windows.
const GUIDE_TEXT: &str = concat!(
    "# Escalation path\n",
    "\n",
    "A hosted analyzer requires a cloud account.\n",
    "It requires a GPU with 48 GB of memory.\n",
    "Windows only: run it from the workstation.\n",
);

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree(path: &str, text: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    put(root.path(), path, text);
    root
}

fn lines(path: &str, text: &str, first: u32, last: u32) -> Observation {
    Observation {
        path: path.into(),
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

fn audience(codes: &[&str]) -> Vec<String> {
    codes.iter().map(|c| (*c).to_owned()).collect()
}

/// One resolution of `observed` in a worktree holding `text` at `path`.
fn run(
    root: &Path,
    path: &str,
    observed: &[Observation],
    codes: &[&str],
    style: Style,
    cancel: &AtomicBool,
) -> Option<Option<String>> {
    let budget = ScanBudget::new(
        StopToken::new(cancel, None),
        ScanLimits {
            matches: MAX_SCAN_STEPS,
            bytes: MAX_FILE_BYTES as usize,
        },
    );
    prepare(root, path, observed, &audience(codes), style, &budget)
        .map(|fact| fact.map(|f| f.text().to_owned()))
}

/// The rendered facts of a whole-file read.
fn delivered_with(path: &str, text: &str, codes: &[&str], style: Style) -> Option<String> {
    let tree = worktree(path, text);
    run(
        tree.path(),
        path,
        &[lines(path, text, 1, count(text))],
        codes,
        style,
        &AtomicBool::new(false),
    )?
}

fn delivered(path: &str, text: &str, codes: &[&str]) -> Option<String> {
    delivered_with(path, text, codes, STYLE)
}

fn at(path: &str, n: u32) -> String {
    format!("`{path}:{n}`")
}

#[test]
fn the_keyless_lab_lists_prerequisites_pins_and_visible_outcomes() {
    let text = delivered(LAB, LAB_TEXT, &["minutes-20", "no-cloud-account"]).unwrap();
    let expected = [
        format!(
            "Demo evidence in `{LAB}:1-24` (AIRK, read from the working folder) for the stated audience (`20 minutes`, `no cloud account`):"
        ),
        format!(
            "- prerequisites: {} (`Linux`, listed under a prerequisites heading), {} (listed under a prerequisites heading), {} (optional, listed under a prerequisites heading)",
            at(LAB, 7),
            at(LAB, 8),
            at(LAB, 9)
        ),
        format!("- install of `requests` at {} pins `2.32.3`", at(LAB, 14)),
        format!(
            "- the install at {} is unpinned: a floating restore does not reproduce this revision (`Example.Client`)",
            at(LAB, 15)
        ),
        format!(
            "- the install at {} is unpinned: a floating restore does not reproduce this revision (`example/server`)",
            at(LAB, 16)
        ),
        format!(
            "- learner-visible outcome: {}, {}",
            at(LAB, 20),
            at(LAB, 22)
        ),
        "These are the document's stated facts; choosing the example is left to you.".to_owned(),
    ];
    assert_eq!(text, expected.join("\n"));
    assert!(!text.contains("conflicts"), "{text}");
    for said in [
        "Docker Desktop",
        "standard library",
        "ledger PASS",
        "readyz",
    ] {
        assert!(!text.contains(said), "{said}: {text}");
    }
}

#[test]
fn bash_fence_with_info_attributes_cites_the_install_without_an_outcome_claim() {
    let doc = "# Quick start\n\n```bash title=x\npip install sample-tool==1.2.3\n```\n";
    let text = delivered("docs/quick-start.md", doc, &["linux"]).unwrap();
    assert!(
        text.contains("- install of `sample-tool` at `docs/quick-start.md:4` pins `1.2.3`"),
        "{text}"
    );
    assert!(!text.contains("learner-visible outcome"), "{text}");
}

#[test]
fn an_account_or_device_the_audience_lacks_conflicts_by_the_closed_table() {
    let text = delivered(GUIDE, GUIDE_TEXT, &["minutes-20", "no-cloud-account"]).unwrap();
    assert!(
        text.contains(&format!(
            "- prerequisite `cloud account` at {} conflicts with the stated audience constraint `no cloud account`",
            at(GUIDE, 3)
        )),
        "{text}"
    );
    assert!(
        !text.contains("`no GPU`") && !text.contains("constraint `Linux`"),
        "{text}"
    );
    assert!(
        !text.contains("learner-visible outcome"),
        "{text}"
    );
    let text = delivered(GUIDE, GUIDE_TEXT, &["linux", "no-gpu"]).unwrap();
    for line in [
        format!(
            "- prerequisite `GPU` at {} conflicts with the stated audience constraint `no GPU`",
            at(GUIDE, 4)
        ),
        format!(
            "- prerequisite `Windows only` at {} conflicts with the stated audience constraint `Linux`",
            at(GUIDE, 5)
        ),
    ] {
        assert!(text.contains(&line), "{line}\n{text}");
    }
    assert!(!text.contains("`cloud account`"), "{text}");
    for said in ["analyzer", "48 GB", "workstation", "1.50"] {
        assert!(!text.contains(said), "{said}: {text}");
    }
}

#[test]
fn the_public_control_delivers_nothing() {
    // Negated requirements are not prerequisites, and plain prose has no checkpoint.
    let doc = "# Notes\n\nThe design is described below. No cloud account or GPU is needed.\n";
    assert!(delivered("docs/notes.md", doc, &["no-cloud-account", "no-gpu"]).is_none());
    let prose = "# Architecture\n\nThe server indexes documents and answers questions.\n";
    assert!(delivered("docs/arch.md", prose, &["minutes-20"]).is_none());
}

#[test]
fn disabled_switch_closed_request_or_unranged_read_admits_nothing() {
    let returned = [lines(LAB, LAB_TEXT, 1, 24)];
    let mut settings = AssistSettings::default();
    assert!(!settings.fact_demo_checkpoints);
    assert!(!admitted(&settings, true, &returned));
    settings.fact_demo_checkpoints = true;
    assert!(admitted(&settings, true, &returned));
    assert!(!admitted(&settings, false, &returned));
    let code = Observation {
        path: "src/lib.rs".into(),
        ..lines(LAB, LAB_TEXT, 1, 24)
    };
    assert!(!admitted(&settings, true, &[code]));
    let unranged = Observation {
        first_line: None,
        last_line: None,
        line_sha256: Vec::new(),
        ..lines(LAB, LAB_TEXT, 1, 24)
    };
    assert!(!admitted(&settings, true, &[unranged]));
}

#[test]
fn unusable_evidence_falls_through_to_the_ordinary_path() {
    let tree = worktree(LAB, LAB_TEXT);
    let codes = ["no-cloud-account"];
    let cancel = AtomicBool::new(false);
    let stale = Observation {
        line_sha256: vec![line_sha256("other"); 24],
        ..lines(LAB, LAB_TEXT, 1, 24)
    };
    assert!(run(tree.path(), LAB, &[stale], &codes, STYLE, &cancel).is_none());
    let outside = Observation {
        path: "../x.md".into(),
        ..lines(LAB, LAB_TEXT, 1, 24)
    };
    assert!(run(tree.path(), "../x.md", &[outside], &codes, STYLE, &cancel).is_none());
    let halted = AtomicBool::new(true);
    assert!(
        run(
            tree.path(),
            LAB,
            &[lines(LAB, LAB_TEXT, 1, 24)],
            &codes,
            STYLE,
            &halted
        )
        .is_none()
    );
    std::fs::remove_file(tree.path().join(LAB)).unwrap();
    assert!(
        run(
            tree.path(),
            LAB,
            &[lines(LAB, LAB_TEXT, 1, 24)],
            &codes,
            STYLE,
            &cancel
        )
        .is_none()
    );
}

#[test]
fn over_bound_spans_and_files_deliver_nothing_and_long_lists_are_cut() {
    let long: String = (0..MAX_SPAN_LINES + 1)
        .map(|n| format!("Step {n} requires Linux.\n"))
        .collect();
    assert_eq!(delivered(LAB, &long, &["linux"]), None);
    let wide = format!("# Lab\n\nIt requires {}.\n", "Linux ".repeat(800));
    assert_eq!(delivered(LAB, &wide, &["linux"]), None);
    let flood: String = std::iter::once("```console\n".to_owned())
        .chain((0..=MAX_FINDINGS).map(|n| format!("pip install package{n}\n")))
        .chain(std::iter::once("```\n".to_owned()))
        .collect();
    assert_eq!(delivered(LAB, &flood, &["linux"]), None);
    // Within the bounds, at most MAX_INSTALLS are listed and the rest are counted.
    let many: String = std::iter::once("```console\n".to_owned())
        .chain((0..MAX_INSTALLS + 3).map(|n| format!("pip install package{n}\n")))
        .chain(std::iter::once("```\n".to_owned()))
        .collect();
    let roomy = Style {
        max_bytes: 8_000,
        ..STYLE
    };
    let text = delivered_with(LAB, &many, &["linux"], roomy).unwrap();
    assert_eq!(text.matches("is unpinned").count(), MAX_INSTALLS, "{text}");
    assert!(text.contains("\n- 3 further installs not listed"), "{text}");
    // A fact over the byte bound is refused whole rather than cut mid-item.
    assert_eq!(delivered(LAB, &many, &["linux"]), None);
    let huge = format!("{LAB_TEXT}{}", "x".repeat(256 * 1024));
    let tree = worktree(LAB, &huge);
    assert!(
        run(
            tree.path(),
            LAB,
            &[lines(LAB, &huge, 1, 3)],
            &["linux"],
            STYLE,
            &AtomicBool::new(false)
        )
        .is_none()
    );
}

#[test]
fn nested_fences_and_unrenderable_packages_are_not_evidence() {
    // An output fence shown inside a longer fence is an example, not a visible outcome.
    let nested = "# Lab

````markdown
```text
example output
```
````
";
    assert_eq!(delivered(LAB, nested, &["linux"]), None);
    // A package name that is not a guarded value is not rendered.
    let doc = "# Lab

```console
npm install @scope/pkg@2.1.0
pip install shown==1.0
```
";
    let text = delivered(LAB, doc, &["linux"]).unwrap();
    assert!(!text.contains("@scope"), "{text}");
    assert!(text.contains("install of `shown`"), "{text}");
}

#[test]
fn credential_looking_text_never_appears() {
    let canary = "sk-live-CANARY0123456789";
    let doc = format!(
        "# Setup\n\nIt requires the account key {canary} on a cloud account.\n\n```console\npip install {canary}==1.0\nnpm install api_token_pkg\npip install safe-pkg==1.0\n```\n"
    );
    let text = delivered("docs/setup.md", &doc, &["no-cloud-account"]).unwrap();
    assert!(text.contains("install of `safe-pkg`"), "{text}");
    assert!(text.contains("prerequisite `cloud account`"), "{text}");
    assert!(
        !text.contains("CANARY") && !text.contains("sk-") && !text.contains("api_token"),
        "{text}"
    );
}

#[test]
fn install_commands_are_pinned_only_to_exact_versions() {
    let got = |command: &str| -> Vec<(String, Option<String>)> {
        installs(1, command)
            .unwrap_or_default()
            .into_iter()
            .map(|i| (i.package, i.version))
            .collect()
    };
    let pin = |p: &str, v: &str| (p.to_owned(), Some(v.to_owned()));
    let floating = |p: &str| (p.to_owned(), None);
    assert_eq!(
        got("dotnet add package Example.Client --version 7.0.0"),
        [pin("Example.Client", "7.0.0")]
    );
    assert_eq!(
        got("dotnet add src/App.csproj package Example.Client"),
        [floating("Example.Client")]
    );
    assert_eq!(got("$ cargo add serde@1.0.200"), [floating("serde")]);
    assert_eq!(
        got("cargo install ripgrep --version 14.1.0"),
        [pin("ripgrep", "14.1.0")]
    );
    assert_eq!(
        got("npm install @scope/pkg@2.1.0 left-pad"),
        [pin("@scope/pkg", "2.1.0"), floating("left-pad")]
    );
    assert_eq!(
        got("go get example.com/mod@latest"),
        [floating("example.com/mod")]
    );
    assert_eq!(
        got("pip install \"flask>=2\" -r requirements.txt"),
        [floating("flask")]
    );
    assert_eq!(
        got("python -m pip install numpy==2.1.3"),
        [pin("numpy", "2.1.3")]
    );
    assert_eq!(got("gem install rails -v 7.1.0"), [pin("rails", "7.1.0")]);
    assert_eq!(got("docker pull nginx:latest"), [floating("nginx")]);
    assert_eq!(got("docker pull nginx:1.27"), [floating("nginx")]);
    assert!(got("docker compose up -d").is_empty() && got("npm install").is_empty());
}

#[test]
fn optional_negated_and_unrelated_clauses_do_not_prove_conflicts() {
    let doc = concat!(
        "A GPU is not required.\n",
        "A cloud account is optional.\n",
        "A local account is required. Cloud deployments are also supported.\n",
        "You should see a result.\n",
    );
    let text = delivered(LAB, doc, &["no-cloud-account", "no-gpu"]).unwrap();
    assert!(text.contains("optional"), "{text}");
    assert!(!text.contains("conflicts"), "{text}");
}

#[test]
fn malformed_and_unguarded_digest_prefixes_stay_out_of_output() {
    let short = "0123456789abcdefedcba9876543210abcdefabcd";
    let full = "fedcba98765432100123456789abcdef1234567890abcdefabcdef0123456789";
    assert_eq!(full.len(), 64);
    assert!(render_token(TokenKind::Value, &format!("sha256:{full}")).is_none());
    let doc = format!(
        "\x60\x60\x60console\ndocker pull example/first@sha256:{short}\ndocker pull example/second@sha256:{full}\npip install demo==1.2.3\n\x60\x60\x60"
    );
    let text = delivered(LAB, &doc, &["linux"]).unwrap();
    assert!(text.contains("install of \x60demo\x60"), "{text}");
    assert!(
        !text.contains(&short[..12]) && !text.contains(&full[..12]),
        "{text}"
    );
    assert!(
        !text.contains("example/first") && !text.contains("example/second"),
        "{text}"
    );
}

#[test]
fn command_option_values_and_markup_examples_do_not_supply_installs_or_outcomes() {
    for doc in [
        "\x60\x60\x60console\npip install --timeout 60 demo==1.2.3\n\x60\x60\x60",
        "\x60\x60\x60\x60markdown\n\x60\x60\x60console\npip install demo==1.2.3\n\x60\x60\x60\n\x60\x60\x60\x60",
        "Never copy the words 'expected output' into the handout.",
        "The phrase \"expected output\" appears in the handout.",
        "> You should see a result.",
        "    \x60pip install demo==1.2.3\x60",
        "\x60pip install demo==1.2.3",
        "<!--\nYou should see a result.\n-->",
        "---\nYou should see a result.\n---",
    ] {
        assert!(delivered(LAB, doc, &["linux"]).is_none(), "{doc}");
    }
}

#[test]
fn a_comment_or_a_span_sharing_a_line_with_markup_is_not_demo_evidence() {
    let hidden = "# Demo\n\n<!--\n```text\nok\n```\n-->\n\nVisible prose.\n";
    assert!(delivered(LAB, hidden, &["linux"]).is_none());
    let shared = "# Demo\n\n`pip` You should see a result.\n";
    assert!(delivered(LAB, shared, &["linux"]).is_none());
}

#[test]
fn a_gapped_read_and_an_over_budget_prelude_do_not_supply_evidence() {
    let doc = "# Demo\n## Prerequisites\n- Configuration file.\nYou should see a result.";
    let root = worktree(LAB, doc);
    let cancel = AtomicBool::new(false);
    assert!(
        run(
            root.path(),
            LAB,
            &[lines(LAB, doc, 1, 1), lines(LAB, doc, 3, 3)],
            &["linux"],
            STYLE,
            &cancel,
        )
        .is_none()
    );
    let text = run(
        root.path(),
        LAB,
        &[lines(LAB, doc, 3, 4)],
        &["linux"],
        STYLE,
        &cancel,
    )
    .flatten()
    .unwrap();
    assert!(!text.contains("prerequisites"), "{text}");

    let budget = ScanBudget::new(
        StopToken::new(&cancel, None),
        ScanLimits {
            matches: 20,
            bytes: 32,
        },
    );
    let doc =
        "An unobserved prelude longer than the remaining byte budget.\nYou should see a result.";
    assert!(scan(LAB, doc, &[2], &audience(&["linux"]), &budget).is_none());
}

#[test]
fn excess_visible_outcomes_are_counted() {
    let doc: String = (1..=9)
        .map(|step| format!("You should see result {step}.\n"))
        .collect();
    let text = delivered(LAB, &doc, &["linux"]).unwrap();
    assert!(
        text.contains(&at(LAB, 8)) && !text.contains(&at(LAB, 9)),
        "{text}"
    );
    assert!(text.contains(", and 1 more"), "{text}");
}
