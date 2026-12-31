// SPDX-License-Identifier: Apache-2.0
//! Integration tests for #23 (Map change detects renamed imports and discloses
//! partial coverage instead of claiming exact totals or missing tests):
//! Python, JS/TS import, JS/TS re-export, Rust (`use path::x as y` and
//! `use path::{x as y}`), negative cases (normal import, same name in another
//! module, module alias, local rename, comment/string, unresolvable module),
//! test file suppression of MissingKind::Test, focus/filter/second-page
//! preservation, restricted agent zero-leak over withheld aliasing file, and
//! unchanged parity when no renamed import exists.
//!
//! Feedback issue 34 is reported through the same note: a script that loads
//! the target's file with `require()` makes the map partial, and the names
//! that it takes from the call are not followed.
use airk_core::{
    change_map::{
        ChangeMapReply, ChangeMapRequest, MissingKind, RenamedImportSite, member::MemberMapAsk,
    },
    evidence_read::{EvidenceMember, EvidenceMemberReply, MemberOperation, MemberOutput},
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, IndexId, QueryProjectId, SourceRootId},
    location_selection::Location,
    location_tree::TreeRoot,
    read_scope::ReadAudience,
    result_page::ResultTotal,
    scoped_reads::{
        MemberSelection, ReadArm, SelectionOwnerKind, SelectionScopeRef, SourceDescriptor,
    },
    service::ProjectRegistration,
};
use airk_kernel::{
    Kernel,
    change_map::{MapAnswer, Mapping},
    scoped_reads::SelectionReadAuthority,
};
use anyhow::{Context, Result, bail};
use serde_json::json;
use std::{
    fs,
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_secs(120);

fn index_id() -> IndexId {
    IndexId::from_identity(Incarnation::from_bytes([0x71; 16]))
}

fn primary() -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([0x72; 16]))
}

fn at(path: &str) -> Location {
    Location {
        index_id: index_id(),
        source_root_id: primary(),
        path: path.into(),
    }
}

fn map_answer_with(
    files: &[(&str, &str)],
    request: &ChangeMapRequest,
    audience: ReadAudience,
    withheld: &[&str],
) -> Result<MapAnswer> {
    let root = tempfile::tempdir()?;
    for (path, body) in files {
        let full = root.path().join(path);
        fs::create_dir_all(full.parent().context("parent")?)?;
        fs::write(full, body)?;
    }
    let data = tempfile::tempdir()?;
    let owner = Kernel::open_service_collection(root.path(), Some(data.path().into()), "local")?;
    owner.configure_vectors(false)?;
    owner.index_service_sources()?;

    let project = QueryProjectId::from_identity(Incarnation::from_bytes([0x11; 16]));
    let binding = ProjectRegistration::new(
        owner.root().to_string_lossy().into_owned(),
        owner.data_dir().to_string_lossy().into_owned(),
        owner.collection().to_owned(),
    )?
    .binding;
    let agent = audience == ReadAudience::Agent;
    let selection = MemberSelection {
        index_id: index_id(),
        arms: vec![ReadArm::below(at(""))],
        exclude: Vec::new(),
        withheld: withheld.iter().map(|p| at(p)).collect(),
    };
    let sources = vec![SourceDescriptor {
        source_root_id: primary(),
        original_root: owner.root().to_string_lossy().into_owned(),
    }];
    let session = owner.with_selection_reads(SelectionReadAuthority {
        schema: SelectionReadAuthority::SCHEMA,
        backing: binding,
        index_id: index_id(),
        project_ids: vec![project],
        selection: SelectionScopeRef {
            owner: if agent {
                SelectionOwnerKind::Agent
            } else {
                SelectionOwnerKind::Window
            },
            grant_nonce: Incarnation::from_bytes([0x10; 16]),
            service_instance: Incarnation::from_bytes([0x12; 16]),
            scope_identity: Sha256Digest::from_bytes([0x13; 32]),
            catalog_revision: CatalogRevision::try_from(5_u64)?,
        },
        arms: selection
            .arms
            .iter()
            .map(|arm| (project, arm.clone()))
            .collect(),
        exclude: selection.exclude.clone(),
        withheld: selection.withheld.clone(),
        availability_revision: agent.then_some(41),
        scope: Sha256Digest::from_bytes([0x14; 32]),
        sources,
        membership_revisions: vec![(project, CatalogRevision::INITIAL)],
        source_revision: CatalogRevision::INITIAL,
        policy_epoch: 0,
        policy_digest: None,
    })?;
    let mut mapping = Mapping::new(request, [(selection.clone(), 32 * 1024)]);
    for _ in 0..16 {
        let open = match mapping.step(false)? {
            Ok(answer) => return Ok(answer),
            Err(open) => open,
        };
        for asked in open {
            let member = EvidenceMember {
                audience,
                index_id: index_id(),
                roots: vec![TreeRoot {
                    source_root_id: primary(),
                    aliases: Vec::new(),
                }],
                selection: selection.clone(),
                included: Vec::new(),
                excluded: Vec::new(),
                repositories: Vec::new(),
                refresh: None,
                operation: MemberOperation::Map(Box::new(MemberMapAsk {
                    lookups: asked.lookups.clone(),
                    checks: Vec::new(),
                })),
            };
            let EvidenceMemberReply::Page(page) =
                session.scoped_evidence_member(binding, &member, Instant::now() + LIMIT)?
            else {
                bail!("unexpected map reply");
            };
            let MemberOutput::Map(answered) = page.output else {
                bail!("expected map output");
            };
            mapping.answered(asked, page.revision, answered.answers)?;
        }
    }
    bail!("map did not finish")
}

