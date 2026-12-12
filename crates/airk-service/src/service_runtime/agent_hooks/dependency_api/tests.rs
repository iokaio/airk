// SPDX-License-Identifier: Apache-2.0
use super::super::budget::StopToken;
use super::*;
use airk_core::{
    Citation, DocumentLocation,
    agent_assist::{hook::line_sha256, settings::AssistSettings},
};
use std::{fs, sync::atomic::AtomicBool};

const TARGET: &str = "apps/reader/src/handler.rs";
const CONTROL: &str = "apps/dumper/src/main.rs";
const ROOT: &str = r#"[workspace]
members = ["apps/*"]
exclude = ["apps/outside"]

[workspace.package]
version = "0.4.0"

[workspace.dependencies]
wire = { package = "edge-client", version = "0.12", features = ["json", "tls"], default-features = false }
"#;
const MEMBER: &str = r#"[package]
name = "reader"
version.workspace = true

[dependencies]
wire = { workspace = true, features = ["minimal"] }
"#;
const OTHER: &str = r#"[package]
name = "dumper"
version.workspace = true

[dependencies]
wire = { workspace = true, features = ["blocking"] }
"#;
const SOURCE: &str = r#"fn receive(request: wire::Request) {
    let mut response = request.prepare().send().await;
    response.chunk();
    wire::Response::bounded(&mut response, "PRIVATE_API_CANARY");
}
"#;
const LOCK: &str = r#"version = 4

[[package]]
name = "reader"
version = "0.4.0"
dependencies = ["edge-client 0.12.28"]

[[package]]
name = "dumper"
version = "0.4.0"
dependencies = ["edge-client 0.12.28"]

[[package]]
name = "edge-client"
version = "0.12.28"
source = "registry+https://PRIVATE_LOCK_CANARY.invalid/index"

[[package]]
name = "edge-client"
version = "0.12.31"
source = "registry+https://PRIVATE_LOCK_CANARY.invalid/index"

[[package]]
name = "edge-client"
version = "0.13.4"
source = "registry+https://PRIVATE_LOCK_CANARY.invalid/index"
"#;

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn tree(root: &Path) {
    put(root, "Cargo.toml", ROOT);
    put(root, "apps/reader/Cargo.toml", MEMBER);
    put(root, "apps/dumper/Cargo.toml", OTHER);
    put(root, "Cargo.lock", LOCK);
    put(root, TARGET, SOURCE);
    put(root, CONTROL, SOURCE);
}

fn observed(path: &str, source: &str, line: u32) -> Observation {
    let text = source.lines().nth(line as usize - 1).unwrap();
    Observation {
        path: path.into(),
        first_line: Some(line),
        last_line: Some(line),
        line_sha256: vec![line_sha256(text)],
    }
}

fn hit(path: &str, text: &str) -> Hit {
    let end = text.lines().count();
    Hit {
        citation: Citation {
            path: path.into(),
            content_hash: "bounded-retrieval-evidence".into(),
            start_line: 1,
            end_line: end,
            location: DocumentLocation::Lines { start: 1, end },
        },
        text: text.into(),
        truncated: false,
    }
}

fn request() -> Request<'static> {
    Request {
        selector: "wire",
        package: Some("reader"),
        file: None,
    }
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

fn resolve(root: &Path, request: &Request<'_>, path: &str, records: &[Hit]) -> Option<String> {
    prepare(
        root,
        &[observed(path, SOURCE, 3)],
        request,
        &[],
        records,
        &scan(&AtomicBool::new(false)),
        wording(),
    )
    .map(VerifiedFact::into_text)
}

#[test]
fn inherited_alias_and_exact_lock_edge_bind_the_consuming_target() {
    let dir = airk_host::test_support::tempdir().unwrap();
    tree(dir.path());
    let fact = resolve(
        dir.path(),
        &request(),
        TARGET,
        &[hit("apps/dumper/Cargo.toml", OTHER)],
    )
    .unwrap();
    for want in [
        "Consumer reader: apps/reader/Cargo.toml:6 declares wire for package edge-client (requirement 0.12).",
        "Inherited entry: Cargo.toml:9.",
        "Resolved version 0.12.28: Cargo.lock:15.",
        "Declared features [json, minimal, tls], default-features off.",
        "Other locked version 0.12.31: Cargo.lock:20.",
        "Other locked version 0.13.4: Cargo.lock:25.",
        "Related receiver call apps/reader/src/handler.rs:3: chunk.",
        "In-crate use apps/reader/src/handler.rs:4: bounded.",
    ] {
        assert!(fact.contains(want), "{want}\n{fact}");
    }
    for canary in [
        "PRIVATE_API_CANARY",
        "PRIVATE_LOCK_CANARY",
        "registry+",
        "&mut response",
    ] {
        assert!(!fact.contains(canary), "{fact}");
    }
}

