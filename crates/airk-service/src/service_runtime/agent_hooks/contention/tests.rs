// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service_runtime::agent_hooks::budget::StopToken;
use airk_core::agent_assist::hook::line_sha256;
use std::sync::atomic::AtomicBool;

const WRITER: &str = "engine/src/quota.rs";
const OTHER: &str = "engine/src/pricing.rs";
const TEST: &str = "engine/tests/storage.rs";

const TARGET: &str = r##"
impl QuotaStore {
    async fn allocate(&self, org: &str, plan: &str, requested: i64) -> Result<()> {
        self.place(org, plan, requested).await
    }

    async fn place(&self, org: &str, plan: &str, requested: i64) -> Result<()> {
        let mut tx = self.db.begin().await?;
        sqlx::query(r#"INSERT INTO credit_reservations (org_id, plan, amount, state)
            SELECT $1, $2, $3, 'PRIVATE_SQL_CANARY'
            WHERE (SELECT COALESCE(SUM(amount),0) FROM credit_reservations
                WHERE org_id = $1 AND plan = $2 AND day = (now() AT TIME ZONE 'utc')::date) + $3 <= $4"#)
            .bind(org).bind(plan).bind(requested).bind(100).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
}
"##;

const SIBLING: &str = r#"
impl QuotaStore {
    async fn adjust(&self, org: &str, id: &str, amount: i64) -> Result<()> {
        let mut txn = self.db.begin().await?;
        let scope = sqlx::query("SELECT plan FROM credit_reservations WHERE org_id = $1 AND row_id = $2")
            .bind(org).bind(id).fetch_one(&mut *txn).await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1 || '/' || $2, 0))")
            .bind(org).bind(scope.get::<String, _>("plan")).execute(&mut *txn).await?;
        sqlx::query("SELECT amount FROM credit_reservations WHERE org_id = $1 AND row_id = $2 FOR UPDATE")
            .bind(org).bind(id).fetch_one(&mut *txn).await?;
        sqlx::query("UPDATE credit_reservations SET amount = $3 WHERE org_id = $1 AND row_id = $2")
            .bind(org).bind(id).bind(amount).execute(&mut *txn).await?;
        txn.commit().await?;
        Ok(())
    }
}
"#;

const DIFFERENT: &str = r#"
impl PricingStore {
    async fn add_price(&self, org: &str, amount: i64) -> Result<()> {
        let mut tx = self.db.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 14))")
            .bind(org).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO quoted_prices (org_id, amount) VALUES ($1, $2)")
            .bind(org).bind(amount).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
}
"#;

const WITNESS: &str = r#"
#[tokio::test]
async fn persisted_quota_is_bounded_after_concurrent_allocation() {
    let mut tasks = Vec::new();
    for i in 0..10 {
        let store = store.clone();
        tasks.push(tokio::spawn(async move {
            store.allocate("PRIVATE_TEST_CANARY", "basic", 20).await
        }));
    }
    for task in tasks {
        task.await.unwrap().unwrap();
    }
    let persisted = store.total().await.unwrap();
    assert_eq!(persisted, 100);
}
"#;

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn observed(path: &str, text: &str, needle: &str) -> Observation {
    let (index, text) = text
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains(needle))
        .unwrap();
    let line = (index + 1) as u32;
    Observation {
        path: path.into(),
        first_line: Some(line),
        last_line: Some(line),
        line_sha256: vec![line_sha256(text)],
    }
}

fn scan(cancel: &AtomicBool) -> ScanBudget<'_> {
    ScanBudget::new(StopToken::new(cancel, None), SCAN_LIMITS)
}

fn resolve_at(
    root: &Path,
    writer: &str,
    text: &str,
    statement: &str,
    paths: &[&str],
) -> Option<String> {
    put(root, "engine/Cargo.toml", "[package]\nname = \"engine\"\n");
    put(root, writer, text);
    let cancel = AtomicBool::new(false);
    let scan = scan(&cancel);
    let candidate = prepare(root, &[observed(writer, text, statement)], &scan)?;
    finish(
        root,
        &candidate,
        &paths
            .iter()
            .map(|path| (*path).to_owned())
            .collect::<Vec<_>>(),
        &scan,
        CitationStyle::Plain,
        4096,
    )
    .map(VerifiedFact::into_text)
}