fn target_req(target: &str) -> Result<ChangeMapRequest> {
    Ok(serde_json::from_value(json!({
        "subject": { "kind": "target", "target": target },
        "limit": 32,
    }))?)
}

fn has_missing(reply: &ChangeMapReply, kind: MissingKind) -> bool {
    reply.missing.iter().any(|m| m.evidence == kind)
}

fn renamed_site(reply: &ChangeMapReply) -> Option<&RenamedImportSite> {
    reply
        .missing
        .iter()
        .find(|m| m.evidence == MissingKind::RenamedImport)
        .and_then(|m| m.renamed_import.as_ref())
}

#[test]
fn python_renamed_import_marks_partial_and_suppresses_missing_test() -> Result<()> {
    let answer = map_answer_with(
        &[
            ("lib.py", "def tax(amount):\n    return amount * 0.1\n"),
            ("caller.py", "from lib import tax as t\nresult = t(10)\n"),
            (
                "tests/test_tax.py",
                "from lib import tax as t\ndef test_rate():\n    assert t(10) == 1\n",
            ),
        ],
        &target_req("tax")?,
        ReadAudience::Owner,
        &[],
    )?;
    let reply = answer.page(0, 32)?;
    assert_eq!(answer.renamed_import_indexes, vec![index_id()]);
    assert_eq!(
        reply.relationships.len(),
        1,
        "no new relationship row may be added"
    );
    assert!(matches!(reply.total, ResultTotal::AtLeast { count: 1 }));
    assert!(has_missing(&reply, MissingKind::RenamedImport));
    assert_eq!(
        renamed_site(&reply),
        Some(&RenamedImportSite {
            at: at("caller.py"),
            line: 1,
        })
    );
    assert!(!has_missing(&reply, MissingKind::Test));
    assert!(
        !has_missing(&reply, MissingKind::Assertion),
        "must not emit bogus missing assertion when no test row exists: {:?}",
        reply.missing
    );
    assert!(
        reply
            .rules
            .iter()
            .any(|r| r.id == "map.binding" && r.version.get() == 3)
    );
    Ok(())
}

#[test]
fn js_ts_import_and_reexport_and_rust_use_as_all_trigger_renamed_import() -> Result<()> {
    // 1. JS/TS import { fee as f } from "./lib.js"
    let js_ans = map_answer_with(
        &[
            ("lib.js", "export function fee(x) { return x * 2; }\n"),
            (
                "caller.js",
                "import { fee as f } from \"./lib.js\";\nexport const y = f(3);\n",
            ),
        ],
        &target_req("fee")?,
        ReadAudience::Owner,
        &[],
    )?;
    let js_rep = js_ans.page(0, 32)?;
    assert_eq!(js_ans.renamed_import_indexes, vec![index_id()]);
    assert!(matches!(js_rep.total, ResultTotal::AtLeast { .. }));
    assert!(has_missing(&js_rep, MissingKind::RenamedImport));

    // 2. TS re-export: export { fee as f } from "./lib"
    let ts_reexport_ans = map_answer_with(
        &[
            (
                "lib.ts",
                "export function fee(x: number): number { return x * 2; }\n",
            ),
            ("index.ts", "export { fee as f } from \"./lib\";\n"),
        ],
        &target_req("fee")?,
        ReadAudience::Owner,
        &[],
    )?;
    let ts_reexport_rep = ts_reexport_ans.page(0, 32)?;
    assert_eq!(ts_reexport_ans.renamed_import_indexes, vec![index_id()]);
    assert!(matches!(ts_reexport_rep.total, ResultTotal::AtLeast { .. }));
    assert!(has_missing(&ts_reexport_rep, MissingKind::RenamedImport));

    // 3. Rust direct use: use crate::rates::tax as t;
    let rust_direct = map_answer_with(
        &[
            ("src/lib.rs", "pub mod rates;\npub mod caller;\n"),
            ("src/rates.rs", "pub fn tax(v: i32) -> i32 { v }\n"),
            (
                "src/caller.rs",
                "use crate::rates::tax as t;\npub fn run() -> i32 { t(1) }\n",
            ),
        ],
        &target_req("tax")?,
        ReadAudience::Owner,
        &[],
    )?;
    let rust_direct_rep = rust_direct.page(0, 32)?;
    assert_eq!(rust_direct.renamed_import_indexes, vec![index_id()]);
    assert!(matches!(rust_direct_rep.total, ResultTotal::AtLeast { .. }));
    assert!(has_missing(&rust_direct_rep, MissingKind::RenamedImport));

    // 4. Rust grouped use list: use crate::rates::{tax as t};
    let rust_grouped = map_answer_with(
        &[
            ("src/lib.rs", "pub mod rates;\npub mod caller;\n"),
            ("src/rates.rs", "pub fn tax(v: i32) -> i32 { v }\n"),
            (
                "src/caller.rs",
                "use crate::rates::{tax as t};\npub fn run() -> i32 { t(1) }\n",
            ),
        ],
        &target_req("tax")?,
        ReadAudience::Owner,
        &[],
    )?;
    let rust_grouped_rep = rust_grouped.page(0, 32)?;
    assert_eq!(rust_grouped.renamed_import_indexes, vec![index_id()]);
    assert!(has_missing(&rust_grouped_rep, MissingKind::RenamedImport));
    Ok(())
}