#[test]
fn another_members_locked_version_is_reported_without_its_rust_uses() {
    let dir = airk_host::test_support::tempdir().unwrap();
    tree(dir.path());
    let alternate = OTHER.replace(
        "workspace = true, features = [\"blocking\"]",
        "package = \"edge-client\", version = \"0.13\", features = [\"json\", \"minimal\", \"tls\"], default-features = false",
    );
    let lock = LOCK.replace(
        "name = \"dumper\"\nversion = \"0.4.0\"\ndependencies = [\"edge-client 0.12.28\"]",
        "name = \"dumper\"\nversion = \"0.4.0\"\ndependencies = [\"edge-client 0.13.4\"]",
    );
    put(dir.path(), "Cargo.lock", &lock);
    put(dir.path(), "Cargo.toml", &format!("{ROOT}\n{MEMBER}"));
    put(dir.path(), "src/handler.rs", SOURCE);
    put(dir.path(), "apps/dumper/Cargo.toml", &alternate);
    let sibling = hit("apps/dumper/Cargo.toml", &alternate);
    let wrong_site = hit(CONTROL, "fn x() { wire::Response::unrelated(); }");
    let fact = prepare(
        dir.path(),
        &[observed("src/handler.rs", SOURCE, 3)],
        &request(),
        &[wrong_site],
        std::slice::from_ref(&sibling),
        &scan(&AtomicBool::new(false)),
        wording(),
    )
    .unwrap()
    .into_text();
    assert!(
        fact.contains("Another member dumper uses 0.13.4 with features [json, minimal, tls]"),
        "{fact}"
    );
    assert!(!fact.contains("unrelated"), "{fact}");
    put(dir.path(), "apps/dumper/Cargo.toml", OTHER);
    let stale = resolve(dir.path(), &request(), "src/handler.rs", &[sibling]).unwrap();
    assert!(!stale.contains("Another member"), "{stale}");
}

#[test]
fn a_different_target_read_does_not_supply_its_api_to_the_consumer() {
    let dir = airk_host::test_support::tempdir().unwrap();
    tree(dir.path());
    assert!(resolve(dir.path(), &request(), CONTROL, &[]).is_none());

    let outside = hit("apps/outside/Cargo.toml", OTHER);
    let separate = hit("clients/dumper/Cargo.toml", OTHER);
    let fact = resolve(dir.path(), &request(), TARGET, &[outside, separate]).unwrap();
    assert!(!fact.contains("Another member"), "{fact}");
}

#[test]
fn stale_or_ambiguous_edges_leave_the_ordinary_hook_available() {
    let dir = airk_host::test_support::tempdir().unwrap();
    tree(dir.path());
    let mut stale = observed(TARGET, SOURCE, 3);
    stale.line_sha256[0] = line_sha256("mutated read");
    assert!(
        prepare(
            dir.path(),
            &[stale],
            &request(),
            &[],
            &[],
            &scan(&AtomicBool::new(false)),
            wording()
        )
        .is_none()
    );
    for bad_lock in [
        LOCK.replace("edge-client 0.12.28", "edge-client"),
        LOCK.replace("edge-client 0.12.28", "edge-client 0.13.4"),
    ] {
        put(dir.path(), "Cargo.lock", &bad_lock);
        assert!(resolve(dir.path(), &request(), TARGET, &[]).is_none());
    }
    put(dir.path(), "Cargo.lock", LOCK);
    put(
        dir.path(),
        "apps/reader/Cargo.toml",
        &format!("{MEMBER}\n[target.'cfg(windows)'.dependencies]\nwire = \"0.12\"\n"),
    );
    assert!(resolve(dir.path(), &request(), TARGET, &[]).is_none());
}

