// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::{
    cli::{Io, feedback::tests::FakeGh},
    workbench::ChatEditMode,
};
use std::{
    cell::RefCell,
    fs,
    io::{Cursor, Read, Write},
    path::Path,
    rc::Rc,
    time::Instant,
};

const TITLE: &str = "A fictional terminal suggestion";
const SECRET: &str = "password: feedback-fixture-only";
const BODY: &str = concat!(
    "Report type: Feedback\n",
    "\n## AIRK area\n\nTerminal\n",
    "\n## What worked or caused friction\n\nThe preview is clear.\n",
    "\n## Why\n\nI could review it.\n",
);

#[test]
fn feedback_chat_posts_reviewed_bytes_and_preserves_the_active_turn() {
    let gh = FakeGh::new();
    fs::write(gh.path().join("behavior"), "posted").unwrap();
    let cursor = WorkbenchTurnCursor {
        owner_id: Incarnation::from_bytes([1; 16]),
        conversation_id: Incarnation::from_bytes([2; 16]),
        click_id: Incarnation::from_bytes([3; 16]),
        sequence: 17,
    };
    let packet = Incarnation::from_bytes([4; 16]);
    let mut chat = chat_with_active_turn(gh.path(), &cursor, packet);
    let draft = serde_json::to_value(&chat.draft).unwrap();

    for suggestion in [SECRET, ""] {
        let diagnostics = Rc::new(RefCell::new(Vec::new()));
        let expected_body = if suggestion.is_empty() {
            BODY.to_owned()
        } else {
            format!("{BODY}\n## Suggested improvement\n\n[Redacted]\n")
        };
        let mut input = AnswerAfterReview {
            lines: Cursor::new(
                format!("feedback\n{TITLE}\nTerminal\nThe preview is clear.\nI could review it.\n{suggestion}\nn\n")
                    .into_bytes(),
            ),
            answer: Some(|| {
                let diagnostics = diagnostics.borrow();
                let transcript = std::str::from_utf8(&diagnostics).unwrap();
                assert!(transcript.contains(&format!(
                    "Everything you send will be publicly visible on GitHub, including any diagnostic details you include. The issue will be posted under your GitHub account. Review the full title and issue text before submitting.\nDestination: https://github.com/iokaio/airk-feedback\nExact title ({} bytes):\n{TITLE}\nExact issue body ({} bytes):\n{expected_body}\n",
                    TITLE.len(),
                    expected_body.len()
                )));
                assert!(!gh.path().join("events").exists());
                assert!(!transcript.contains(SECRET));
                if suggestion == SECRET {
                    assert!(transcript.contains("Redacted Suggested improvement (CredentialKey)"));
                    assert!(transcript.ends_with("Type redact to approve the shown removal, edit to revise, or Enter to cancel: "));
                    assert!(!transcript.contains("Type submit "));
                    return "submit unapproved\n".to_owned();
                }
                let (_, prompt) = transcript.rsplit_once("Type submit ").unwrap();
                let (code, _) = prompt.split_once(" to post this public issue").unwrap();
                assert_eq!(code.len(), 8);
                format!("submit {code}\n")
            }),
        };
        let mut stdout = Vec::new();
        let mut stderr = SharedOutput(Rc::clone(&diagnostics));
        let mut streams = Io {
            read_attempt: None,
            stdin: &mut input,
            stdout: &mut stdout,
            stderr: &mut stderr,
            full_responses: false,
            window: None,
        };
        let mut cx = Context {
            output: Output::Text,
            io: &mut streams,
        };
        chat.line(&mut cx, "/feedback".to_owned(), |cx| gh.run_form(cx))
            .unwrap();
        assert!(
            input.answer.is_none(),
            "the form never requested confirmation"
        );
        let active = chat
            .active
            .as_ref()
            .expect("feedback cleared the active turn");
        assert_eq!(active.click, cursor.click_id);
        assert_eq!(active.packet, packet);
        assert!(active.cursor.as_ref() == Some(&cursor));
        assert_eq!(serde_json::to_value(&chat.draft).unwrap(), draft);

        if suggestion == SECRET {
            assert!(stdout.is_empty());
            assert!(!gh.path().join("events").exists());
        } else {
            let stdout = String::from_utf8(stdout).unwrap();
            assert!(stdout.contains("https://github.com/iokaio/airk-feedback/issues/17"));
        }
    }

    assert_eq!(
        fs::read_to_string(gh.path().join("events")).unwrap(),
        "auth\nissue\n"
    );
    assert_eq!(
        fs::read_to_string(gh.path().join("issue.argv"))
            .unwrap()
            .split('\0')
            .collect::<Vec<_>>(),
        [
            "issue",
            "create",
            "--repo",
            "github.com/iokaio/airk-feedback",
            "--title=A fictional terminal suggestion",
            "--body-file",
            "-",
        ]
    );
    assert_eq!(
        fs::read(gh.path().join("issue.stdin")).unwrap(),
        BODY.as_bytes()
    );
}