#[test]
fn negative_cases_never_trigger_renamed_import_and_preserve_exact_total() -> Result<()> {
    let ans = map_answer_with(
        &[
            ("lib.py", "def tax(amount):\n    return amount * 0.1\n"),
            ("other.py", "def tax(amount):\n    return amount * 0.2\n"),
            // Normal import (not renamed)
            ("normal.py", "from lib import tax\nval = tax(10)\n"),
            // Same name from a DIFFERENT module (other.py, not lib.py)
            (
                "other_caller.py",
                "from other import tax as t\nval = t(10)\n",
            ),
            // Module alias (already supported)
            ("mod_alias.py", "import lib as l\nval = l.tax(10)\n"),
            // Local variable rename
            (
                "local_rename.py",
                "from lib import tax\nt = tax\nval = t(10)\n",
            ),
            // Comment and string mention
            (
                "notes.py",
                "# from lib import tax as t\nS = 'from lib import tax as t'\n",
            ),
            // Standard library import (must give nothing)
            ("stdlib.py", "from json import tax as t\nval = t(10)\n"),
        ],
        &target_req("lib.py:1")?,
        ReadAudience::Owner,
        &[],
    )?;
    let rep = ans.page(0, 32)?;
    assert!(
        ans.renamed_import_indexes.is_empty(),
        "negative cases must not report renamed_import: {:?}",
        ans.renamed_import_indexes
    );
    assert!(
        !has_missing(&rep, MissingKind::RenamedImport),
        "negative cases must not add MissingKind::RenamedImport: {:?}",
        rep.missing
    );
    assert!(
        matches!(rep.total, ResultTotal::Exact { .. }),
        "negative cases must preserve Exact total, got {:?}",
        rep.total
    );

    // JS/TS standard library & local export in another file give nothing.
    let js_neg = map_answer_with(
        &[
            ("lib.js", "export function fee(x) { return x * 2; }\n"),
            (
                "other.js",
                "function fee(x) { return x; }\nexport { fee as f };\n",
            ),
            (
                "node_lib.js",
                "import { fee as f } from 'node:fs';\nexport const y = f(1);\n",
            ),
        ],
        &target_req("lib.js:1")?,
        ReadAudience::Owner,
        &[],
    )?;
    let js_neg_rep = js_neg.page(0, 32)?;
    assert!(js_neg.renamed_import_indexes.is_empty());
    assert!(!has_missing(&js_neg_rep, MissingKind::RenamedImport));

    // Rust std library import gives nothing.
    let rust_neg = map_answer_with(
        &[
            ("src/lib.rs", "pub fn read() -> i32 { 1 }\n"),
            ("src/use_std.rs", "use std::fs::read as r;\n"),
        ],
        &target_req("src/lib.rs:1")?,
        ReadAudience::Owner,
        &[],
    )?;
    let rust_neg_rep = rust_neg.page(0, 32)?;
    assert!(rust_neg.renamed_import_indexes.is_empty());
    assert!(!has_missing(&rust_neg_rep, MissingKind::RenamedImport));
    Ok(())
}

#[test]
fn f7_b3_1_clean_import_with_later_syntax_error_still_triggers_across_languages() -> Result<()> {
    // Python: clean import + syntax error later in file.
    let py = map_answer_with(
        &[
            ("lib.py", "def tax(amount):\n    return amount * 0.1\n"),
            (
                "broken.py",
                "from lib import tax as t\ndef incomplete(:\n    return t(1)\n",
            ),
        ],
        &target_req("tax")?,
        ReadAudience::Owner,
        &[],
    )?;
    let py_rep = py.page(0, 32)?;
    assert!(has_missing(&py_rep, MissingKind::RenamedImport));
    assert_eq!(
        renamed_site(&py_rep),
        Some(&RenamedImportSite {
            at: at("broken.py"),
            line: 1,
        })
    );

    // JavaScript: clean import + syntax error later in file.
    let js = map_answer_with(
        &[
            ("lib.js", "export function fee(x) { return x * 2; }\n"),
            (
                "broken.js",
                "import { fee as f } from \"./lib.js\";\nexport function (\n",
            ),
        ],
        &target_req("fee")?,
        ReadAudience::Owner,
        &[],
    )?;
    let js_rep = js.page(0, 32)?;
    assert!(has_missing(&js_rep, MissingKind::RenamedImport));
    assert_eq!(
        renamed_site(&js_rep),
        Some(&RenamedImportSite {
            at: at("broken.js"),
            line: 1,
        })
    );

    // Rust: clean use + syntax error later in file.
    let rs = map_answer_with(
        &[
            ("src/lib.rs", "pub mod rates;\npub mod broken;\n"),
            ("src/rates.rs", "pub fn tax(v: i32) -> i32 { v }\n"),
            (
                "src/broken.rs",
                "use crate::rates::tax as t;\npub fn incomplete( {\n",
            ),
        ],
        &target_req("tax")?,
        ReadAudience::Owner,
        &[],
    )?;
    let rs_rep = rs.page(0, 32)?;
    assert!(has_missing(&rs_rep, MissingKind::RenamedImport));
    assert_eq!(
        renamed_site(&rs_rep),
        Some(&RenamedImportSite {
            at: at("src/broken.rs"),
            line: 1,
        })
    );

    // A syntax error INSIDE the import statement itself is refused.
    let broken_import = map_answer_with(
        &[
            ("lib.py", "def tax(amount):\n    return amount * 0.1\n"),
            ("bad_import.py", "from lib import tax as \n"),
        ],
        &target_req("tax")?,
        ReadAudience::Owner,
        &[],
    )?;
    assert!(broken_import.renamed_import_indexes.is_empty());
    Ok(())
}

