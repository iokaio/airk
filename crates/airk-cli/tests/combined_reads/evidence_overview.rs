// SPDX-License-Identifier: Apache-2.0
//! T09a and T09b: the overview through a running service, real workers, the
//! protected pipe and the public command. Group 0 holds `api` of folders 0
//! and 1, so everything else in those folders is outside each selection here.
//! Every expectation is written from the files that a test saves.
use super::{
    super::*,
    evidence_delivery::{Gate, ask},
    evidence_scenarios::{found, location, publish, refusal, set_rules},
};
use airk_core::{
    evidence_read::{EvidenceReadError, EvidenceReadReply, EvidenceResult},
    group_rules::RuleMode,
    project_profile::{Claim, ProfileFocus, ProfileReply, Relation, RelationTarget, Statement},
    result_page::ResultTotal,
    verification::SourceCheckState,
};

const LONG: Duration = Duration::from_secs(60);

/// `api` of folder 0 depends on a package that the group does not hold.
const PAYMENTS: [(&str, &str); 2] = [
    (
        "api/Cargo.toml",
        "[package]\nname = \"payout-api\"\n\n[dependencies]\nwithheld-ledger = { path = \"../impl/ledger\", version = \"7.7.7\" }\n",
    ),
    (
        "impl/ledger/Cargo.toml",
        "[package]\nname = \"withheld-ledger\"\n",
    ),
];
const EXPORTER: [(&str, &str); 1] = [("api/Cargo.toml", "[package]\nname = \"export-api\"\n")];

fn overview(fixture: &Fixture, input: Value) -> Value {
    json!({
        "base": {"kind": "named", "name": fixture.projects[0]},
        "operation": {"op": "overview", "input": input},
    })
}

fn profile(reply: &EvidenceReadReply) -> Result<&ProfileReply> {
    match &reply.result {
        EvidenceResult::Overview(profile) => Ok(profile),
        other => anyhow::bail!("an overview replied with {other:?}"),
    }
}

/// Every Components claim as its folder, directory, name and value.
fn components(claims: &[Claim]) -> Vec<(IndexId, String, String, String)> {
    claims
        .iter()
        .filter(|claim| claim.section == ProfileFocus::Components)
        .map(|claim| {
            let value = match &claim.statement {
                Statement::Property { value, .. } => value.clone(),
                other => format!("{other:?}"),
            };
            let subject = &claim.subject;
            (
                subject.at.index_id,
                subject.at.path.clone(),
                subject.name.clone(),
                value,
            )
        })
        .collect()
}

/// The bytes of the reply's `data` in the CLI's JSON: the status, the output
/// and the page token at one level, with every value as the service sent it.
fn printed(reply: &EvidenceReadReply) -> Result<usize> {
    let output = serde_json::to_value(profile(reply)?)?;
    let data = airkctl::contract::reply::NativeData::project(
        &reply.status,
        output.clone(),
        reply.continuation.as_deref(),
    )
    .map_err(|failure| anyhow::anyhow!("the CLI refused the reply: {failure:?}"))?
    .into_value();
    for part in [serde_json::to_value(&reply.status)?, output] {
        for (name, value) in part.as_object().context("an object")? {
            assert_eq!(data.get(name), Some(value), "{name}");
        }
    }
    assert_eq!(
        data.get("continuation"),
        reply
            .continuation
            .as_ref()
            .map(|token| json!(token))
            .as_ref()
    );
    ensure!(data.get("context").is_none(), "the read context is printed");
    Ok(serde_json::to_string(&data)?.len())
}

/// The two packages of the group, each at `api` of its folder: equal weights
/// keep the order of the folders in the group.
fn expected_components(fixture: &Fixture) -> Vec<(IndexId, String, String, String)> {
    let mut expected: Vec<_> = [(0, "payout-api"), (1, "export-api")]
        .into_iter()
        .map(|(folder, name): (usize, &str)| {
            (
                fixture.indexes[folder],
                "api".to_owned(),
                name.to_owned(),
                "cargo package".to_owned(),
            )
        })
        .collect();
    expected.sort_by_key(|(id, ..)| *id);
    expected
}

async fn payouts() -> Result<(Fixture, impl Sized)> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let service = fixture.start().await?;
    publish(&fixture, 0, &PAYMENTS).await?;
    publish(&fixture, 1, &EXPORTER).await?;
    Ok((fixture, service))
}