fn resolve(root: &Path, text: &str, statement: &str, paths: &[&str]) -> Option<String> {
    resolve_at(root, WRITER, text, statement, paths)
}

#[test]
fn contention_matches_the_scope_lock_and_witness_with_a_different_key_warning() {
    let tree = airk_host::test_support::tempdir().unwrap();
    put(tree.path(), OTHER, DIFFERENT);
    put(tree.path(), TEST, WITNESS);
    let text = format!("{TARGET}{SIBLING}");
    let result = resolve(
        tree.path(),
        &text,
        "INSERT INTO credit_reservations",
        &[TEST, OTHER],
    )
    .unwrap();
    assert!(result.contains("Writer `place` at engine/src/quota.rs:7 writes `credit_reservations` on key `org_id, plan`."));
    assert!(!result.contains("shows no matching"));
    assert!(result.contains("Same-key sibling `adjust`"));
    assert!(result.contains("Advisory seed: 0."));
    assert!(result.contains("Contention test declaration `persisted_quota_is_bounded_after_concurrent_allocation` at engine/tests/storage.rs:3."));
    assert!(
        result.contains("lock at engine/src/pricing.rs:5 keys on `org_id`, not this writer's key")
    );
    assert!(!result.contains("PRIVATE_SQL_CANARY"));
    assert!(!result.contains("PRIVATE_TEST_CANARY"));
    assert!(!result.contains("hashtextextended"));
}

#[test]
fn contention_different_table_key_owner_or_conflicting_seed_gives_no_advice() {
    let tree = airk_host::test_support::tempdir().unwrap();
    put(tree.path(), OTHER, DIFFERENT);
    put(tree.path(), TEST, WITNESS);
    let broad = SIBLING.replace("$1 || '/' || $2, 0", "$1, 0").replace(
        ".bind(org).bind(scope.get::<String, _>(\"plan\"))",
        ".bind(org)",
    );
    let wider = SIBLING
        .replace("$1 || '/' || $2, 0", "$1 || '/' || $2 || '/' || $3, 0")
        .replace(
            ".bind(scope.get::<String, _>(\"plan\"))",
            ".bind(scope.get::<String, _>(\"plan\")).bind(id)",
        );
    let different_owner = SIBLING.replace("self.db.begin", "self.another.begin");
    let conflicting_seed = SIBLING
        .replace("fn adjust(", "fn revise(")
        .replace("$2, 0", "$2, 4");
    for additional in [
        String::new(),
        broad,
        wider,
        different_owner,
        format!("{SIBLING}{conflicting_seed}"),
    ] {
        let text = format!("{TARGET}{additional}");
        assert!(
            resolve(
                tree.path(),
                &text,
                "INSERT INTO credit_reservations",
                &[TEST, OTHER]
            )
            .is_none()
        );
    }
}

