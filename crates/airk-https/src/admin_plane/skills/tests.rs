// SPDX-License-Identifier: Apache-2.0
//! Who may change personal skills through the service, and what a page learns
//! when its session ends. Every test owns a private profile folder.
use super::super::evidence::tests::{PORT, answer, cookie, parent, post, refuses_every_stranger};
use super::*;
use airk_ipc::personal_skills::Profile;
use http_body_util::Full;
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

const OPERATIONS: [&str; 4] = [
    local::SKILLS_LIST_OPERATION,
    local::SKILLS_PREVIEW_OPERATION,
    local::SKILLS_APPLY_OPERATION,
    local::SKILLS_COMPARE_OPERATION,
];
const TWO: [&str; 2] = ["airk-navigate", "airk-review"];

fn address(operation: &str) -> String {
    format!("/admin/api/v1/call/{operation}")
}

/// A private profile and the plane that serves it.
struct Desk {
    root: tempfile::TempDir,
}

impl Desk {
    fn new() -> Self {
        let root = airk_host::test_support::tempdir().unwrap();
        airk_ipc::endpoint::prepare_root(&root.path().join("state")).unwrap();
        airk_ipc::endpoint::prepare_root(&root.path().join("home")).unwrap();
        Self { root }
    }

    /// Codex's personal folder.
    fn folder(&self) -> PathBuf {
        self.root.path().join("home").join(".agents").join("skills")
    }

    fn skill(&self, name: &str) -> PathBuf {
        self.folder().join(name).join("SKILL.md")
    }

    /// `begun` runs when the work of one call begins.
    fn source(&self, begun: impl Fn() + Send + Sync + 'static) -> BrowserSkills {
        let (home, state) = (
            self.root.path().join("home"),
            self.root.path().join("state"),
        );
        Arc::new(move || {
            begun();
            Ok(PersonalSkills::of_release(
                Profile::private(home.clone()),
                state.clone(),
            ))
        })
    }

    fn plane(&self) -> AdminPlane {
        plane(self.source(|| {}))
    }
}

fn plane(skills: BrowserSkills) -> AdminPlane {
    AdminPlane::new(
        Arc::new(|_| Box::pin(async { panic!("a skill call reached a control operation") })),
        Incarnation::from_bytes([9; 16]),
    )
    .with_browser_skills(skills)
    .with_read_parent(parent())
}

fn operation(action: &str) -> Value {
    json!({
        "client": "codex", "shared": false, "action": action,
        "selection": {"kind": "names", "names": TWO}
    })
}

async fn call(plane: &AdminPlane, operation: &str, body: &Value) -> (u16, Value) {
    answer(plane, post(&address(operation), cookie(), body.to_string())).await
}

/// The change that a person approves after its review.
async fn approved(plane: &AdminPlane, action: &str) -> Value {
    let mut change = operation(action);
    let (status, review) = call(plane, local::SKILLS_PREVIEW_OPERATION, &change).await;
    assert_eq!(status, 200, "{review}");
    change["request_id"] = review["result"]["request_id"].clone();
    change["confirm"] = review["result"]["confirm"].clone();
    change
}

fn body_of(operation: &str) -> Value {
    match operation {
        local::SKILLS_LIST_OPERATION => json!({"client": "codex", "shared": false}),
        local::SKILLS_COMPARE_OPERATION => {
            json!({"client": "codex", "shared": false, "name": TWO[0]})
        }
        local::SKILLS_PREVIEW_OPERATION => self::operation("install"),
        _ => {
            let mut change = self::operation("install");
            change["request_id"] = json!(format!("skl_{}", "0".repeat(80)));
            change["confirm"] = Value::Null;
            change
        }
    }
}

fn state_of<'a>(inventory: &'a Value, name: &str) -> &'a Value {
    inventory["result"]["skills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == name)
        .map_or(&Value::Null, |row| &row["state"])
}