/// One overview of two folders: one status, both components, nothing named
/// outside the group, and pages that join into the whole.
#[tokio::test]
async fn an_overview_joins_two_folders_and_names_nothing_outside_the_group() -> Result<()> {
    let (fixture, _service) = payouts().await?;
    let whole = found(&fixture, overview(&fixture, json!({"limit": 32}))).await?;
    assert_eq!(whole.status.scope, "group:Fictional Project 0");
    assert_eq!(whole.status.members.len(), 2);
    let every = profile(&whole)?;
    assert_eq!(every.member_total, ResultTotal::Exact { count: 2 });
    assert_eq!(components(&every.claims), expected_components(&fixture));
    // The dependency says only that its target is outside the selection.
    let outside: Vec<&Claim> = every
        .claims
        .iter()
        .filter(|claim| {
            matches!(
                claim.statement,
                Statement::Relation {
                    relation: Relation::DependsOn,
                    target: RelationTarget::OutsideSelection {},
                    ..
                }
            )
        })
        .collect();
    assert_eq!(outside.len(), 1);
    assert_eq!(outside[0].subject.name, "payout-api");
    let encoded = serde_json::to_string(&whole)?;
    for withheld in ["withheld", "impl", "7.7.7"] {
        ensure!(
            !encoded.contains(withheld),
            "{withheld} is named: {encoded}"
        );
    }
    ensure!(
        !every.verification.is_empty()
            && every
                .verification
                .iter()
                .all(|source| source.check == SourceCheckState::Matched),
        "{:?}",
        every.verification
    );

    let mut request = overview(&fixture, json!({"focus": "components", "limit": 1}));
    let mut joined: Vec<Claim> = Vec::new();
    loop {
        let page = found(&fixture, request.clone()).await?;
        joined.extend(profile(&page)?.claims.clone());
        let Some(token) = page.continuation else {
            break;
        };
        ensure!(joined.len() < 32, "the pages do not end");
        request["continuation"] = json!(token);
        request["context"] = json!(page.context);
    }
    assert_eq!(components(&joined), expected_components(&fixture));

    printed(&whole)?;

    // The briefing of the same group fits its budget with both members, also
    // as `airk` prints it.
    let brief = found(&fixture, overview(&fixture, json!({"brief": true}))).await?;
    let length = printed(&brief)?;
    ensure!(length <= 4_096, "the briefing prints {length} bytes");
    assert_eq!(
        profile(&brief)?.member_total,
        ResultTotal::Exact { count: 2 }
    );
    assert_eq!(brief.status.members.len(), 2);

    // With more to say than fits, the budget still holds as `airk` prints it.
    let names: Vec<_> = (0..5)
        .map(|number| format!("exporter-{number}-{}", "long-name-".repeat(9)))
        .collect();
    let manifests: Vec<_> = names
        .iter()
        .map(|name| {
            (
                format!("api/{name}/Cargo.toml"),
                format!("[package]\nname = \"{name}\"\n"),
            )
        })
        .collect();
    let files: Vec<_> = manifests
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    publish(&fixture, 1, &files).await?;
    let tight = found(&fixture, overview(&fixture, json!({"brief": true}))).await?;
    let length = printed(&tight)?;
    let shown = components(&profile(&tight)?.claims).len();
    ensure!(
        length <= 4_096 && (1..5).contains(&shown),
        "a full briefing prints {length} bytes with {shown} components"
    );
    Ok(())
}