#[test]
fn contention_a_writer_already_using_a_same_column_lock_is_silent() {
    let tree = airk_host::test_support::tempdir().unwrap();
    put(tree.path(), TEST, WITNESS);
    let locked = TARGET.replace(
        "let mut tx = self.db.begin().await?;",
        "let mut tx = self.db.begin().await?;
        sqlx::query(\"SELECT pg_advisory_xact_lock(hashtextextended($1 || '/' || $2, 19))\")
            .bind(org).bind(plan).execute(&mut *tx).await?;",
    );
    let text = format!("{locked}{SIBLING}");
    assert!(
        resolve(
            tree.path(),
            &text,
            "INSERT INTO credit_reservations",
            &[TEST]
        )
        .is_none()
    );
}

#[test]
fn contention_checkout_movement_ambiguity_or_missing_witness_falls_open() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let text = format!("{TARGET}{SIBLING}");
    assert!(resolve(tree.path(), &text, "INSERT INTO credit_reservations", &[]).is_none());
    put(
        tree.path(),
        TEST,
        &WITNESS.replace("tokio::spawn", "sequential"),
    );
    assert!(
        resolve(
            tree.path(),
            &text,
            "INSERT INTO credit_reservations",
            &[TEST]
        )
        .is_none()
    );
    put(
        tree.path(),
        TEST,
        &WITNESS.replace("assert_eq!(persisted, 100)", "assert_eq!(other_value, 100)"),
    );
    assert!(
        resolve(
            tree.path(),
            &text,
            "INSERT INTO credit_reservations",
            &[TEST]
        )
        .is_none()
    );
    let external_transaction = format!(
        "{}{SIBLING}",
        TARGET.replace("let mut tx = self.db.begin().await?;", "")
    );
    assert!(
        resolve(
            tree.path(),
            &external_transaction,
            "INSERT INTO credit_reservations",
            &[TEST]
        )
        .is_none()
    );
    let ambiguous = format!(
        "{}\n{SIBLING}",
        TARGET.replace(
            "WHERE org_id = $1 AND plan = $2",
            "WHERE org_id = $1 OR plan = $2"
        )
    );
    put(tree.path(), TEST, WITNESS);
    assert!(
        resolve(
            tree.path(),
            &ambiguous,
            "INSERT INTO credit_reservations",
            &[TEST]
        )
        .is_none()
    );
    put(tree.path(), WRITER, &text);
    let cancel = AtomicBool::new(false);
    let obs = [observed(WRITER, &text, "INSERT INTO credit_reservations")];
    let scan = scan(&cancel);
    let candidate = prepare(tree.path(), &obs, &scan).unwrap();
    put(
        tree.path(),
        WRITER,
        &text.replace("'PRIVATE_SQL_CANARY'", "'different'"),
    );
    assert!(
        finish(
            tree.path(),
            &candidate,
            &[TEST.into()],
            &scan,
            CitationStyle::Plain,
            4096
        )
        .is_none()
    );
    assert!(!generated::ends_event(&Ok(HookReply::nothing(
        HookReason::NothingToAdd
    ))));
}

#[test]
fn contention_switch_and_file_bounds_refuse_ineligible_reads() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let obs = [observed(WRITER, TARGET, "INSERT INTO credit_reservations")];
    assert!(!eligible(&AssistSettings::default(), &obs));
    let enabled = AssistSettings {
        fact_contention_siblings: true,
        ..Default::default()
    };
    assert!(eligible(&enabled, &obs));
    let big = format!("{TARGET}\n//{}\n{SIBLING}", "x".repeat(128 * 1024));
    assert!(
        resolve(
            tree.path(),
            &big,
            "INSERT INTO credit_reservations",
            &[TEST]
        )
        .is_none()
    );
    for i in 0..5 {
        put(
            tree.path(),
            &format!("engine/tests/other{i}.rs"),
            "fn helper() {}\n",
        );
    }
    put(tree.path(), TEST, WITNESS);
    let text = format!("{TARGET}{SIBLING}");
    let six = [
        "engine/tests/other0.rs",
        "engine/tests/other1.rs",
        "engine/tests/other2.rs",
        "engine/tests/other3.rs",
        "engine/tests/other4.rs",
        TEST,
    ];
    assert!(resolve(tree.path(), &text, "INSERT INTO credit_reservations", &six).is_none());
}

#[test]
fn contention_finds_join_sets_and_join_all_with_asserted_results() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let writer = format!("{TARGET}{SIBLING}");
    for witness in [
        r#"#[tokio::test]
        async fn join_set_persists() {
            let mut jobs = JoinSet::new();
            for i in 0..10 {
                jobs.spawn(async move { store.allocate("private_org", "base", 4).await });
            }
            let mut committed = 0;
            while let Some(result) = jobs.join_next().await {
                if result.unwrap().is_ok() { committed += 1; }
            }
            assert_eq!(committed, 5);
        }"#,
        r#"#[tokio::test]
        async fn joined_all_persists() {
            let committed = join_all((0..10).map(|_| store.allocate("private_org", "base", 4))).await;
            assert_eq!(committed.len(), 10);
        }"#,
    ] {
        put(tree.path(), TEST, witness);
        assert!(
            resolve(
                tree.path(),
                &writer,
                "INSERT INTO credit_reservations",
                &[TEST]
            )
            .is_some()
        );
    }
}