#[tokio::test]
async fn a_signed_in_page_reviews_installs_compares_and_removes() {
    let desk = Desk::new();
    let plane = desk.plane();
    let (_, before) = call(
        &plane,
        local::SKILLS_LIST_OPERATION,
        &body_of("skills.list"),
    )
    .await;
    assert_eq!(before["operation"], "skills.list");
    assert_eq!(state_of(&before, TWO[0]), "missing");

    let install = approved(&plane, "install").await;
    assert!(!desk.folder().exists(), "the review wrote something");
    let (status, installed) = call(&plane, local::SKILLS_APPLY_OPERATION, &install).await;
    assert_eq!(status, 200, "{installed}");
    assert_eq!(installed["result"]["complete"], true);
    assert_eq!(installed["result"]["counts"]["installed"], 2);
    // The page is told what stands on the disk.
    for name in TWO {
        assert!(desk.skill(name).is_file());
    }
    let shown = installed["result"]["destination"]["path"].as_str().unwrap();
    assert_eq!(
        Path::new(shown).canonicalize().unwrap(),
        desk.folder().canonicalize().unwrap()
    );

    std::fs::write(desk.skill(TWO[0]), "mine\n").unwrap();
    let (_, compared) = call(
        &plane,
        local::SKILLS_COMPARE_OPERATION,
        &body_of("skills.compare"),
    )
    .await;
    let file = compared["result"]["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|file| file["path"] == "SKILL.md")
        .unwrap();
    assert_eq!(
        (&file["local_text"], &file["state"]),
        (&json!("mine\n"), &json!("changed"))
    );

    let remove = approved(&plane, "remove").await;
    assert_eq!(remove["confirm"], "codex");
    let (status, removed) = call(&plane, local::SKILLS_APPLY_OPERATION, &remove).await;
    assert_eq!(status, 200, "{removed}");
    // The edited copy stays, and the answer says so.
    assert_eq!(removed["result"]["counts"]["removed"], 1);
    assert_eq!(removed["result"]["counts"]["kept"], 1);
    assert!(desk.skill(TWO[0]).is_file() && !desk.skill(TWO[1]).exists());
}

#[tokio::test]
async fn nothing_but_an_admitted_session_reaches_the_skills() {
    let plane = plane(Arc::new(|| panic!("a refused request reached the skills")));
    for operation in OPERATIONS {
        let body = body_of(operation).to_string();
        refuses_every_stranger(&plane, &address(operation), &body).await;

        // A valid bearer reaches browser admission, which must precede body reads.
        let oversized = post(
            &address(operation),
            ("authorization", format!("Bearer {}", access::TEST_SECRET)),
            " ".repeat(MAX_REQUEST_BODY_BYTES as usize + 1),
        );
        let (status, reply) = answer(&plane, oversized).await;
        assert_eq!(
            (status, reply["error"]["code"].as_str()),
            (401, Some("admin_session_invalid")),
            "{operation}"
        );
    }
}

/// The editor's protected entry, a program's bearer and every other browser
/// operation share the table. The pipe carries a `ControlMethod`.
#[tokio::test]
async fn no_other_entry_serves_the_skill_rows() {
    let plane = plane(Arc::new(|| panic!("another entry reached the skills")));
    for operation in OPERATIONS {
        for caller in [Caller::NativeOwner, Caller::Http] {
            let body = Full::new(Bytes::from(body_of(operation).to_string()));
            let refused = plane
                .call(operation, Some(secrets::SERVICE_SPACE), body, caller)
                .await
                .err();
            assert_eq!(
                refused,
                Some(AdminCode::AdminMalformedRequest),
                "{operation}"
            );
        }
        let row = operations::table().unwrap().admin_row(operation).unwrap();
        assert_eq!(row.surfaces, [contract::Surface::Admin], "{operation}");
        for method in [operation.replace('.', "_"), operations::snake(&row.method)] {
            for native in [
                json!(method),
                json!({ (method.as_str()): body_of(operation) }),
            ] {
                let Err(error) = serde_json::from_value::<ControlMethod>(native) else {
                    panic!("the pipe knows {method}");
                };
                assert!(error.to_string().contains("unknown variant"), "{error}");
            }
        }
    }
}

#[tokio::test]
async fn a_body_that_names_a_path_or_an_unknown_client_is_malformed() {
    let plane = plane(Arc::new(|| {
        panic!("a malformed request reached the skills")
    }));
    for operation in OPERATIONS {
        let with = |name: &str, value: Value| {
            let mut body = body_of(operation);
            body[name] = value;
            body.to_string()
        };
        for body in [
            with("path", json!("/home/someone/.agents/skills")),
            with("home", json!("/home/someone")),
            with("client", json!("other")),
            with("client", json!("../codex")),
            json!([body_of(operation)]).to_string(),
            "{}".to_owned(),
            String::new(),
        ] {
            let (status, reply) =
                answer(&plane, post(&address(operation), cookie(), body.clone())).await;
            assert_eq!(
                (status, reply["error"]["code"].as_str()),
                (400, Some("admin_malformed_request")),
                "{operation}: {body}"
            );
        }
    }
}

#[tokio::test]
async fn a_refusal_of_the_operation_keeps_its_code_message_and_retry() {
    let desk = Desk::new();
    let plane = desk.plane();
    let body = json!({"client": "codex", "shared": false, "name": "airk-nothing"});
    let (status, reply) = call(&plane, local::SKILLS_COMPARE_OPERATION, &body).await;
    let native = PersonalSkills::of_release(
        Profile::private(desk.root.path().join("home")),
        desk.root.path().join("state"),
    )
    .compare(&serde_json::from_value(body).unwrap())
    .unwrap_err();
    assert_eq!(native.code, "skill_name_unknown");
    assert_eq!(status, 409);
    assert_eq!(
        reply,
        json!({
            "schema": "airk-admin/1",
            "ok": false,
            "error": {
                "code": "skill_name_unknown",
                "class": "refused",
                "retryable": false,
                "native": native
            }
        })
    );
}

#[tokio::test]
async fn an_approval_of_something_else_changes_nothing() {
    let desk = Desk::new();
    let plane = desk.plane();
    let mut change = approved(&plane, "install").await;
    change["selection"] = json!({"kind": "all"});
    let (status, reply) = call(&plane, local::SKILLS_APPLY_OPERATION, &change).await;
    assert_eq!(status, 409, "{reply}");
    assert!(!desk.folder().exists());
}

#[tokio::test]
async fn an_error_after_staging_uses_the_unknown_outcome_reply() {
    let desk = Desk::new();
    let install = approved(&desk.plane(), "install").await;
    let home = desk.root.path().join("home");
    let plane = AdminPlane::with_sources(
        Arc::new(|_| Box::pin(async { panic!("a skill call reached a control operation") })),
        Incarnation::from_bytes([9; 16]),
        Arc::new(move || {
            let staged = std::fs::read_dir(&home).unwrap().any(|entry| {
                entry
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".airk-skills-")
            });
            system_clock() + if staged { 7_200_000 } else { 0 }
        }),
        system_random(),
    )
    .with_browser_skills(desk.source(|| {}))
    .with_read_parent(parent());
    let (status, reply) = call(&plane, local::SKILLS_APPLY_OPERATION, &install).await;
    assert_eq!(status, 503, "{reply}");
    assert_eq!(reply["error"]["code"], "service_request_outcome_unknown");
    assert_eq!(reply["error"]["retryable"], false);
    assert!(!desk.folder().exists());
}
/// The skills with a plane that can sign its own browser out.
fn signing_out(desk: &Desk, when: impl Fn() -> bool + Send + Sync + 'static) -> AdminPlane {
    let slot: Arc<OnceLock<AdminPlane>> = Arc::default();
    let own = slot.clone();
    let source = desk.source(move || {
        if when() {
            let plane = own.get().unwrap().clone();
            tokio::runtime::Handle::current().block_on(plane.sign_out_for_test());
        }
    });
    let plane = plane(source);
    assert!(slot.set(plane.clone()).is_ok());
    plane
}