/// One folder at one publication: named, it is shown whole; through the group,
/// only the part that the group includes.
#[tokio::test]
async fn a_folder_named_whole_shows_what_its_group_leaves_out() -> Result<()> {
    let (fixture, _service) = payouts().await?;
    let mut whole = overview(&fixture, json!({"focus": "components"}));
    whole["base"]["name"] = json!(format!("folder:{}", fixture.indexes[0]));
    let whole = found(&fixture, whole).await?;
    let group = found(&fixture, overview(&fixture, json!({"focus": "components"}))).await?;

    let members = |reply: &EvidenceReadReply| -> Vec<IndexId> {
        reply.status.members.iter().map(|at| at.index_id).collect()
    };
    let mut both = fixture.indexes[..2].to_vec();
    both.sort_unstable();
    assert_eq!(members(&whole), [fixture.indexes[0]]);
    assert_eq!(members(&group), both);
    let publication = |reply: &EvidenceReadReply| {
        reply
            .context
            .publications
            .iter()
            .find(|at| at.index_id == fixture.indexes[0])
            .and_then(|at| at.revision)
            .context("the folder was not read")
    };
    assert_eq!(publication(&whole)?, publication(&group)?);

    let folder = |path: &str, name: &str| {
        (
            fixture.indexes[0],
            path.to_owned(),
            name.to_owned(),
            "cargo package".to_owned(),
        )
    };
    let mut shown = components(&profile(&whole)?.claims);
    // The fixture's own source directories are components as well.
    shown.retain(|(.., kind)| kind == "cargo package");
    shown.sort();
    assert_eq!(
        shown,
        [
            folder("api", "payout-api"),
            folder("impl/ledger", "withheld-ledger")
        ]
    );
    assert_eq!(
        components(&profile(&group)?.claims),
        expected_components(&fixture)
    );
    ensure!(
        !serde_json::to_string(&group)?.contains("impl"),
        "{group:?}"
    );
    Ok(())
}

/// What an overview refuses, and what ends its pages.
#[tokio::test]
async fn an_overview_refuses_what_it_cannot_place_and_ends_old_pages() -> Result<()> {
    let (fixture, _service) = payouts().await?;
    let mut paged = overview(&fixture, json!({"focus": "components", "limit": 1}));
    let first = found(&fixture, paged.clone()).await?;
    let token = first.continuation.context("a second page")?;
    let within = |path: &str, folder: Option<usize>| {
        overview(
            &fixture,
            json!({"active_path": match folder {
                Some(folder) => json!({"folder": fixture.indexes[folder], "path": path}),
                None => json!({"path": path}),
            }}),
        )
    };
    let centered = found(&fixture, within("api/Cargo.toml", Some(0))).await?;
    assert_eq!(
        profile(&centered)?
            .subject
            .as_ref()
            .map(|at| at.name.as_str()),
        Some("payout-api")
    );
    let mut resumed_wider = overview(&fixture, json!({"focus": "components", "limit": 2}));
    resumed_wider["continuation"] = json!(token);
    for (request, code) in [
        (within("api/Cargo.toml", None), "location_folder_required"),
        (within("api/absent.rs", Some(0)), "location_not_found"),
        // Published in the folder and outside the group: the same answer.
        (
            within("impl/ledger/Cargo.toml", Some(0)),
            "location_not_found",
        ),
        (resumed_wider, "continuation_mismatch"),
    ] {
        let error = refusal(&fixture, request.clone()).await?;
        assert_eq!(error.code, code, "{request}: {error:?}");
        ensure!(
            !serde_json::to_string(&error)?.contains("impl"),
            "{error:?}"
        );
    }

    // A new publication ends the pages of the old one.
    paged["continuation"] = json!(token);
    publish(&fixture, 1, &[("api/extra.rs", "pub fn extra() {}\n")]).await?;
    assert_eq!(
        refusal(&fixture, paged.clone()).await?.code,
        "stale_continuation"
    );
    paged["context"] = json!(first.context);
    let changed = refusal(&fixture, paged).await?;
    assert_eq!(changed.code, "read_context_changed");
    assert_eq!(
        serde_json::to_value(changed.details)?,
        json!({"kind": "changed", "what": "publication"})
    );
    // The change comes before a working location that is not there, whether the
    // request names its folder or not. With the context of now, the absence is
    // the answer, and so is a path that two folders have.
    let now = found(&fixture, overview(&fixture, json!({})))
        .await?
        .context;
    for (path, folder, code) in [
        ("api/none.rs", Some(1), "location_not_found"),
        ("api/none.rs", None, "location_not_found"),
        ("api/Cargo.toml", None, "location_folder_required"),
    ] {
        let mut asked = within(path, folder);
        for context in [json!(null), json!(now)] {
            asked["context"] = context;
            let plain = refusal(&fixture, asked.clone()).await?;
            assert_eq!(plain.code, code, "{asked}: {plain:?}");
        }
        asked["context"] = json!(first.context);
        let moved = refusal(&fixture, asked.clone()).await?;
        assert_eq!(moved.code, "read_context_changed", "{asked}");
        assert_eq!(
            serde_json::to_value(moved.details)?,
            json!({"kind": "changed", "what": "publication"}),
            "{asked}"
        );
    }
    Ok(())
}