#[test]
fn contention_matches_row_lock_fence_serializable_and_conflict_boundaries() {
    let tree = airk_host::test_support::tempdir().unwrap();
    put(tree.path(), TEST, WITNESS);
    let writer = r#"impl Counter {
        async fn allocate(&self, id: &str) -> Result<()> {
            let mut tx = self.db.begin().await?;
            sqlx::query("UPDATE counters SET amount = 4 WHERE id = $1")
                .bind(id).execute(&mut *tx).await?;
            tx.commit().await?;
            Ok(())
        }
    }"#;
    let sibling = r#"impl Counter {
        async fn change(&self, id: &str) -> Result<()> {
            let mut tx = self.db.begin().await?;
            {before}
            sqlx::query("UPDATE counters SET amount = 3 WHERE id = $1{fence}")
                .bind(id){bind}.execute(&mut *tx).await?;
            tx.commit().await?;
            Ok(())
        }
    }"#;
    for (prefix, fence, bind, expected) in [
        (
            r#"sqlx::query("SELECT amount FROM counters WHERE id = $1 FOR UPDATE").bind(id).fetch_one(&mut *tx).await?;"#,
            "",
            "",
            "SELECT FOR UPDATE",
        ),
        (
            "",
            " AND generation = $2",
            ".bind(1)",
            "generation or version fence",
        ),
        (
            r#"sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE").execute(&mut *tx).await?;"#,
            "",
            "",
            "SERIALIZABLE isolation",
        ),
    ] {
        let sibling = sibling
            .replace("{before}", prefix)
            .replace("{fence}", fence)
            .replace("{bind}", bind);
        let text = format!("{writer}\n{sibling}");
        let result = resolve(
            tree.path(),
            &text,
            "UPDATE counters SET amount = 4",
            &[TEST],
        )
        .unwrap();
        assert!(result.contains(expected), "{result}");
    }

    let insert = r#"impl Counter {
        async fn allocate(&self, id: &str) -> Result<()> {
            sqlx::query("INSERT INTO counters (id) VALUES ($1)").bind(id).execute(&self.db).await?;
            Ok(())
        }
        async fn keep(&self, id: &str) -> Result<()> {
            sqlx::query("INSERT INTO counters (id) VALUES ($1) ON CONFLICT (id) DO NOTHING")
                .bind(id).execute(&self.db).await?;
            Ok(())
        }
    }"#;
    let result = resolve(tree.path(), insert, "INSERT INTO counters", &[TEST]).unwrap();
    assert!(result.contains("ON CONFLICT DO NOTHING"));
}

#[test]
fn contention_uses_the_nearest_observed_cargo_package_not_the_nearest_src_directory() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let text = format!("{TARGET}{SIBLING}");
    put(tree.path(), TEST, WITNESS);
    let nested = "engine/src/modules/src/quota.rs";
    let result = resolve_at(
        tree.path(),
        nested,
        &text,
        "INSERT INTO credit_reservations",
        &[TEST],
    )
    .unwrap();
    assert!(result.contains("engine/src/modules/src/quota.rs:7"));
    assert!(result.contains("engine/tests/storage.rs:3"));
    // The same layout can actually contain a nested package.
    put(
        tree.path(),
        "engine/src/modules/Cargo.toml",
        "[package]\nname = \"another\"\n",
    );
    assert!(
        resolve_at(
            tree.path(),
            nested,
            &text,
            "INSERT INTO credit_reservations",
            &[TEST]
        )
        .is_none()
    );
}