#[tokio::test]
async fn a_sign_out_before_the_first_change_changes_nothing() {
    let desk = Desk::new();
    let install = approved(&desk.plane(), "install").await;
    let plane = signing_out(&desk, || true);
    let (_, reply) = call(&plane, local::SKILLS_APPLY_OPERATION, &install).await;
    assert_ne!(reply["result"]["complete"], true, "{reply}");
    assert!(!desk.folder().exists(), "{reply}");
}

/// The clock is looked at directly before each skill, when the session is
/// checked. It ends the session once the first skill is there.
#[tokio::test]
async fn a_sign_out_between_two_skills_finishes_one_and_leaves_the_rest() {
    let desk = Desk::new();
    let install = approved(&desk.plane(), "install").await;
    let slot: Arc<OnceLock<AdminPlane>> = Arc::default();
    let (own, folder) = (slot.clone(), desk.folder());
    let plane = AdminPlane::with_sources(
        Arc::new(|_| Box::pin(async { panic!("a skill call reached a control operation") })),
        Incarnation::from_bytes([9; 16]),
        Arc::new(move || {
            if let Some(plane) = own.get()
                && TWO.iter().any(|name| folder.join(name).exists())
            {
                plane.sign_out_now_for_test();
            }
            system_clock()
        }),
        system_random(),
    )
    .with_browser_skills(desk.source(|| {}))
    .with_read_parent(parent());
    assert!(slot.set(plane.clone()).is_ok());
    let (status, reply) = call(&plane, local::SKILLS_APPLY_OPERATION, &install).await;
    // The account of what happened reaches the page that asked for it.
    assert_eq!(status, 200, "{reply}");
    let result = &reply["result"];
    assert_eq!(result["complete"], false);
    assert_eq!(result["counts"]["installed"], 1);
    assert_eq!(result["counts"]["pending"], 1);
    let there = TWO.map(|name| desk.skill(name).exists());
    assert_eq!(there.iter().filter(|there| **there).count(), 1);
    for row in result["results"].as_array().unwrap() {
        let at = desk.skill(row["skill"]["name"].as_str().unwrap());
        assert_eq!(row["outcome"] == "installed", at.exists(), "{row}");
    }
}