/// A selection that changed is told apart from a working location that is not
/// there, whichever of them refuses first. The third folder holds nothing at
/// the working location, so nobody asks it for the place.
#[tokio::test]
async fn a_missing_working_location_hides_no_change_of_the_selection() -> Result<()> {
    let (fixture, _service) = payouts().await?;
    publish(&fixture, 1, &[("impl/book.rs", "pub fn book() {}\n")]).await?;
    let files = [
        ("api/hidden.rs", "pub fn hidden() {}\n"),
        ("impl/one.rs", "pub fn one() {}\n"),
    ];
    publish(&fixture, 2, &files).await?;
    let three = |second: &'static str| {
        [
            (0, "api", RuleMode::Subtree),
            (1, second, RuleMode::Subtree),
            (2, "impl", RuleMode::Subtree),
        ]
    };
    set_rules(&fixture, 1, 0, &three("api")).await?;
    let asked = |context: &Value, typed: bool| {
        let mut request = overview(&fixture, json!({"active_path": {"path": "api/none.rs"}}));
        request["context"] = context.clone();
        if typed {
            let row = |folder: usize| {
                json!({"mode": "subtree", "at": {
                    "folder": fixture.indexes[folder], "path": "api"}})
            };
            request["locations"] = json!({"include": [row(0), row(1)]});
        }
        request
    };
    let context = async |typed: bool| -> Result<Value> {
        let mut request = asked(&json!(null), typed);
        request["operation"]["input"] = json!({});
        Ok(json!(found(&fixture, request).await?.context))
    };
    let changed = async |request: Value, what: &str| -> Result<()> {
        let error = refusal(&fixture, request.clone()).await?;
        assert_eq!(error.code, "read_context_changed", "{request}: {error:?}");
        assert_eq!(
            serde_json::to_value(error.details)?,
            json!({"kind": "changed", "what": what}),
            "{request}"
        );
        Ok(())
    };
    let (before, typed) = (context(false).await?, context(true).await?);
    for (context, narrow) in [(&json!(null), false), (&before, false), (&typed, true)] {
        let plain = refusal(&fixture, asked(context, narrow)).await?;
        assert_eq!(plain.code, "location_not_found", "{context}: {plain:?}");
    }

    // Only the third folder has a new publication, which the typed selection
    // does not use.
    publish(&fixture, 2, &[("impl/two.rs", "pub fn two() {}\n")]).await?;
    changed(asked(&before, false), "publication").await?;
    let plain = refusal(&fixture, asked(&typed, true)).await?;
    assert_eq!(plain.code, "location_not_found", "{plain:?}");
    let before = context(false).await?;

    // The group loses the place of a typed row. The row refuses with the code
    // of a missing working location, and the selection has changed.
    set_rules(&fixture, 2, 0, &three("impl")).await?;
    changed(asked(&typed, true), "scope").await?;
    changed(asked(&before, false), "scope").await?;
    let plain = refusal(&fixture, asked(&json!(null), true)).await?;
    assert_eq!(plain.code, "location_not_found", "{plain:?}");
    Ok(())
}

/// The fixed scope refusal and nothing else.
fn fixed(error: &EvidenceReadError) {
    assert_eq!(error.code, "scoped_read_unavailable", "{error:?}");
    assert!(
        error.details.is_none() && error.context.is_none() && !error.retryable,
        "{error:?}"
    );
}

