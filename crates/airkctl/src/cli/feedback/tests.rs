// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::feedback::{confirm_owner, gh, submit_in, submit_lock, submit_with_budget};
#[cfg(windows)]
use crate::feedback::{OwnerSubmission, owner_result};
use std::time::Duration;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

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

pub(crate) struct FakeGh {
    root: airk_ipc::test_support::PrivateTempDir,
    bin: PathBuf,
    workspace: PathBuf,
}

impl FakeGh {
    pub(crate) fn new() -> Self {
        let root = airk_ipc::test_support::PrivateTempDir::new().unwrap();
        let bin = root.path().join("bin");
        fs::create_dir(&bin).unwrap();
        let workspace = root.path().join("workspace");
        fs::create_dir(&workspace).unwrap();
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
        Self {
            root,
            bin,
            workspace,
        }
    }

    pub(crate) fn path(&self) -> &Path {
        self.root.path()
    }

    pub(crate) fn submit(&self, confirmed: Confirmed<'_>) -> Outcome {
        submit_with_budget(
            confirmed,
            Some(self.bin.as_os_str()),
            &self.workspace,
            self.path(),
            Duration::from_secs(3),
        )
    }

    #[cfg(windows)]
    pub(in crate::cli) fn run_form(&self, cx: &mut Context) -> u8 {
        run_in_console(
            cx,
            || true,
            |confirmed| {
                submit_in(
                    confirmed,
                    Some(self.bin.as_os_str()),
                    &self.workspace,
                    self.path(),
                )
            },
        )
    }
}

#[test]
fn feedback_native_fake_gh_uses_pinned_argv_and_exact_bytes() {
    let fake = FakeGh::new();
    let root = fake.path();
    let bin = &fake.bin;
    let cwd = &fake.workspace;

    for pin in [None, Some(""), Some("iokaio/airk")] {
        assert!(Tracker::admit(pin).is_none());
        assert!(!root.join("auth.argv").exists());
    }
    let review = review("Standalone review");
    assert_eq!(
        gh::deliver(
            confirm(&review, true, "code", "submit code").unwrap(),
            bin.as_os_str(),
            bin,
            root,
            Duration::from_secs(3),
            || Ok(()),
        ),
        Outcome::Missing
    );
    assert!(!root.join("auth.argv").exists());
    assert!(confirm(&review, true, "code", "submit spoofed").is_none());
    assert!(!root.join("auth.argv").exists());

    let run = |mode, timeout| {
        fs::write(root.join("behavior"), mode).unwrap();
        gh::deliver(
            confirm(&review, true, "code", "submit code").unwrap(),
            bin.as_os_str(),
            cwd,
            root,
            timeout,
            || Ok(()),
        )
    };
    let limit = Duration::from_secs(3);
    assert_eq!(run("signed-out", limit), Outcome::SignedOut);
    assert!(!root.join("issue.argv").exists());
    assert_eq!(run("auth-failed", limit), Outcome::AuthFailed);
    assert!(!root.join("issue.argv").exists());
    assert_eq!(
        run("posted", limit),
        Outcome::Posted("https://github.com/iokaio/airk-feedback/issues/17".into())
    );
    assert_eq!(
        fs::read_to_string(root.join("auth.argv"))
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
        fs::read_to_string(root.join("issue.argv"))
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
        fs::read(root.join("issue.stdin")).unwrap(),
        review.checked_payload().unwrap().1.as_bytes()
    );
    assert!(!root.join("unexpected-env").exists());
    assert_eq!(run("wrong-repo", limit), Outcome::Uncertain);
    assert_eq!(run("wrong-stream", limit), Outcome::Uncertain);
    assert_eq!(run("rate-limit", limit), Outcome::RateLimited);
    assert_eq!(
        run("timeout", Duration::from_millis(500)),
        Outcome::Uncertain
    );
    let events = fs::read_to_string(root.join("events")).unwrap();
    assert_eq!(events.lines().filter(|event| *event == "auth").count(), 7);
    assert_eq!(events.lines().filter(|event| *event == "issue").count(), 5);
}

#[test]
fn feedback_only_one_submission_lock_admits_at_a_time() {
    let roots = airk_ipc::test_support::PrivateTempDir::new().unwrap();
    let lock = submit_lock(roots.path()).unwrap();
    assert!(submit_lock(roots.path()).is_none());
    drop(lock);
    assert!(submit_lock(roots.path()).is_some());
}

#[cfg(windows)]
const FIXTURE_HOME: &str = "AIRK_TEST_FEEDBACK_CUSTODY_HOME";

#[cfg(windows)]
impl FakeGh {
    pub(crate) fn configure_owner_fixture(&self, command: &mut Command) {
        command.env(FIXTURE_HOME, self.path());
    }