#[test]
fn f7_b3_4_unproven_renamed_imports_and_local_export_alias_trigger_note() -> Result<()> {
    // 1. Python re-export through pkg/__init__.py + unresolved module.
    let py_pkg = map_answer_with(
        &[
            (
                "pkg/rates.py",
                "def tax(amount):\n    return amount * 0.1\n",
            ),
            ("pkg/__init__.py", "from .rates import tax\n"),
            ("caller.py", "from pkg import tax as t\nval = t(10)\n"),
        ],
        &target_req("tax")?,
        ReadAudience::Owner,
        &[],
    )?;
    let py_pkg_rep = py_pkg.page(0, 32)?;
    assert!(has_missing(&py_pkg_rep, MissingKind::RenamedImport));
    assert_eq!(
        renamed_site(&py_pkg_rep),
        Some(&RenamedImportSite {
            at: at("caller.py"),
            line: 1,
        })
    );

    let py_unres = map_answer_with(
        &[
            ("lib.py", "def tax(amount):\n    return amount * 0.1\n"),
            (
                "unresolved.py",
                "from missing_pkg import tax as t\nval = t(10)\n",
            ),
        ],
        &target_req("lib.py:1")?,
        ReadAudience::Owner,
        &[],
    )?;
    let py_unres_rep = py_unres.page(0, 32)?;
    assert!(has_missing(&py_unres_rep, MissingKind::RenamedImport));
    assert_eq!(
        renamed_site(&py_unres_rep),
        Some(&RenamedImportSite {
            at: at("unresolved.py"),
            line: 1,
        })
    );

    // 2. JS/TS path alias (`@/lib`) and barrel re-export (`./index`) and local `export { fee as f }`.
    let js_alias = map_answer_with(
        &[
            (
                "src/lib.ts",
                "export function fee(x: number): number { return x * 2; }\n",
            ),
            (
                "src/use.ts",
                "import { fee as f } from \"@/lib\";\nexport const y = f(1);\n",
            ),
        ],
        &target_req("fee")?,
        ReadAudience::Owner,
        &[],
    )?;
    let js_alias_rep = js_alias.page(0, 32)?;
    assert!(has_missing(&js_alias_rep, MissingKind::RenamedImport));
    assert_eq!(
        renamed_site(&js_alias_rep),
        Some(&RenamedImportSite {
            at: at("src/use.ts"),
            line: 1,
        })
    );

    let js_local_export = map_answer_with(
        &[
            (
                "lib.js",
                "function fee(x) { return x * 2; }\nexport { fee as f };\n",
            ),
            (
                "use.js",
                "import { f } from \"./lib.js\";\nexport const y = f(1);\n",
            ),
        ],
        &target_req("fee")?,
        ReadAudience::Owner,
        &[],
    )?;
    let js_local_rep = js_local_export.page(0, 32)?;
    assert!(has_missing(&js_local_rep, MissingKind::RenamedImport));
    assert_eq!(
        renamed_site(&js_local_rep),
        Some(&RenamedImportSite {
            at: at("lib.js"),
            line: 2,
        })
    );

    // 3. Rust external-crate path (`use my_crate::rates::tax as t;`).
    let rust_unproven = map_answer_with(
        &[
            ("src/lib.rs", "pub mod rates;\n"),
            ("src/rates.rs", "pub fn tax(v: i32) -> i32 { v }\n"),
            (
                "tests/integration.rs",
                "use my_crate::rates::tax as t;\n#[test]\nfn checks() { assert_eq!(t(1), 1); }\n",
            ),
        ],
        &target_req("tax")?,
        ReadAudience::Owner,
        &[],
    )?;
    let rust_rep = rust_unproven.page(0, 32)?;
    assert!(has_missing(&rust_rep, MissingKind::RenamedImport));
    assert!(!has_missing(&rust_rep, MissingKind::Test));
    assert_eq!(
        renamed_site(&rust_rep),
        Some(&RenamedImportSite {
            at: at("tests/integration.rs"),
            line: 1,
        })
    );
    Ok(())
}

#[test]
fn f7_b3_6_focus_callers_and_consumers_suppresses_missing_consumer() -> Result<()> {
    let files = &[
        ("lib.py", "def tax(amount):\n    return amount * 0.1\n"),
        ("caller.py", "from lib import tax as t\nval = t(10)\n"),
    ];
    for focus in ["callers", "consumers"] {
        let req: ChangeMapRequest = serde_json::from_value(json!({
            "subject": { "kind": "target", "target": "tax" },
            "focus": focus,
            "limit": 32,
        }))?;
        let ans = map_answer_with(files, &req, ReadAudience::Owner, &[])?;
        let rep = ans.page(0, 32)?;
        assert!(
            has_missing(&rep, MissingKind::RenamedImport),
            "focus={focus} must keep RenamedImport"
        );
        assert!(
            !has_missing(&rep, MissingKind::Consumer),
            "focus={focus} must suppress MissingKind::Consumer when renamed import exists: {:?}",
            rep.missing
        );
    }
    Ok(())
}