#[test]
fn contention_refuses_inactive_and_different_impl_writers() {
    let tree = airk_host::test_support::tempdir().unwrap();
    put(tree.path(), TEST, WITNESS);
    assert!(
        resolve(
            tree.path(),
            &format!("{TARGET}{SIBLING}"),
            "INSERT INTO credit_reservations",
            &[TEST]
        )
        .is_some()
    );
    for excluded in [
        format!("#[cfg(test)]\n{SIBLING}"),
        format!("#[cfg(feature = \"other-pool\")]\n{SIBLING}"),
        format!("/* {SIBLING} */"),
        format!("example! {{ {SIBLING} }}"),
        SIBLING.replace("impl QuotaStore", "impl OtherStore"),
    ] {
        assert!(
            resolve(
                tree.path(),
                &format!("{TARGET}{excluded}"),
                "INSERT INTO credit_reservations",
                &[TEST]
            )
            .is_none(),
            "{excluded}"
        );
    }
    let target = TARGET.replace("impl QuotaStore", "impl crate::QuotaStore");
    let inactive = SIBLING.replace("impl QuotaStore", "impl crate::QuotaStore");
    assert!(
        resolve(
            tree.path(),
            &format!("{target}\n#[cfg(test)] mod test_only {{ {inactive} }}"),
            "INSERT INTO credit_reservations",
            &[TEST]
        )
        .is_none()
    );
}

#[test]
fn contention_all_rendered_names_and_paths_use_the_shared_guard() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let plain = format!("{TARGET}{SIBLING}");
    put(tree.path(), TEST, WITNESS);
    put(tree.path(), OTHER, DIFFERENT);
    assert!(
        resolve(
            tree.path(),
            &plain,
            "INSERT INTO credit_reservations",
            &[TEST, OTHER]
        )
        .is_some()
    );

    let canary = "sk_live_hidden";
    for name in ["place", "adjust", "credit_reservations", "org_id"] {
        let text = plain.replace(name, canary);
        let observed_table = if name == "credit_reservations" {
            canary
        } else {
            "credit_reservations"
        };
        let prefix = format!("INSERT INTO {observed_table}");
        assert!(
            resolve(tree.path(), &text, &prefix, &[TEST, OTHER]).is_none(),
            "{name}"
        );
    }
    let hidden_witness = WITNESS.replace(
        "persisted_quota_is_bounded_after_concurrent_allocation",
        canary,
    );
    put(tree.path(), TEST, &hidden_witness);
    assert!(
        resolve(
            tree.path(),
            &plain,
            "INSERT INTO credit_reservations",
            &[TEST]
        )
        .is_none()
    );
    put(tree.path(), TEST, WITNESS);
    let hidden_writer = "engine/src/sk_live_hidden.rs";
    assert!(
        resolve_at(
            tree.path(),
            hidden_writer,
            &plain,
            "INSERT INTO credit_reservations",
            &[TEST]
        )
        .is_none()
    );
    let hidden_test = "engine/tests/sk_live_hidden.rs";
    put(tree.path(), hidden_test, WITNESS);
    assert!(
        resolve(
            tree.path(),
            &plain,
            "INSERT INTO credit_reservations",
            &[hidden_test]
        )
        .is_none()
    );

    let cross_target = TARGET.replace("impl QuotaStore", "impl crate::QuotaStore");
    let cross_sibling = SIBLING.replace("impl QuotaStore", "impl crate::QuotaStore");
    put(tree.path(), OTHER, &cross_sibling);
    assert!(
        resolve(
            tree.path(),
            &cross_target,
            "INSERT INTO credit_reservations",
            &[TEST, OTHER]
        )
        .is_some()
    );
    let hidden_sibling = "engine/src/sk_live_sibling.rs";
    put(tree.path(), hidden_sibling, &cross_sibling);
    assert!(
        resolve(
            tree.path(),
            &cross_target,
            "INSERT INTO credit_reservations",
            &[TEST, hidden_sibling]
        )
        .is_none()
    );

    let hidden_warning = "engine/src/ghp_hidden.rs";
    put(tree.path(), hidden_warning, DIFFERENT);
    assert!(
        resolve(
            tree.path(),
            &plain,
            "INSERT INTO credit_reservations",
            &[TEST, hidden_warning]
        )
        .is_none()
    );
    put(tree.path(), OTHER, &DIFFERENT.replace("org_id", canary));
    assert!(
        resolve(
            tree.path(),
            &plain,
            "INSERT INTO credit_reservations",
            &[TEST, OTHER]
        )
        .is_none()
    );

    let guarded_seed = plain.replace("$2, 0", "$2, sk_live_hidden");
    assert!(
        resolve(
            tree.path(),
            &guarded_seed,
            "INSERT INTO credit_reservations",
            &[TEST]
        )
        .is_none()
    );
}