    /// Exercise the real console confirmation and duplicate-risk prompt
    /// against the same private fixture root as the owner process.
    pub(crate) fn assert_foreground_duplicate_refusal(&self) {
        use std::{
            cell::RefCell,
            io::{Cursor, Write},
        };

        #[derive(Default)]
        struct Transcript(RefCell<Vec<u8>>);
        impl Write for &Transcript {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.0.borrow_mut().write(bytes)
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        struct Console<'a> {
            transcript: &'a Transcript,
            input: Cursor<Vec<u8>>,
            next_answer: u8,
        }
        impl Read for Console<'_> {
            fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
                let count = self.input.read(bytes)?;
                if count > 0 || bytes.is_empty() {
                    return Ok(count);
                }
                let transcript = self.transcript.0.borrow();
                let transcript = std::str::from_utf8(&transcript).unwrap();
                let answer = match self.next_answer {
                    0 => {
                        let (_, prompt) = transcript.rsplit_once("Type submit ").unwrap();
                        let (code, _) = prompt.split_once(" to post this public issue").unwrap();
                        format!("submit {code}\n")
                    }
                    1 => {
                        assert!(
                            transcript.contains(
                                "An earlier Submit of this exact feedback may have posted."
                            )
                        );
                        assert_eq!(
                            transcript
                                .matches("Exact title (17 bytes):\nPublic suggestion\n")
                                .count(),
                            2
                        );
                        assert!(transcript.contains("Type duplicate "));
                        "\n".to_owned()
                    }
                    _ => return Ok(0),
                };
                self.next_answer += 1;
                self.input = Cursor::new(answer.into_bytes());
                self.input.read(bytes)
            }
        }

        let transcript = Transcript::default();
        let mut input = Console {
            transcript: &transcript,
            input: Cursor::new(
                "feedback\nPublic suggestion\nWorkbench\nUseful example\nCafé\n\nn\n"
                    .as_bytes()
                    .to_vec(),
            ),
            next_answer: 0,
        };
        let mut stdout = Vec::new();
        let mut stderr = &transcript;
        let mut streams = super::super::Io {
            read_attempt: None,
            stdin: &mut input,
            stdout: &mut stdout,
            stderr: &mut stderr,
            full_responses: false,
            window: None,
        };
        let mut cx = Context {
            output: Output::Json,
            io: &mut streams,
        };
        assert_eq!(self.run_form(&mut cx), ExitClass::Refused.code());
        assert_eq!(input.next_answer, 2);
        assert!(stdout.is_empty());
        let transcript = String::from_utf8(transcript.0.into_inner()).unwrap();
        let refusal: serde_json::Value =
            serde_json::from_str(transcript.rsplit_once("or Enter to cancel: ").unwrap().1)
                .unwrap();
        assert_eq!(refusal["code"], "feedback_duplicate_risk_unconfirmed");
    }
}

#[cfg(windows)]
pub(crate) fn submit_owner_fixture(
    review: &Review,
    digest: Option<&str>,
    timeout: Duration,
) -> OwnerSubmission {
    let root = PathBuf::from(std::env::var_os(FIXTURE_HOME).unwrap());
    let outcome = confirm_owner(review, digest).map_or_else(
        |outcome| outcome,
        |confirmed| {
            submit_with_budget(
                confirmed,
                Some(root.join("bin").as_os_str()),
                &root.join("workspace"),
                &root,
                timeout,
            )
        },
    );
    owner_result(outcome)
}

#[test]
fn feedback_pre_delivery_failures_create_no_dispatch_record() {
    let fake = FakeGh::new();
    let redacted = review("password: synthetic-fixture-value");
    let review = review("Public suggestion");
    let safe = || confirm(&review, true, "code", "submit code").unwrap();
    assert!(matches!(
        confirm_owner(&redacted, None),
        Err(Outcome::SecretsDetected)
    ));
    assert!(
        Review::prepare(
            Tracker::release().unwrap(),
            Draft {
                title: String::new(),
                kind: Kind::Feedback,
                fields: Vec::new(),
                diagnostics: None
            },
        )
        .is_err()
    );
    assert_eq!(
        submit_in(
            safe(),
            Some(fake.workspace.as_os_str()),
            &fake.workspace,
            fake.path()
        ),
        Outcome::Missing
    );
    assert_eq!(
        fake.submit(Confirmed {
            duplicate_risk_digest: Some(&review.digest()),
            ..safe()
        }),
        Outcome::StaleConfirmation
    );
    assert!(!fake.path().join("auth.argv").exists());
    for (mode, expected) in [
        ("signed-out", Outcome::SignedOut),
        ("auth-failed", Outcome::AuthFailed),
    ] {
        fs::write(fake.path().join("behavior"), mode).unwrap();
        assert_eq!(fake.submit(safe()), expected);
        assert!(!fake.path().join(".airk-feedback-custody").exists());
        assert!(!fake.path().join("issue.argv").exists());
    }
}