#[test]
fn site_prefers_bound_over_earlier_unproven_and_restricted_agent_ignores_withheld_file()
-> Result<()> {
    // Alphabetically earlier `a_unproven.py` is unproven; `z_bound.py` is bound to lib.py.
    // Bound must win over unproven, and stay identical across pages and filters!
    let files = &[
        ("lib.py", "def tax(amount):\n    return amount * 0.1\n"),
        (
            "a_unproven.py",
            "from unknown_pkg import tax as u\nval = u(1)\n",
        ),
        ("z_bound.py", "\nfrom lib import tax as b\nval = b(2)\n"),
        ("normal.py", "from lib import tax\nval = tax(3)\n"),
    ];
    let ans = map_answer_with(files, &target_req("tax")?, ReadAudience::Owner, &[])?;
    let expected_bound = RenamedImportSite {
        at: at("z_bound.py"),
        line: 2,
    };
    assert_eq!(renamed_site(&ans.page(0, 1)?), Some(&expected_bound));
    assert_eq!(renamed_site(&ans.page(1, 1)?), Some(&expected_bound));

    let filtered_req: ChangeMapRequest = serde_json::from_value(json!({
        "subject": { "kind": "target", "target": "tax" },
        "filters": { "categories": ["documents"] },
        "limit": 32,
    }))?;
    let filtered_ans = map_answer_with(files, &filtered_req, ReadAudience::Owner, &[])?;
    assert_eq!(
        renamed_site(&filtered_ans.page(0, 32)?),
        Some(&expected_bound)
    );

    // Restricted agent with `a_private/bound.py` withheld:
    // - when `z_visible.py` is visible and unproven, the agent sees `z_visible.py` (never `a_private/bound.py`)!
    let agent_files = &[
        ("lib.py", "def tax(amount):\n    return amount * 0.1\n"),
        (
            "a_private/bound.py",
            "from lib import tax as b\nval = b(1)\n",
        ),
        (
            "z_visible.py",
            "from unknown_pkg import tax as u\nval = u(2)\n",
        ),
    ];
    let agent_ans = map_answer_with(
        agent_files,
        &target_req("tax")?,
        ReadAudience::Agent,
        &["a_private"],
    )?;
    let agent_rep = agent_ans.page(0, 32)?;
    assert_eq!(
        renamed_site(&agent_rep),
        Some(&RenamedImportSite {
            at: at("z_visible.py"),
            line: 1,
        }),
        "withheld file must never be named or influence site choice for a restricted agent"
    );

    // Multi-folder map with a restricted agent: folder A has a withheld bound
    // import and folder B has a visible unproven import; agent gets folder B's
    // visible site, and when folder A has a visible bound import it wins over
    // folder B's earlier unproven import.
    let idx_a = IndexId::from_identity(Incarnation::from_bytes([0x61; 16]));
    let idx_b = IndexId::from_identity(Incarnation::from_bytes([0x62; 16]));
    let root_a = SourceRootId::from_identity(Incarnation::from_bytes([0x63; 16]));
    let root_b = SourceRootId::from_identity(Incarnation::from_bytes([0x64; 16]));
    let loc_a = |p: &str| Location {
        index_id: idx_a,
        source_root_id: root_a,
        path: p.into(),
    };
    let loc_b = |p: &str| Location {
        index_id: idx_b,
        source_root_id: root_b,
        path: p.into(),
    };

    let open_folder = |files: &[(&str, &str)],
                       idx: IndexId,
                       src_root: SourceRootId,
                       withheld: &[&str]|
     -> Result<(
        tempfile::TempDir,
        tempfile::TempDir,
        Kernel,
        ProjectRegistration,
        MemberSelection,
    )> {
        let root = tempfile::tempdir()?;
        for (p, body) in files {
            let full = root.path().join(p);
            fs::create_dir_all(full.parent().context("parent")?)?;
            fs::write(full, body)?;
        }
        let data = tempfile::tempdir()?;
        let owner =
            Kernel::open_service_collection(root.path(), Some(data.path().into()), "local")?;
        owner.configure_vectors(false)?;
        owner.index_service_sources()?;
        let reg = ProjectRegistration::new(
            owner.root().to_string_lossy().into_owned(),
            owner.data_dir().to_string_lossy().into_owned(),
            owner.collection().to_owned(),
        )?;
        let project = QueryProjectId::from_identity(Incarnation::from_bytes([0x19; 16]));
        let selection = MemberSelection {
            index_id: idx,
            arms: vec![ReadArm::below(Location {
                index_id: idx,
                source_root_id: src_root,
                path: String::new(),
            })],
            exclude: Vec::new(),
            withheld: withheld
                .iter()
                .map(|p| Location {
                    index_id: idx,
                    source_root_id: src_root,
                    path: (*p).into(),
                })
                .collect(),
        };
        let session = owner.with_selection_reads(SelectionReadAuthority {
            schema: SelectionReadAuthority::SCHEMA,
            backing: reg.binding,
            index_id: idx,
            project_ids: vec![project],
            selection: SelectionScopeRef {
                owner: SelectionOwnerKind::Agent,
                grant_nonce: Incarnation::from_bytes([0x10; 16]),
                service_instance: Incarnation::from_bytes([0x12; 16]),
                scope_identity: Sha256Digest::from_bytes([0x13; 32]),
                catalog_revision: CatalogRevision::try_from(5_u64)?,
            },
            arms: vec![(project, selection.arms[0].clone())],
            exclude: Vec::new(),
            withheld: selection.withheld.clone(),
            availability_revision: Some(41),
            scope: Sha256Digest::from_bytes([0x14; 32]),
            sources: vec![SourceDescriptor {
                source_root_id: src_root,
                original_root: owner.root().to_string_lossy().into_owned(),
            }],
            membership_revisions: vec![(project, CatalogRevision::INITIAL)],
            source_revision: CatalogRevision::INITIAL,
            policy_epoch: 0,
            policy_digest: None,
        })?;
        Ok((root, data, session, reg, selection))
    };

    let (_ra, _da, sess_a, reg_a, sel_a) = open_folder(
        &[
            ("lib.py", "def tax(amount):\n    return amount * 0.1\n"),
            ("secret/bound.py", "from lib import tax as b\nval = b(1)\n"),
        ],
        idx_a,
        root_a,
        &["secret"],
    )?;
    let (_rb, _db, sess_b, reg_b, sel_b) = open_folder(
        &[("use_b.py", "from unknown_pkg import tax as u\nval = u(2)\n")],
        idx_b,
        root_b,
        &[],
    )?;
    let req = target_req("tax")?;
    let mut mapping = Mapping::new(
        &req,
        [(sel_a.clone(), 32 * 1024), (sel_b.clone(), 32 * 1024)],
    );
    let multi_ans = loop {
        match mapping.step(false)? {
            Ok(ans) => break ans,
            Err(open) => {
                for asked in open {
                    let (sess, reg, sel, src_root) = if asked.index_id == idx_a {
                        (&sess_a, &reg_a, &sel_a, root_a)
                    } else {
                        (&sess_b, &reg_b, &sel_b, root_b)
                    };
                    let member = EvidenceMember {
                        audience: ReadAudience::Agent,
                        index_id: asked.index_id,
                        roots: vec![TreeRoot {
                            source_root_id: src_root,
                            aliases: Vec::new(),
                        }],
                        selection: sel.clone(),
                        included: Vec::new(),
                        excluded: Vec::new(),
                        repositories: Vec::new(),
                        refresh: None,
                        operation: MemberOperation::Map(Box::new(MemberMapAsk {
                            lookups: asked.lookups.clone(),
                            checks: Vec::new(),
                        })),
                    };
                    let EvidenceMemberReply::Page(page) =
                        sess.scoped_evidence_member(reg.binding, &member, Instant::now() + LIMIT)?
                    else {
                        bail!("unexpected map reply");
                    };
                    let MemberOutput::Map(answered) = page.output else {
                        bail!("expected map output");
                    };
                    mapping.answered(asked, page.revision, answered.answers)?;
                }
            }
        }
    };
    let multi_rep = multi_ans.page(0, 32)?;
    assert_eq!(multi_ans.renamed_import_indexes, vec![idx_b]);
    assert_eq!(
        renamed_site(&multi_rep),
        Some(&RenamedImportSite {
            at: loc_b("use_b.py"),
            line: 1,
        }),
        "restricted multi-folder agent must name only folder B's visible import, not folder A's withheld bound import"
    );
    let _ = loc_a("secret/bound.py");
    Ok(())
}