/// A finished overview waits for delivery while a publication moves and then
/// while the group loses a folder. The first reply arrives whole and names the
/// publication it read. The second never leaves the service.
#[tokio::test]
async fn a_waiting_overview_survives_a_new_publication_and_not_the_loss_of_access() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    publish(&fixture, 0, &PAYMENTS).await?;
    publish(&fixture, 1, &EXPORTER).await?;
    let request = overview(&fixture, json!({"focus": "components"}));
    let read = async || -> Result<EvidenceReadReply> {
        gate.through(ask(&fixture, request.clone(), LONG))
            .await?
            .map_err(|error| anyhow::anyhow!("the overview was refused: {error:?}"))
    };
    let unchanged = read().await?;
    assert_eq!(unchanged.status.members.len(), 2);

    let moved = gate
        .across(
            ask(&fixture, request.clone(), LONG),
            publish(&fixture, 1, &[("api/late.rs", "pub fn late() {}\n")]),
        )
        .await?
        .map_err(|error| anyhow::anyhow!("a new publication refused the answer: {error:?}"))?;
    assert_eq!(moved.context, unchanged.context);
    assert_eq!(profile(&moved)?.claims, profile(&unchanged)?.claims);
    assert_ne!(read().await?.context, unchanged.context);

    let narrowed = gate
        .across(
            ask(&fixture, request.clone(), LONG),
            set_rules(&fixture, 1, 0, &[(0, "api", RuleMode::Subtree)]),
        )
        .await?;
    fixed(&narrowed.err().context("a lost folder was delivered")?);
    // The next read starts from the group as it is now.
    let after = read().await?;
    assert_eq!(after.status.members.len(), 1);
    ensure!(!serde_json::to_string(&after)?.contains("export-api"));
    Ok(())
}

/// A folder of the group that was never indexed. The overview answers for the
/// other one, bounds every total and tells the owner why. A working location
/// in the new folder is refused, because its first publication may bring it.
#[tokio::test]
async fn an_overview_names_the_folder_that_has_no_index() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    publish(&fixture, 0, &PAYMENTS).await?;
    let new = fixture.indexes[1];
    let missing =
        json!([{"reason": "member_unavailable", "index_id": new, "cause": "not_indexed"}]);
    for input in [
        json!({"limit": 32}),
        json!({"focus": "components", "limit": 32}),
        json!({"brief": true}),
    ] {
        let reply = found(&fixture, overview(&fixture, input.clone())).await?;
        let status = serde_json::to_value(&reply.status)?;
        assert_eq!(status["coverage_gaps"], missing, "{input}");
        assert_eq!(status["index_freshness"], "unknown");
        assert_eq!(status["members"].as_array().map(Vec::len), Some(1));
        assert_eq!(reply.continuation, None);
        let page = profile(&reply)?;
        assert_eq!(page.member_total, ResultTotal::Exact { count: 2 });
        assert_eq!(components(&page.claims).len(), 1);
        let total = page
            .sections
            .iter()
            .find(|total| total.section == ProfileFocus::Components)
            .context("Components")?;
        assert_eq!(total.total, ResultTotal::AtLeast { count: 1 });
    }

    // The new folder alone: nothing to show, and the same reason.
    let mut alone = overview(&fixture, json!({}));
    alone["base"]["name"] = json!(new);
    let reply = found(&fixture, alone.clone()).await?;
    let status = serde_json::to_value(&reply.status)?;
    assert_eq!(status["members"], json!([]));
    assert_eq!(status["coverage_gaps"], missing);
    assert_eq!(status["index_freshness"], "unknown");
    assert!(profile(&reply)?.claims.is_empty());

    alone["operation"]["input"] = json!({"active_path": {"path": "api/Cargo.toml"}});
    fixed(&refusal(&fixture, alone).await?);
    Ok(())
}