fn chat_with_active_turn(root: &Path, cursor: &WorkbenchTurnCursor, packet: Incarnation) -> Chat {
    let renew_at = Instant::now() + Duration::from_secs(3600);
    Chat {
        owner: Owner::fixture(cursor.owner_id, renew_at),
        scope: Scope::fixture(root.join("no-service"), renew_at),
        conversation: cursor.conversation_id,
        draft: TurnDraft {
            revision: Incarnation::from_bytes([5; 16]),
            read_scope_id: "ab".repeat(32).parse().unwrap(),
            destination: "Fictional chat route".into(),
            prompt: "Keep this chat draft".into(),
            context_enabled: false,
            attachment_budget_bytes: Some(512),
            history: Vec::new(),
            skill: None,
            evidence: Vec::new(),
        },
        options: ChatOptions {
            project: None,
            index: Vec::new(),
            adapter: "fixture".into(),
            edit_mode: ChatEditMode::ReadOnly,
        },
        working_directory: root.display().to_string(),
        review: None,
        confirmation: None,
        active: Some(Active {
            click: cursor.click_id,
            packet,
            cursor: Some(cursor.clone()),
        }),
    }
}

struct SharedOutput(Rc<RefCell<Vec<u8>>>);

impl Write for SharedOutput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct AnswerAfterReview<F> {
    lines: Cursor<Vec<u8>>,
    answer: Option<F>,
}

impl<F: FnOnce() -> String> Read for AnswerAfterReview<F> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let count = self.lines.read(bytes)?;
        if count == 0
            && let Some(answer) = self.answer.take()
        {
            self.lines = Cursor::new(answer().into_bytes());
            return self.lines.read(bytes);
        }
        Ok(count)
    }
}

#[test]
fn feedback_chat_renews_leases_while_the_form_has_the_console() {
    let (renewed, observed) = sync_channel(1);
    with_feedback_renewal(
        || {
            let _ = renewed.try_send(());
            Ok(())
        },
        || observed.recv_timeout(Duration::from_secs(5)).unwrap(),
    )
    .unwrap();
}

#[test]
fn terminal_send_requires_a_fresh_confirmation_on_its_own_line() {
    let issued = Incarnation::from_bytes([7; 16]);
    let mut pending = Some(issued);
    assert_eq!(consume_confirmation(&mut pending, "/send"), Some(false));
    assert_eq!(consume_confirmation(&mut pending, "SEND 07070707"), None);

    let mut pending = Some(issued);
    assert_eq!(
        consume_confirmation(&mut pending, "SEND 07070707"),
        Some(true)
    );
    assert_eq!(consume_confirmation(&mut pending, "SEND 07070707"), None);

    let mut changed = Some(Incarnation::from_bytes([8; 16]));
    assert_eq!(
        consume_confirmation(&mut changed, "SEND 07070707"),
        Some(false)
    );
}