#[test]
fn disabled_and_over_bound_inputs_are_silent() {
    let dir = airk_host::test_support::tempdir().unwrap();
    tree(dir.path());
    let obs = [observed(TARGET, SOURCE, 3)];
    assert!(!eligible(
        AssistSettings::default().fact_dependency_targets,
        &obs
    ));
    assert!(eligible(true, &obs));
    put(
        dir.path(),
        "Cargo.lock",
        &format!("{LOCK}\n#{}\n", "x".repeat(MAX_LOCK_BYTES)),
    );
    assert!(resolve(dir.path(), &request(), TARGET, &[]).is_none());
    put(dir.path(), "Cargo.lock", LOCK);
    put(
        dir.path(),
        "Cargo.toml",
        &format!("{ROOT}\n#{}\n", "x".repeat(MAX_MANIFEST_BYTES)),
    );
    assert!(resolve(dir.path(), &request(), TARGET, &[]).is_none());
}

#[test]
fn typed_receivers_can_bind_an_unqualified_method_and_unrelated_calls_cannot() {
    let dir = airk_host::test_support::tempdir().unwrap();
    tree(dir.path());
    let request = Request {
        selector: "changed",
        package: Some("reader"),
        file: None,
    };
    let typed = "fn invoke(value: &mut wire::Client) {\n    value.changed();\n}\n";
    put(dir.path(), TARGET, typed);
    let fact = prepare(
        dir.path(),
        &[observed(TARGET, typed, 2)],
        &request,
        &[],
        &[],
        &scan(&AtomicBool::new(false)),
        wording(),
    )
    .unwrap()
    .into_text();
    assert!(fact.contains("In-crate use apps/reader/src/handler.rs:2: changed."));
    let unrelated = "fn invoke(value: &mut String) {\n    value.changed();\n}\n";
    put(dir.path(), TARGET, unrelated);
    assert!(
        prepare(
            dir.path(),
            &[observed(TARGET, unrelated, 2)],
            &request,
            &[],
            &[],
            &scan(&AtomicBool::new(false)),
            wording()
        )
        .is_none()
    );
}

#[test]
fn local_imports_can_shadow_the_dependency_in_both_request_modes() {
    let dir = airk_host::test_support::tempdir().unwrap();
    tree(dir.path());
    for import in [
        "use crate::wire;",
        "use crate::{wire, tasks};",
        "use super::wire;",
        "use crate::local::*;",
    ] {
        let source = format!("{import}\nfn body() {{ wire::Response::bounded(); }}\n");
        put(dir.path(), TARGET, &source);
        for selector in ["wire", "bounded"] {
            let request = Request {
                selector,
                package: Some("reader"),
                file: Some("handler.rs"),
            };
            assert!(
                prepare(
                    dir.path(),
                    &[observed(TARGET, &source, 2)],
                    &request,
                    &[],
                    &[],
                    &scan(&AtomicBool::new(false)),
                    wording()
                )
                .is_none()
            );
        }
    }
}

#[test]
fn c4_liveness_cfg_dead_use_is_silent() {
    let source = "#[cfg(any())]\nfn receive() {\n    wire::Response::bounded();\n}\n";
    assert!(c4_liveness_fact(source, 3, "wire").is_none());
}

#[test]
fn c4_liveness_cfg_macro_use_is_silent() {
    let source =
        "fn receive() {\n    if cfg!(any()) {\n        wire::Response::bounded();\n    }\n}\n";
    assert!(c4_liveness_fact(source, 3, "wire").is_none());
}

#[test]
fn c4_liveness_raw_module_shadow_refuses_dependency_binding() {
    let source = "mod r#wire {\n    pub struct Response;\n    impl Response { pub fn bounded() {} }\n}\nfn receive() {\n    wire::Response::bounded();\n}\n";
    assert!(c4_liveness_fact(source, 6, "wire").is_none());
}

#[test]
fn c4_liveness_destructured_receiver_refuses_dependency_binding() {
    let source = "fn receive(response: wire::Response) {\n    let (response,) = (LocalShim,);\n    response.chunk();\n}\n";
    assert!(c4_liveness_fact(source, 3, "chunk").is_none());
}

#[test]
fn c4_liveness_for_loop_rebind_refuses_dependency_binding() {
    let source = "fn receive(response: wire::Response, shims: &[LocalShim]) {\n    for response in shims {\n        response.chunk();\n    }\n}\n";
    assert!(c4_liveness_fact(source, 3, "chunk").is_none());
}