#[test]
fn contention_truncation_cancellation_and_file_growth_cannot_deliver_partial_evidence() {
    let tree = airk_host::test_support::tempdir().unwrap();
    put(tree.path(), TEST, WITNESS);
    let text = format!("{TARGET}{SIBLING}");
    assert!(
        resolve(
            tree.path(),
            &text,
            "INSERT INTO credit_reservations",
            &[TEST]
        )
        .is_some()
    );
    let over = "engine/src/too_large.rs";
    put(tree.path(), over, &"a".repeat(128 * 1024 + 1));
    assert!(
        resolve(
            tree.path(),
            &text,
            "INSERT INTO credit_reservations",
            &[over, TEST]
        )
        .is_none()
    );
    let observed = [observed(WRITER, &text, "INSERT INTO credit_reservations")];
    let cancelled = AtomicBool::new(true);
    assert!(prepare(tree.path(), &observed, &scan(&cancelled)).is_none());
    let active = AtomicBool::new(false);
    let tiny = ScanBudget::new(
        StopToken::new(&active, None),
        ScanLimits {
            matches: 20,
            bytes: 8192,
        },
    );
    assert!(prepare(tree.path(), &observed, &tiny).is_none());
    let scan = scan(&active);
    let candidate = prepare(tree.path(), &observed, &scan).unwrap();
    std::fs::rename(
        tree.path().join(WRITER),
        tree.path().join("engine/src/previous.rs"),
    )
    .unwrap();
    put(
        tree.path(),
        WRITER,
        &text.replace("'PRIVATE_SQL_CANARY'", "'replacement'"),
    );
    assert!(
        finish(
            tree.path(),
            &candidate,
            &[TEST.into()],
            &scan,
            CitationStyle::Plain,
            4096
        )
        .is_none()
    );
}

const SWEEP_WRITERS: &str = r##"
impl QuotaStore {
    async fn allocate(&self, org: &str, plan: &str, requested: i64) -> Result<()> {
        self.place(org, plan, requested).await
    }

    async fn place(&self, org: &str, plan: &str, requested: i64) -> Result<()> {
        let mut tx = self.db.begin().await?;
        sqlx::query(r#"INSERT INTO credit_reservations (org_id, plan, amount, state)
            SELECT $1, $2, $3, 'open'
            WHERE (SELECT COALESCE(SUM(amount),0) FROM credit_reservations
                WHERE org_id = $1 AND plan = $2 AND day = (now() AT TIME ZONE 'utc')::date) + $3 <= $4"#)
            .bind(org).bind(plan).bind(requested).bind(100).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
}

impl QuotaStore {
    async fn adjust(&self, org: &str, id: &str, amount: i64) -> Result<()> {
        let mut txn = self.db.begin().await?;
        let scope = sqlx::query("SELECT plan FROM credit_reservations WHERE org_id = $1 AND row_id = $2")
            .bind(org).bind(id).fetch_one(&mut *txn).await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1 || '/' || $2, 0))")
            .bind(org).bind(scope.get::<String, _>("plan")).execute(&mut *txn).await?;
        sqlx::query("UPDATE credit_reservations SET amount = $3 WHERE org_id = $1 AND row_id = $2")
            .bind(org).bind(id).bind(amount).execute(&mut *txn).await?;
        txn.commit().await?;
        Ok(())
    }
}
"##;