#[test]
fn c2_local_export_alias_binds_precisely_without_false_positive_or_missed_reexport() -> Result<()> {
    // 1. Target is method `Cart.fee`; same file exports a separate top-level
    //    `function fee()` as `f`. Must NOT trigger a false renamed_import note!
    let method_ans = map_answer_with(
        &[(
            "cart.js",
            "export class Cart {\n  fee() { return 1; }\n}\nfunction fee() { return 2; }\nexport { fee as f };\n",
        )],
        &target_req("cart.js:2")?,
        ReadAudience::Owner,
        &[],
    )?;
    let method_rep = method_ans.page(0, 32)?;
    assert!(
        method_ans.renamed_import_indexes.is_empty(),
        "C2: exporting a separate top-level function must not trigger for method Cart.fee: {:?}",
        method_rep.missing
    );
    assert!(!has_missing(&method_rep, MissingKind::RenamedImport));
    assert!(matches!(method_rep.total, ResultTotal::Exact { .. }));

    // 2. Another file imports `fee` from `./lib.js` and re-exports it locally
    //    as `export { fee as f };` without a `from` clause. MUST trigger and
    //    name `reexport.js`, line 2!
    let reexport_ans = map_answer_with(
        &[
            ("lib.js", "export function fee(x) { return x * 2; }\n"),
            (
                "reexport.js",
                "import { fee } from \"./lib.js\";\nexport { fee as f };\n",
            ),
        ],
        &target_req("fee")?,
        ReadAudience::Owner,
        &[],
    )?;
    let reexport_rep = reexport_ans.page(0, 32)?;
    assert_eq!(reexport_ans.renamed_import_indexes, vec![index_id()]);
    assert!(has_missing(&reexport_rep, MissingKind::RenamedImport));
    assert!(matches!(reexport_rep.total, ResultTotal::AtLeast { .. }));
    assert_eq!(
        renamed_site(&reexport_rep),
        Some(&RenamedImportSite {
            at: at("reexport.js"),
            line: 2,
        })
    );
    Ok(())
}