#[test]
fn c4_liveness_match_arm_rebind_refuses_dependency_binding() {
    let source = "fn receive(response: wire::Response, shim: LocalShim) {\n    match shim {\n        response => response.chunk(),\n    }\n}\n";
    assert!(c4_liveness_fact(source, 3, "chunk").is_none());
}

#[test]
fn c4_liveness_pattern_and_parameter_shadows_refuse_dependency_binding() {
    for body in [
        "match Some(LocalShim) { Some(response) => response.chunk(), None => {} }",
        "match target { &mut response => response.chunk() }",
        "for (response,) in [(LocalShim,)] { response.chunk(); }",
        "apply(|response: LocalShim| response.chunk());",
        "fn inner<T>(response: LocalShim) { response.chunk(); }",
        "fn inner((response,): (LocalShim,)) { response.chunk(); }",
    ] {
        let source = format!("fn receive(response: wire::Response) {{\n    {body}\n}}\n");
        assert!(c4_liveness_fact(&source, 2, "chunk").is_none(), "{body}");
    }
}

#[test]
fn c4_liveness_rebound_receiver_cannot_prove_a_derived_receiver() {
    let source = "fn receive(response: wire::Response) {\n    for response in [LocalShim] {\n        let result = response.chunk();\n        result.send();\n    }\n}\n";
    assert!(c4_liveness_fact(source, 4, "send").is_none());
}

#[test]
fn c4_liveness_self_rooted_import_can_rebind_the_dependency() {
    let source = "use wire::fake::{wire};\nfn receive() { wire::Response::bounded(); }\n";
    assert!(c4_liveness_fact(source, 2, "wire").is_none());
}

#[test]
fn c4_liveness_reassigned_receiver_refuses_dependency_binding() {
    for assignment in ["response = LocalShim;", "(response,) = (LocalShim,);"] {
        let source = format!(
            "fn receive(mut response: wire::Response) {{\n    {assignment}\n    response.chunk();\n}}\n"
        );
        assert!(
            c4_liveness_fact(&source, 3, "chunk").is_none(),
            "{assignment}"
        );
    }
}

#[test]
fn c4_liveness_generic_parameter_refuses_dependency_binding() {
    let source = "fn receive<wire: Trait>() {\n    wire::Response::bounded();\n}\n";
    assert!(c4_liveness_fact(source, 2, "wire").is_none());
}

#[test]
fn c4_liveness_live_use_still_supplies_the_consumer() {
    let source = "fn receive() {\n    wire::Response::bounded();\n}\n";
    let fact = c4_liveness_fact(source, 2, "wire").unwrap();
    assert!(fact.contains("In-crate use apps/reader/src/handler.rs:2: bounded."));
}

fn c4_liveness_fact(source: &str, at: u32, selector: &str) -> Option<String> {
    let dir = airk_host::test_support::tempdir().unwrap();
    tree(dir.path());
    put(dir.path(), TARGET, source);
    let request = Request {
        selector,
        package: Some("reader"),
        file: Some("handler.rs"),
    };
    prepare(
        dir.path(),
        &[observed(TARGET, source, at)],
        &request,
        &[],
        &[],
        &scan(&AtomicBool::new(false)),
        wording(),
    )
    .map(VerifiedFact::into_text)
}

#[test]
fn a_hidden_gap_never_joins_one_use_site() {
    let cancel = AtomicBool::new(false);
    let sites = |source: &str| {
        let scan = scan(&cancel);
        let tokens = syntax::lex_live(source, &scan).unwrap();
        rust_uses::uses(source, &tokens, "wire", &scan)
            .unwrap()
            .len()
    };
    assert_eq!(sites("fn f() {\n    wire::Response::bounded(1);\n}\n"), 1);
    assert_eq!(
        sites("fn f() {\n    wire::Response\n        ::bounded(1);\n}\n"),
        1
    );
    for split in [
        "fn f() {\n    wire::/* gap */Response::bounded(1);\n}\n",
        "fn f() {\n    wire::Response::bounded/* gap */(1);\n}\n",
        "fn f(r: wire::Request) {\n    r/* gap */.send();\n}\n",
        "fn f(r: wire::/* gap */Request) {\n    r.send();\n}\n",
    ] {
        assert_eq!(sites(split), 0, "{split}");
    }
}

#[test]
fn c4_keeps_its_hook_future_out_of_the_shared_stack_frame() {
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