fn sweep_writer(source: &str, witness: &str) -> Option<String> {
    let tree = airk_host::test_support::tempdir().unwrap();
    put(tree.path(), TEST, witness);
    resolve(
        tree.path(),
        source,
        "INSERT INTO credit_reservations",
        &[TEST],
    )
}

#[test]
fn sweep_cfg_dead_lock_is_silent() {
    let witness = WITNESS.replace("PRIVATE_TEST_CANARY", "org");
    let lock = "        sqlx::query(\"SELECT pg_advisory_xact_lock";
    assert!(
        sweep_writer(SWEEP_WRITERS, &witness)
            .unwrap()
            .contains("Same-key sibling `adjust`")
    );
    let inactive = SWEEP_WRITERS.replace(lock, &format!("        #[cfg(any())]\n{lock}"));
    assert!(sweep_writer(&inactive, &witness).is_none());

    let gated = SWEEP_WRITERS
        .replace(lock, &format!("        if cfg!(any()) {{\n{lock}"))
        .replace(
            "        sqlx::query(\"UPDATE credit_reservations",
            "        }\n        sqlx::query(\"UPDATE credit_reservations",
        );
    assert!(sweep_writer(&gated, &witness).is_none());
}

#[test]
fn sweep_destructure_transaction_is_silent() {
    let witness = WITNESS.replace("PRIVATE_TEST_CANARY", "org");
    let update = "        sqlx::query(\"UPDATE credit_reservations";
    let rebound = SWEEP_WRITERS.replace(
        update,
        &format!("        let (mut txn,) = (self.other_db.begin().await?,);\n{update}"),
    );
    assert!(sweep_writer(&rebound, &witness).is_none());
}

#[test]
fn sweep_refuses_shadowed_query_or_witness_roots() {
    for prefix in [
        "mod r#sqlx {}\n",
        "use alternate as sqlx;\n",
        "use alternate::*;\n",
    ] {
        assert!(sweep_writer(&format!("{prefix}{SWEEP_WRITERS}"), WITNESS).is_none());
    }
    for prefix in [
        "mod tokio {}\n",
        "use alternate as tokio;\n",
        "use alternate::*;\n",
    ] {
        assert!(sweep_writer(SWEEP_WRITERS, &format!("{prefix}{WITNESS}")).is_none());
    }
    let nested = WITNESS.replace(
        "    let mut tasks",
        "    use another_runtime as tokio;\n    let mut tasks",
    );
    assert!(sweep_writer(SWEEP_WRITERS, &nested).is_none());
    let join_set = r#"
#[test]
async fn persisted_quota_is_bounded_after_concurrent_allocation() {
    use other_runtime::JoinSet;
    let mut jobs = JoinSet::new();
    jobs.spawn(async move { store.allocate("org", "basic", 20).await });
    while let Some(done) = jobs.join_next().await {
        done.unwrap().unwrap();
    }
    assert_eq!(store.total().await.unwrap(), 100);
}
"#;
    assert!(sweep_writer(SWEEP_WRITERS, join_set).is_none());
}

#[test]
fn sweep_qualified_cfg_lock_is_silent() {
    let lock = "        sqlx::query(\"SELECT pg_advisory_xact_lock";
    let source = SWEEP_WRITERS.replace(
        lock,
        &format!("        #[core::prelude::v1::cfg(any())]\n{lock}"),
    );
    let witness = WITNESS.replace("PRIVATE_TEST_CANARY", "org");
    assert!(sweep_writer(&source, &witness).is_none());
}

#[test]
fn sweep_destructured_join_all_does_not_supply_a_witness() {
    let witness = r##"
async fn noop<T>(_: T) {}
#[tokio::test]
async fn persisted_quota_is_bounded_after_concurrent_allocation() {
    let (join_all,) = (noop,);
    let mut tasks = Vec::new();
    for i in 0..10 {
        let store = store.clone();
        tasks.push(async move { store.allocate("org", "basic", 20).await });
    }
    join_all(tasks).await;
    let persisted = store.total().await.unwrap();
    assert_eq!(persisted, 100);
}
"##;
    assert!(sweep_writer(SWEEP_WRITERS, witness).is_none());
}