/// The public `airk overview` prints one real reply as text, Markdown and
/// JSON, and a briefing within its budget. Each has the native claims.
#[tokio::test]
async fn the_public_command_prints_a_real_overview_in_every_format() -> Result<()> {
    let (fixture, _service) = payouts().await?;
    let native = found(&fixture, overview(&fixture, json!({}))).await?;
    let native = profile(&native)?;
    let run = async |options: &[&str]| -> Result<String> {
        let scope = ["overview", "--in", "group:Fictional Project 0"];
        let output = public(&fixture, &[&scope[..], options].concat()).await?;
        let stderr = String::from_utf8(output.stderr)?;
        ensure!(output.status.success(), "{options:?}: {stderr}");
        assert_eq!(stderr, "", "{options:?}");
        let stdout = String::from_utf8(output.stdout)?;
        for withheld in ["withheld", "impl", "7.7.7"] {
            ensure!(!stdout.contains(withheld), "{withheld} is named: {stdout}");
        }
        Ok(stdout)
    };
    let data = |stdout: &str| -> Result<Value> {
        let mut document: Value = serde_json::from_str(stdout)?;
        assert_eq!(document["command"], "overview");
        assert_eq!(document["ok"], true);
        Ok(document["data"].take())
    };

    let printed = data(&run(&["--json"]).await?)?;
    let expected = serde_json::to_value(native)?;
    for (name, value) in expected.as_object().context("an object")? {
        assert_eq!(printed.get(name), Some(value), "{name}");
    }

    let text = run(&[]).await?;
    ensure!(
        text.starts_with("AIRK overview\nScope       group:Fictional Project 0\n"),
        "{text}"
    );
    let markdown = run(&["--markdown"]).await?;
    ensure!(
        markdown.starts_with("### AIRK overview\n\n- Scope: `group:Fictional Project 0`\n"),
        "{markdown}"
    );
    assert_eq!(
        markdown.matches("\n**Claim ").count(),
        native.claims.len(),
        "{markdown}"
    );
    let components = "Components (2 on this page)\n";
    ensure!(text.contains(&format!("\n{components}")), "{text}");
    ensure!(
        markdown.contains(&format!("\n#### {components}")),
        "{markdown}"
    );
    for name in ["payout-api", "export-api"] {
        ensure!(text.contains(&format!(". {name} (component at ")), "{text}");
        ensure!(
            markdown.contains(&format!("** `{name}` (component at `")),
            "{markdown}"
        );
    }
    let outside = "depends on a target outside the selection (not named)\n";
    ensure!(
        text.contains(outside) && markdown.contains(outside),
        "{text}"
    );

    // The follow-up names the service and the group as a shell reads them.
    let focused = run(&["--focus", "components"]).await?;
    let back = format!(
        "\nBack        airk --service-runtime-dir '{}' overview --in 'group:Fictional Project 0'\n",
        fixture.control.display()
    );
    ensure!(focused.contains(&back), "{back}\nin\n{focused}");

    ensure!(run(&["--brief"]).await?.starts_with("AIRK briefing\n"));
    let brief = data(&run(&["--brief", "--json"]).await?)?;
    assert_eq!(brief["schema"], "airk.profile/1");
    let length = serde_json::to_string(&brief)?.len();
    ensure!(length <= 4_096, "the briefing prints {length} bytes");
    Ok(())
}

#[tokio::test]
async fn public_overview_at_dot_names_the_folder_root_for_a_component_only_tree() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, false)?;
    let root = Path::new(&fixture.registrations[0].root);
    for directory in ["private", "api-other"] {
        let directory = root.join(directory);
        fs::remove_file(directory.join("policy.md"))?;
        fs::remove_dir(directory)?;
    }
    let _service = fixture.start().await?;
    publish(
        &fixture,
        0,
        &[
            ("api/Cargo.toml", "[package]\nname = \"root-api\"\n"),
            ("impl/Cargo.toml", "[package]\nname = \"root-worker\"\n"),
        ],
    )
    .await?;

    let folder = format!("folder:{}", fixture.indexes[0]);
    let options = ["overview", "--in", &folder, "--at", ".", "--json"];
    let output = public(&fixture, &options).await?;
    let data = common::ctl::data(&output)?;
    assert_eq!(data["schema"], "airk.profile/1");
    assert_eq!(data["subject"]["kind"], "folder", "{data}");
    assert_eq!(data["subject"]["name"], "combined0", "{data}");
    assert_eq!(data["subject"]["at"]["index_id"], json!(fixture.indexes[0]));
    assert_eq!(data["subject"]["at"]["path"], "");
    assert_eq!(
        data["subject"]["at"]["source_root_id"],
        json!(location(&fixture, 0, "").source_root_id)
    );
    assert_eq!(data["claims"], json!([]), "{data}");

    // No component owns the source root itself. Without the active location,
    // the same live publication proves the two components beneath that root.
    let output = public(&fixture, &["overview", "--in", &folder, "--json"]).await?;
    let whole = common::ctl::data(&output)?;
    let claims: Vec<Claim> = serde_json::from_value(whole["claims"].clone())?;
    let mut actual = components(&claims);
    actual.sort_unstable();
    assert_eq!(
        actual,
        [
            (
                fixture.indexes[0],
                "api".into(),
                "root-api".into(),
                "cargo package".into()
            ),
            (
                fixture.indexes[0],
                "impl".into(),
                "root-worker".into(),
                "cargo package".into()
            ),
        ]
    );
    Ok(())
}