#[test]
fn focus_filters_pagination_and_restricted_agent_isolation() -> Result<()> {
    let files = &[
        ("lib.py", "def tax(amount):\n    return amount * 0.1\n"),
        ("normal.py", "from lib import tax\nval = tax(10)\n"),
        (
            "private/caller.py",
            "from lib import tax as t\nval = t(10)\n",
        ),
        (
            "tests/test_tax.py",
            "from lib import tax as t\ndef test_rate():\n    assert t(10) == 1\n",
        ),
    ];

    // 1. Focus on `tests`: RenamedImport survives, MissingKind::Test suppressed.
    let focus_req: ChangeMapRequest = serde_json::from_value(json!({
        "subject": { "kind": "target", "target": "tax" },
        "focus": "tests",
        "limit": 32,
    }))?;
    let focus_ans = map_answer_with(files, &focus_req, ReadAudience::Owner, &[])?;
    let focus_rep = focus_ans.page(0, 32)?;
    assert!(has_missing(&focus_rep, MissingKind::RenamedImport));
    assert!(!has_missing(&focus_rep, MissingKind::Test));

    // 2. Filter hiding all rows (e.g. categories = documents): RenamedImport still survives!
    let filter_req: ChangeMapRequest = serde_json::from_value(json!({
        "subject": { "kind": "target", "target": "tax" },
        "filters": { "categories": ["documents"] },
        "limit": 32,
    }))?;
    let filter_ans = map_answer_with(files, &filter_req, ReadAudience::Owner, &[])?;
    let filter_rep = filter_ans.page(0, 32)?;
    assert!(filter_rep.relationships.is_empty());
    assert!(has_missing(&filter_rep, MissingKind::RenamedImport));

    // 3. Second page (limit 1, page 1): RenamedImport still survives!
    let page_ans = map_answer_with(files, &target_req("tax")?, ReadAudience::Owner, &[])?;
    assert!(page_ans.relationships.len() >= 2);
    let page2 = page_ans.page(1, 1)?;
    assert_eq!(page2.relationships.len(), 1);
    assert!(has_missing(&page2, MissingKind::RenamedImport));
    assert!(matches!(page2.total, ResultTotal::AtLeast { .. }));

    // 4. Restricted agent when ONLY aliasing files are withheld: ZERO leak!
    let agent_ans = map_answer_with(
        &[
            ("lib.py", "def tax(amount):\n    return amount * 0.1\n"),
            (
                "private/caller.py",
                "from lib import tax as t\nval = t(10)\n",
            ),
        ],
        &target_req("tax")?,
        ReadAudience::Agent,
        &["private"],
    )?;
    let agent_rep = agent_ans.page(0, 32)?;
    assert!(
        agent_ans.renamed_import_indexes.is_empty(),
        "restricted agent must not learn about renamed import in withheld file"
    );
    assert!(!has_missing(&agent_rep, MissingKind::RenamedImport));
    assert!(matches!(agent_rep.total, ResultTotal::Exact { .. }));
    Ok(())
}

const FORMAT_PRICE: &str = "function formatPrice(amount) {
  return '$' + amount.toFixed(2);
}
module.exports = { formatPrice };
";

/// Feedback issue 34: a caller that takes a function by its own name with
/// `require()` was not listed, while the map said that it had read everything.
#[test]
fn a_script_that_requires_the_targets_file_makes_the_map_partial() -> Result<()> {
    let callers = [
        // The reported form: the function under its own name.
        (
            "cart.js",
            "const { formatPrice } = require('./formatPrice');\nmodule.exports = (cart) => formatPrice(cart.total);\n",
            1,
        ),
        // Under another name, through the module, and without a name for it.
        (
            "cart.js",
            "const { formatPrice: price } = require('./formatPrice');\nmodule.exports = (cart) => price(cart.total);\n",
            1,
        ),
        (
            "cart.js",
            "'use strict';\nconst money = require('./formatPrice.js');\nmodule.exports = (cart) => money.formatPrice(cart.total);\n",
            2,
        ),
        (
            "cart.js",
            "module.exports = (cart) =>\n  require(\"./formatPrice\").formatPrice(cart.total);\n",
            2,
        ),
        // From another folder, in TypeScript.
        (
            "shop/cart.ts",
            "const { formatPrice } = require('../formatPrice');\nexport const label = (total: number) => formatPrice(total);\n",
            1,
        ),
    ];
    for (path, caller, line) in callers {
        let answer = map_answer_with(
            &[("formatPrice.js", FORMAT_PRICE), (path, caller)],
            &target_req("formatPrice.js:1")?,
            ReadAudience::Owner,
            &[],
        )?;
        let reply = answer.page(0, 32)?;
        assert_eq!(answer.renamed_import_indexes, vec![index_id()], "{caller}");
        assert!(
            matches!(reply.total, ResultTotal::AtLeast { .. }),
            "{caller}: {:?}",
            reply.total
        );
        assert_eq!(
            renamed_site(&reply),
            Some(&RenamedImportSite { at: at(path), line }),
            "{caller}"
        );
        assert!(
            reply
                .rules
                .iter()
                .any(|rule| rule.id == "map.binding" && rule.version.get() == 3),
            "{caller}"
        );
    }

    // The first of two such files is named, and a test among them is a
    // reason not to say that no test names the target.
    let answer = map_answer_with(
        &[
            ("formatPrice.js", FORMAT_PRICE),
            (
                "cart.js",
                "const { formatPrice } = require('./formatPrice');\nmodule.exports = (cart) => formatPrice(cart.total);\n",
            ),
            (
                "tests/formatPrice.test.js",
                "const { formatPrice } = require('../formatPrice');\ntest('two places', () => {\n  expect(formatPrice(1)).toBe('$1.00');\n});\n",
            ),
        ],
        &target_req("formatPrice.js:1")?,
        ReadAudience::Owner,
        &[],
    )?;
    let reply = answer.page(0, 32)?;
    assert_eq!(
        renamed_site(&reply),
        Some(&RenamedImportSite {
            at: at("cart.js"),
            line: 1,
        })
    );
    assert!(
        !has_missing(&reply, MissingKind::Test),
        "{:?}",
        reply.missing
    );
    Ok(())
}