#[tokio::test]
async fn a_read_that_outlives_its_session_says_nothing() {
    let desk = Desk::new();
    let install = approved(&desk.plane(), "install").await;
    call(&desk.plane(), local::SKILLS_APPLY_OPERATION, &install).await;
    for operation in OPERATIONS {
        if operation == local::SKILLS_APPLY_OPERATION {
            continue;
        }
        let plane = signing_out(&desk, || true);
        let (status, reply) = call(&plane, operation, &body_of(operation)).await;
        assert_eq!(
            (status, reply["error"]["code"].as_str()),
            (401, Some("admin_session_invalid")),
            "{operation}"
        );
        assert!(!reply.to_string().contains(TWO[0]), "{reply}");
    }
    // A reply that waits in the socket is replaced as a whole.
    let plane = desk.plane();
    let reply = plane
        .handle(
            post(
                &address("skills.list"),
                cookie(),
                body_of("skills.list").to_string(),
            ),
            Some(ConnectionPeer::proven(PeerProof::SameUser)),
            PORT,
            false,
        )
        .await;
    let delivery = reply.extensions().get::<ReplyDelivery>().unwrap();
    assert!((delivery.holds)().await);
    plane.sign_out_for_test().await;
    assert!(!(delivery.holds)().await);
    assert!(delivery.withheld.starts_with(b"HTTP/1.1 401 "));
}

/// The browser closes the request during the change. The change ends as it
/// should, and the next list says so. A repeat of the request changes nothing.
#[test]
fn a_lost_reply_is_answered_by_a_new_list() {
    let desk = Desk::new();
    let runtime = || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    };
    let (begun, seen) = std::sync::mpsc::channel();
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let (begun, wait) = (Mutex::new(begun), Mutex::new(wait));
    let first = runtime();
    let install = first.block_on(approved(&desk.plane(), "install"));
    first.block_on(async {
        let plane = plane(desk.source(move || {
            begun.lock().unwrap().send(()).unwrap();
            wait.lock().unwrap().recv().unwrap();
        }));
        let change = install.clone();
        let asked =
            tokio::spawn(async move { call(&plane, local::SKILLS_APPLY_OPERATION, &change).await });
        tokio::task::spawn_blocking(move || seen.recv_timeout(Duration::from_secs(20)))
            .await
            .unwrap()
            .unwrap();
        asked.abort();
        assert!(asked.await.unwrap_err().is_cancelled());
        assert!(!desk.folder().exists());
        go.send(()).unwrap();
    });
    // Ends when the work of the closed request has ended.
    drop(first);

    runtime().block_on(async {
        let plane = desk.plane();
        let (_, list) = call(
            &plane,
            local::SKILLS_LIST_OPERATION,
            &body_of("skills.list"),
        )
        .await;
        for name in TWO {
            assert_eq!(state_of(&list, name), "current");
        }
        let (status, again) = call(&plane, local::SKILLS_APPLY_OPERATION, &install).await;
        assert_eq!(status, 200);
        assert_eq!(again["result"]["counts"]["unchanged"], 2);
        assert_eq!(again["result"]["counts"]["installed"], 0);
    });
}

#[tokio::test]
async fn a_plane_without_a_profile_serves_no_skills() {
    let plane = AdminPlane::new(
        Arc::new(|_| Box::pin(async { panic!("a skill call reached a control operation") })),
        Incarnation::from_bytes([9; 16]),
    )
    .with_read_parent(parent());
    for operation in OPERATIONS {
        let (status, reply) = call(&plane, operation, &body_of(operation)).await;
        assert_ne!(status, 200);
        assert_eq!(reply["error"]["code"], "not_yet_served", "{operation}");
    }
}
