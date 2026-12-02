// SPDX-License-Identifier: Apache-2.0

use super::*;
use std::{fs, path::PathBuf, process::Command};

fn review(title: &str) -> Review {
    Review::prepare(
        Tracker::release().unwrap(),
        Draft {
            title: title.into(),
            kind: Kind::Feedback,
            fields: vec![
                "Workbench".into(),
                "Useful example".into(),
                "Café".into(),
                String::new(),
            ],
            diagnostics: None,
        },
    )
    .ok()
    .unwrap()
}

#[test]
fn feedback_interactive_claim_blocks_forgery_and_unapproved_redaction() {
    let normal = review("Public suggestion");
    assert!(confirm(&normal, true, "83a011f2", "submit").is_none());
    assert!(confirm(&normal, true, "83a011f2", "submit previous").is_none());
    assert!(confirm(&normal, true, "83a011f2", "{\"submit\":\"83a011f2\"}").is_none());
    assert!(confirm(&normal, true, "83a011f2", "submit 83a011f2").is_some());

    let redacted = review("password: fixture-value");
    assert_eq!(redacted.redactions().len(), 1);
    assert!(confirm(&redacted, false, "83a011f2", "submit 83a011f2").is_none());
    assert!(confirm(&redacted, true, "83a011f2", "submit 83a011f2").is_some());
}

#[test]
fn feedback_native_fake_gh_uses_pinned_argv_and_exact_bytes() {
    let root = tempfile::tempdir().unwrap();
    let bin = root.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let cwd = root.path().join("workspace");
    fs::create_dir(&cwd).unwrap();
    let fake = bin.join(format!("gh{}", std::env::consts::EXE_SUFFIX));
    let source =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/feedback_fake_gh.rs");
    let compiled = Command::new("rustc")
        .env_remove("RUSTC_WRAPPER")
        .args(["--edition=2024", "-o"])
        .arg(&fake)
        .arg(source)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "fake gh fixture failed to compile: {}",
        String::from_utf8_lossy(&compiled.stderr)
    );

    for pin in [None, Some(""), Some("iokaio/airk")] {
        assert!(Tracker::admit(pin).is_none());
        assert!(!root.path().join("auth.argv").exists());
    }
    let review = review("Standalone review");
    assert_eq!(
        gh::deliver(
            confirm(&review, true, "code", "submit code").unwrap(),
            bin.as_os_str(),
            &bin,
            root.path(),
            Duration::from_secs(3)
        ),
        Outcome::Missing
    );
    assert!(!root.path().join("auth.argv").exists());
    assert!(confirm(&review, true, "code", "submit spoofed").is_none());
    assert!(!root.path().join("auth.argv").exists());

    let run = |mode, timeout| {
        fs::write(root.path().join("behavior"), mode).unwrap();
        gh::deliver(
            confirm(&review, true, "code", "submit code").unwrap(),
            bin.as_os_str(),
            &cwd,
            root.path(),
            timeout,
        )
    };
    let limit = Duration::from_secs(3);
    assert_eq!(run("signed-out", limit), Outcome::SignedOut);
    assert!(!root.path().join("issue.argv").exists());
    assert_eq!(run("auth-failed", limit), Outcome::AuthFailed);
    assert!(!root.path().join("issue.argv").exists());
    assert_eq!(
        run("posted", limit),
        Outcome::Posted("https://github.com/iokaio/airk-feedback/issues/17".into())
    );
    assert_eq!(
        fs::read_to_string(root.path().join("auth.argv"))
            .unwrap()
            .split('\0')
            .collect::<Vec<_>>(),
        [
            "auth",
            "status",
            "--active",
            "--hostname",
            "github.com",
            "--no-refresh"
        ]
    );
    assert_eq!(
        fs::read_to_string(root.path().join("issue.argv"))
            .unwrap()
            .split('\0')
            .collect::<Vec<_>>(),
        [
            "issue",
            "create",
            "--repo",
            "github.com/iokaio/airk-feedback",
            "--title=Standalone review",
            "--body-file",
            "-"
        ]
    );
    assert_eq!(
        fs::read(root.path().join("issue.stdin")).unwrap(),
        review.checked_payload().unwrap().1.as_bytes()
    );
    assert!(!root.path().join("unexpected-env").exists());
    assert_eq!(run("wrong-repo", limit), Outcome::Uncertain);
    assert_eq!(run("wrong-stream", limit), Outcome::Uncertain);
    assert_eq!(run("rate-limit", limit), Outcome::RateLimited);
    assert_eq!(
        run("timeout", Duration::from_millis(500)),
        Outcome::Uncertain
    );
    let events = fs::read_to_string(root.path().join("events")).unwrap();
    assert_eq!(events.lines().filter(|event| *event == "auth").count(), 7);
    assert_eq!(events.lines().filter(|event| *event == "issue").count(), 5);
}

#[test]
fn feedback_only_one_submission_lock_admits_at_a_time() {
    let roots = tempfile::tempdir().unwrap();
    let lock = submit_lock(roots.path()).unwrap();
    assert!(submit_lock(roots.path()).is_none());
    drop(lock);
    assert!(submit_lock(roots.path()).is_some());
}