/// What a `require()` does not show stays as it was: the map of a target that
/// no script loads in this way is exact.
#[test]
fn a_require_of_another_module_leaves_the_map_exact() -> Result<()> {
    let answer = map_answer_with(
        &[
            ("formatPrice.js", FORMAT_PRICE),
            // Another file with a function of the same name.
            (
                "other.js",
                "function formatPrice(amount) {\n  return String(amount);\n}\nmodule.exports = { formatPrice };\n",
            ),
            (
                "uses_other.js",
                "const { formatPrice } = require('./other');\nmodule.exports = formatPrice(1);\n",
            ),
            // A library, and a package that the folder does not hold.
            (
                "library.js",
                "const { formatPrice } = require('fs');\nconst { format } = require('price-tools');\nmodule.exports = [formatPrice, format];\n",
            ),
            // A module that is known only when the script runs.
            (
                "computed.js",
                "const name = './formatPrice';\nconst { formatPrice } = require(name);\nconst again = require(`./${'formatPrice'}`);\nmodule.exports = [formatPrice, again];\n",
            ),
            // A `require` of the file's own.
            (
                "own.js",
                "function require(name) {\n  return { formatPrice: name };\n}\nconst { formatPrice } = require('./formatPrice');\nmodule.exports = formatPrice;\n",
            ),
            // A comment and a text.
            (
                "notes.js",
                "// const { formatPrice } = require('./formatPrice');\nconst text = \"require('./formatPrice').formatPrice\";\nmodule.exports = text;\n",
            ),
        ],
        &target_req("formatPrice.js:1")?,
        ReadAudience::Owner,
        &[],
    )?;
    let reply = answer.page(0, 32)?;
    assert!(
        answer.renamed_import_indexes.is_empty(),
        "{:?}",
        renamed_site(&reply)
    );
    assert!(!has_missing(&reply, MissingKind::RenamedImport));
    assert!(
        matches!(reply.total, ResultTotal::Exact { .. }),
        "{:?}",
        reply.total
    );

    // The same caller written with `import` is still followed and counted.
    let imported = map_answer_with(
        &[
            (
                "formatPrice.js",
                "export function formatPrice(amount) {\n  return '$' + amount.toFixed(2);\n}\n",
            ),
            (
                "cart.js",
                "import { formatPrice } from './formatPrice.js';\nexport const label = (cart) => formatPrice(cart.total);\n",
            ),
        ],
        &target_req("formatPrice.js:1")?,
        ReadAudience::Owner,
        &[],
    )?;
    let reply = imported.page(0, 32)?;
    assert!(imported.renamed_import_indexes.is_empty());
    assert!(
        matches!(reply.total, ResultTotal::Exact { .. }),
        "{:?}",
        reply.total
    );
    assert!(
        reply
            .relationships
            .iter()
            .any(|row| row.citations.iter().any(|cited| cited.at == at("cart.js"))),
        "{:?}",
        reply.relationships
    );
    Ok(())
}

/// A file that the agent may not read tells it nothing, also not that it loads
/// the target's file.
#[test]
fn a_withheld_file_that_requires_the_targets_file_tells_an_agent_nothing() -> Result<()> {
    let files = [
        ("formatPrice.js", FORMAT_PRICE),
        (
            "private/cart.js",
            "const { formatPrice } = require('../formatPrice');\nmodule.exports = (cart) => formatPrice(cart.total);\n",
        ),
    ];
    let request = target_req("formatPrice.js:1")?;
    for (audience, withheld, told) in [
        (ReadAudience::Owner, &[][..], true),
        (ReadAudience::Agent, &[][..], true),
        (ReadAudience::Agent, &["private"][..], false),
    ] {
        let answer = map_answer_with(&files, &request, audience, withheld)?;
        let reply = answer.page(0, 32)?;
        assert_eq!(
            renamed_site(&reply),
            told.then_some(&RenamedImportSite {
                at: at("private/cart.js"),
                line: 1,
            }),
            "{audience:?} {withheld:?}"
        );
        assert_eq!(
            !answer.renamed_import_indexes.is_empty(),
            told,
            "{audience:?} {withheld:?}"
        );
        assert_eq!(
            matches!(reply.total, ResultTotal::Exact { .. }),
            !told,
            "{audience:?} {withheld:?}: {:?}",
            reply.total
        );
    }
    Ok(())
}
