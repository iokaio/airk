// SPDX-License-Identifier: Apache-2.0
//! T07 step 8: Find, Read and the folder tree through a running service, a
//! real worker and the protected pipe.
//!
//! The fixture's groups: group 0 holds `api` of folders 0 and 1, group 1
//! holds `impl` of folder 0, and group 2 holds folder 2 whole. Every
//! expectation is written out from the files that a test saves.
use super::{
    super::*,
    evidence_delivery::{Gate, apply, ask, attempt},
};
use airk_core::{
    catalog_management::{CatalogEntity, CatalogItem, CatalogOperation},
    evidence_read::{
        ErrorDetails, EvidenceReadError, EvidenceReadReply, EvidenceResult, ReadOutput,
        SearchOutput,
    },
    group_rules::{GroupRuleDraft, RuleMode},
    index_catalog::CatalogRevision,
    location_selection::Location,
    location_tree::LocationTreeReply,
    result_page::{HitKind, ResultCategory, ResultTotal},
};

const LONG: Duration = Duration::from_secs(60);

/// Write files below one folder and publish them.
pub(super) async fn publish(
    fixture: &Fixture,
    folder: usize,
    files: &[(&str, &str)],
) -> Result<()> {
    let root = Path::new(&fixture.registrations[folder].root);
    for (path, text) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().context("a file below the root")?)?;
        fs::write(path, text)?;
    }
    fixture_pause(fixture, folder, false).await?;
    fixture_job(fixture, folder, airk_core::service::JobKind::Index).await?;
    fixture_pause(fixture, folder, true).await
}

pub(super) async fn found(fixture: &Fixture, request: Value) -> Result<EvidenceReadReply> {
    ask(fixture, request.clone(), LONG)
        .await?
        .map_err(|error| anyhow::anyhow!("{request} refused: {error:?}"))
}

pub(super) async fn refusal(fixture: &Fixture, request: Value) -> Result<EvidenceReadError> {
    match ask(fixture, request.clone(), LONG).await? {
        Ok(_) => anyhow::bail!("{request} was answered"),
        Err(error) => Ok(error),
    }
}

fn search(reply: &EvidenceReadReply) -> Result<&SearchOutput> {
    match &reply.result {
        EvidenceResult::Search(output) => Ok(output),
        _ => anyhow::bail!("a search returned another operation's output"),
    }
}

fn paths(reply: &EvidenceReadReply) -> Result<Vec<String>> {
    Ok(search(reply)?
        .results
        .iter()
        .map(|result| result.path.clone())
        .collect())
}

pub(super) fn location(fixture: &Fixture, folder: usize, path: &str) -> Location {
    Location {
        index_id: fixture.indexes[folder],
        source_root_id: SourceRootId::from_identity(Incarnation::from_bytes(
            [50 + folder as u8; 16],
        )),
        path: path.into(),
    }
}

/// Replace the rules of one group.
pub(super) async fn set_rules(
    fixture: &Fixture,
    request: u8,
    group: usize,
    rules: &[(usize, &str, RuleMode)],
) -> Result<()> {
    let id = fixture.projects[group];
    let mut registry = ServiceRegistry::open_saved(&fixture.control)?;
    let Some(CatalogItem::Project(project)) = registry
        .catalog_detail(&CatalogEntity::Project { id }, None)?
        .item
    else {
        anyhow::bail!("fixture group absent");
    };
    drop(registry);
    apply(
        fixture,
        request,
        CatalogOperation::SetGroupRules {
            id,
            expected_scope_revision: project.scope_revision,
            rules: rules
                .iter()
                .map(|(folder, path, mode)| GroupRuleDraft {
                    at: location(fixture, *folder, path),
                    mode: *mode,
                })
                .collect(),
        },
    )
    .await
}

/// Three files that each define `wb_page`, one definition each.
pub(super) const PAGES: [(&str, &str); 3] = [
    ("api/page_a.rs", "pub fn wb_page() -> i32 { 1 }\n"),
    ("api/page_b.rs", "pub fn wb_page() -> i32 { 2 }\n"),
    ("svc/page_c.rs", "pub fn wb_page() -> i32 { 3 }\n"),
];

fn pages(limit: u32) -> Value {
    json!({"op":"search","input":{
        "query":"wb_page","kind":"definition","order":"path","limit":limit}})
}

/// One search finds the code and the documents of a word. Each order holds
/// the same results, and the pages of one result join into the whole.
#[tokio::test]
async fn one_search_finds_code_and_documents_and_its_pages_join() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    publish(
        &fixture,
        2,
        &[
            ("api/payouts.rs", "pub fn payouts() -> i32 { 1 }\n"),
            ("docs/payouts.md", "# Payouts\n\nHow payouts settle.\n"),
        ],
    )
    .await?;
    let ask = |order: &str, limit: u32| {
        json!({
            "base": {"kind":"named","name":fixture.projects[2]},
            "operation": {"op":"search","input":{"query":"payouts","order":order,"limit":limit}},
        })
    };
    let whole = found(&fixture, ask("best", 32)).await?;
    assert_eq!(whole.status.scope, "group:Fictional Project 2");
    assert_eq!(whole.status.members.len(), 1);
    assert_eq!(whole.status.members[0].index_id, fixture.indexes[2]);
    let results = &search(&whole)?.results;
    let distinct: std::collections::BTreeSet<_> = results
        .iter()
        .map(|result| (result.path.as_str(), result.category))
        .collect();
    assert_eq!(
        distinct,
        [
            ("api/payouts.rs", ResultCategory::Code),
            ("docs/payouts.md", ResultCategory::Documents),
        ]
        .into()
    );
    // The definition is the most relevant result.
    assert_eq!(results[0].path, "api/payouts.rs");
    assert_eq!(results[0].hit, HitKind::Definition);
    let count = results.len() as u64;
    assert_eq!(search(&whole)?.total, ResultTotal::Exact { count });
    assert_eq!(whole.continuation, None);

    for (order, first) in [
        ("code_first", ResultCategory::Code),
        ("documents_first", ResultCategory::Documents),
    ] {
        let reply = found(&fixture, ask(order, 32)).await?;
        let output = search(&reply)?;
        assert_eq!(output.results[0].category, first, "{order}");
        assert_eq!(output.total, ResultTotal::Exact { count }, "{order}");
    }

    let mut request = ask("best", 1);
    let mut joined = Vec::new();
    loop {
        let page = found(&fixture, request.clone()).await?;
        assert_eq!(search(&page)?.total, ResultTotal::Exact { count });
        joined.extend(search(&page)?.results.clone());
        let Some(token) = page.continuation else {
            break;
        };
        ensure!(joined.len() < 100, "the pages do not end");
        request["continuation"] = json!(token);
        request["context"] = json!(page.context);
    }
    let key = |result: &airk_core::evidence_read::SearchResult| {
        (result.path.clone(), result.hit, result.text.clone())
    };
    assert_eq!(
        joined.iter().map(key).collect::<Vec<_>>(),
        results.iter().map(key).collect::<Vec<_>>()
    );
    Ok(())
}

/// What changes between two pages: the repository that an inclusion stops at,
/// and the rules of the group. Each makes the token stale and changes the
/// context that the first page named.
#[tokio::test]
async fn a_removed_boundary_or_an_edited_group_ends_the_page_sequence() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let git = Path::new(&fixture.registrations[2].root).join("svc/.git");
    fs::create_dir_all(&git)?;
    fs::write(git.join("HEAD"), "ref: refs/heads/main\n")?;
    publish(&fixture, 2, &PAGES).await?;
    publish(
        &fixture,
        2,
        &[("svc/page_d.rs", "pub fn wb_page() -> i32 { 4 }\n")],
    )
    .await?;

    // The repository alone: its two files, one on each page.
    let mut repository = json!({
        "base": {"kind":"named","name":fixture.indexes[2]},
        "locations": {"include":[{"mode":"repository","at":{"path":"svc"}}]},
        "operation": pages(1),
    });
    let first = found(&fixture, repository.clone()).await?;
    assert_eq!(paths(&first)?, ["svc/page_c.rs"]);
    assert_eq!(search(&first)?.total, ResultTotal::Exact { count: 2 });
    let token = first.continuation.context("a second page")?;
    repository["continuation"] = json!(token);
    let second = found(&fixture, repository.clone()).await?;
    assert_eq!(paths(&second)?, ["svc/page_d.rs"]);
    assert_eq!(second.continuation, None);

    // A group, narrowed by its edited rules.
    let mut group = json!({
        "base": {"kind":"named","name":fixture.projects[2]},
        "operation": pages(1),
    });
    let first = found(&fixture, group.clone()).await?;
    assert_eq!(paths(&first)?, ["api/page_a.rs"]);
    assert_eq!(search(&first)?.total, ResultTotal::Exact { count: 4 });
    let context = json!(first.context);
    set_rules(
        &fixture,
        1,
        2,
        &[(2, "", RuleMode::Subtree), (2, "api", RuleMode::Exclude)],
    )
    .await?;
    group["continuation"] = json!(first.continuation.context("a second page")?);
    assert_eq!(
        refusal(&fixture, group.clone()).await?.code,
        "stale_continuation"
    );
    group["context"] = context;
    let changed = refusal(&fixture, group.clone()).await?;
    assert_eq!(changed.code, "read_context_changed");
    assert_eq!(
        serde_json::to_value(changed.details)?,
        json!({"kind":"changed","what":"scope"})
    );
    // Started again, the group no longer holds what it now leaves out.
    let fields = group.as_object_mut().context("request object")?;
    fields.remove("continuation");
    fields.remove("context");
    let again = found(&fixture, group).await?;
    assert_eq!(paths(&again)?, ["svc/page_c.rs"]);
    assert_eq!(search(&again)?.total, ResultTotal::Exact { count: 2 });

    // Without its marker, the directory is no repository any more.
    fs::remove_dir_all(&git)?;
    publish(
        &fixture,
        2,
        &[("svc/notes.md", "No longer a repository.\n")],
    )
    .await?;
    assert_eq!(
        refusal(&fixture, repository.clone()).await?.code,
        "stale_continuation"
    );
    let mut restarted = repository.clone();
    restarted
        .as_object_mut()
        .context("request object")?
        .remove("continuation");
    assert_eq!(
        refusal(&fixture, restarted).await?.code,
        "repository_not_found"
    );
    repository["locations"]["include"][0]["mode"] = json!("subtree");
    assert_eq!(
        refusal(&fixture, repository.clone()).await?.code,
        "continuation_mismatch"
    );
    Ok(())
}

/// An agent's own page sequence ends when the owner withholds a location, and
/// files behind that exclusion change neither its results nor its total.
#[tokio::test]
async fn an_agent_never_learns_of_withheld_matches() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    publish(&fixture, 2, &PAGES).await?;
    let open = open_selection(&[&fixture.indexes[2].to_string()], &[]);
    let find = json!({"query":"wb_page","kind":"definition","limit":2});
    let read = async |arguments: &Value| -> Result<Value> {
        pipe_read(&fixture, open.clone(), "search", arguments)
            .await?
            .map_err(|refused| anyhow::anyhow!("{refused}"))
    };
    let first = read(&find).await?;
    assert_eq!(
        first["structuredContent"]["result"]["output"]["total"],
        json!({"kind":"exact","count":3}),
        "{first}"
    );
    let mut resumed = find.clone();
    resumed["continuation"] = first["structuredContent"]["continuation"].clone();
    ensure!(resumed["continuation"].is_string(), "{first}");

    apply(
        &fixture,
        1,
        CatalogOperation::SetAgentAvailability {
            id: fixture.indexes[2],
            expected_revision: Some(CatalogRevision::INITIAL),
            enabled: true,
            exclusions: vec![location(&fixture, 2, "private")],
        },
    )
    .await?;
    let revoked = read(&resumed).await?;
    assert_eq!(
        revoked["structuredContent"]["error"]["code"], "stale_continuation",
        "{revoked}"
    );

    let mut all = find.clone();
    all["limit"] = json!(32);
    let shown = |reply: &Value| -> Result<(Vec<Value>, Value)> {
        let body = &reply["structuredContent"];
        let results = body["result"]["output"]["results"]
            .as_array()
            .with_context(|| format!("agent results: {reply}"))?;
        Ok((
            results
                .iter()
                .map(|result| json!([result["path"], result["definition"]["name"]]))
                .collect(),
            body["result"]["output"]["total"].clone(),
        ))
    };
    // Two anonymous gaps say only that something is withheld, and that files of
    // an unsupported format may be there. They stay the same whatever the
    // withheld directory holds.
    let gaps = json!([
        {"reason":"unsupported_format","index_id":fixture.indexes[2]},
        {"reason":"restricted"},
    ]);
    let first = read(&all).await?;
    assert_eq!(
        first["structuredContent"]["status"]["coverage_gaps"], gaps,
        "{first}"
    );
    let before = shown(&first)?;
    assert_eq!(before.1, json!({"kind":"exact","count":3}));
    publish(
        &fixture,
        2,
        &[
            ("private/page_0.rs", "pub fn wb_page() -> i32 { 0 }\n"),
            ("private/wb_page.rs", "pub fn wb_page() -> i32 { 9 }\n"),
            ("private/wb_page.unsupported", "wb_page\n"),
        ],
    )
    .await?;
    let after = read(&all).await?;
    assert_eq!(shown(&after)?, before);
    assert!(!after.to_string().contains("private"), "{after}");
    assert_eq!(
        after["structuredContent"]["status"]["coverage_gaps"], gaps,
        "{after}"
    );
    // The owner still finds all five.
    let owner = found(
        &fixture,
        json!({"base":{"kind":"named","name":fixture.indexes[2]},"operation":pages(32)}),
    )
    .await?;
    assert_eq!(search(&owner)?.total, ResultTotal::Exact { count: 5 });
    Ok(())
}

/// The refusals of a selection, a page token and a refresh, as the owner sees
/// them. `group_review_required` and `read_attempt_expired` have cases of
/// their own, here and in the delivery tests.
#[tokio::test]
async fn each_refusal_reaches_the_owner_with_its_own_code() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    publish(&fixture, 2, &PAGES).await?;
    let folder = |n: usize| json!({"kind":"named","name":fixture.indexes[n]});
    let group = |n: usize| json!({"kind":"named","name":fixture.projects[n]});
    let include = |path: &str, mode: &str| json!({"include":[{"mode":mode,"at":{"path":path}}]});
    let token = found(&fixture, json!({"base":folder(2),"operation":pages(1)}))
        .await?
        .continuation
        .context("a second page")?;
    // One entry of a finished refresh. No job of this service has the ID.
    let refreshed = |n: usize| {
        json!({
            "index_id": fixture.indexes[n],
            "job_id": "55".repeat(32),
            "attempt": 1,
            "publication": "airk-r1:44444444444444444444444444444444:7:5555555555555555555555555555555555555555555555555555555555555555",
        })
    };
    for (request, code) in [
        (
            json!({"base":{"kind":"named","name":"Nowhere"}}),
            "scope_name_unknown",
        ),
        (
            json!({"base":{"kind":"workspace","path":fixture.owner.path()}}),
            "scope_required",
        ),
        (
            json!({"base":group(0),"locations":{"include":[
                {"mode":"subtree","at":{"folder":"Nowhere","path":"api"}}]}}),
            "scope_name_unknown",
        ),
        (
            json!({"base":folder(2),"locations":include("absent", "subtree")}),
            "location_not_found",
        ),
        // `impl` is in the folder and outside the group.
        (
            json!({"base":group(0),"locations":{"include":[
                {"mode":"subtree","at":{"folder":fixture.indexes[0],"path":"impl"}}]}}),
            "location_not_found",
        ),
        (
            json!({"base":group(0),"locations":include("api", "subtree")}),
            "location_folder_required",
        ),
        (
            json!({"base":folder(2),"locations":include("api", "repository")}),
            "repository_not_found",
        ),
        (
            json!({"base":folder(2),"locations":{
                "include":[{"mode":"subtree","at":{"path":"api"}}],"exclude":[{"path":"api"}]}}),
            "selection_empty",
        ),
        (
            json!({"base":folder(2),"continuation":"p_zz"}),
            "continuation_invalid",
        ),
        // The same folder, spelled another way, is another request.
        (
            json!({"base":{"kind":"named","name":"folder:combined2"},"continuation":token}),
            "continuation_mismatch",
        ),
        // A refresh covers whole folders. This group holds only a part.
        (
            json!({"base":group(0),"refresh":[refreshed(0), refreshed(1)]}),
            "invalid_arguments",
        ),
        // It names the folder that the read is about.
        (
            json!({"base":folder(2),"refresh":[refreshed(0)]}),
            "invalid_arguments",
        ),
        // Its job must have run for that folder.
        (
            json!({"base":folder(2),"refresh":[refreshed(2)]}),
            "invalid_arguments",
        ),
        (
            json!({"base":folder(2),"operation":{"op":"read","input":{"path":"api/absent.rs"}}}),
            "location_not_found",
        ),
        (
            json!({"base":folder(2),"operation":{"op":"read","input":{
                "path":"api/policy.md","lines":{"start":1,"end":1},"phrase":"Original"}}}),
            "invalid_arguments",
        ),
    ] {
        let mut request = request;
        if request.get("operation").is_none() {
            request["operation"] = pages(1);
        }
        let error = refusal(&fixture, request.clone()).await?;
        assert_eq!(error.code, code, "{request}: {error:?}");
        assert!(!error.retryable, "{request}: {error:?}");
        if code == "location_folder_required" {
            assert_eq!(
                error.details,
                Some(ErrorDetails::Candidates {
                    names: vec![
                        format!("folder:{}", fixture.indexes[0]),
                        format!("folder:{}", fixture.indexes[1]),
                    ]
                })
            );
        }
    }

    // A folder and a group of the same name.
    let mut registry = ServiceRegistry::open_saved(&fixture.control)?;
    let Some(CatalogItem::Project(project)) = registry
        .catalog_detail(
            &CatalogEntity::Project {
                id: fixture.projects[1],
            },
            None,
        )?
        .item
    else {
        anyhow::bail!("fixture group absent");
    };
    drop(registry);
    apply(
        &fixture,
        1,
        CatalogOperation::RenameProject {
            id: fixture.projects[1],
            expected_definition_revision: project.definition_revision,
            name: "combined2".into(),
        },
    )
    .await?;
    let ambiguous = refusal(
        &fixture,
        json!({"base":{"kind":"named","name":"combined2"},"operation":pages(1)}),
    )
    .await?;
    assert_eq!(ambiguous.code, "scope_name_ambiguous");
    assert_eq!(
        ambiguous.details,
        Some(ErrorDetails::Candidates {
            names: vec![
                format!("folder:{}", fixture.indexes[2]),
                format!("group:{}", fixture.projects[1]),
            ]
        })
    );
    Ok(())
}

/// A long document takes several pages, which join into its text.
#[tokio::test]
async fn a_documents_pages_join_over_the_pipe() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let long: String = (1..=4000)
        .map(|line| format!("Requirement {line} of the settlement plan.\n"))
        .collect();
    publish(&fixture, 2, &[("docs/plan.md", &long)]).await?;
    let mut request = json!({
        "base": {"kind":"named","name":fixture.projects[2]},
        "operation": {"op":"read","input":{"path":"docs/plan.md"}},
    });
    let mut joined = String::new();
    let mut pages = 0;
    loop {
        pages += 1;
        ensure!(pages <= 100, "the pages do not end");
        let reply = found(&fixture, request.clone()).await?;
        let EvidenceResult::Read(output) = &reply.result else {
            anyhow::bail!("a read replied with results");
        };
        let ReadOutput::Document(document) = output.as_ref() else {
            anyhow::bail!("a document was read as code");
        };
        assert_eq!(document.path, "docs/plan.md");
        let text: String = serde_json::to_value(&document.locations)?
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| row["text"].as_str())
            .collect();
        ensure!(!text.is_empty(), "page {pages} is empty");
        joined.push_str(&text);
        assert!(long.starts_with(&joined), "page {pages} must join");
        let Some(token) = reply.continuation else {
            break;
        };
        request["continuation"] = json!(token);
    }
    ensure!(pages > 1, "the document fits one page");
    // The lines that a citation names open as lines.
    let lines = json!({
        "base": {"kind":"named","name":fixture.projects[2]},
        "operation": {"op":"read","input":{"path":"docs/plan.md","lines":{"start":2,"end":3}}},
    });
    let reply = found(&fixture, lines).await?;
    let EvidenceResult::Read(output) = &reply.result else {
        anyhow::bail!("a read replied with results");
    };
    let ReadOutput::Code(cited) = output.as_ref() else {
        anyhow::bail!("lines were read as a document");
    };
    assert_eq!(
        cited.text,
        "Requirement 2 of the settlement plan.\nRequirement 3 of the settlement plan."
    );
    assert_eq!(reply.continuation, None);
    Ok(())
}

/// A document's page token belongs to the whole request: the same request goes
/// on, and another selector, limit or publication starts again, in the
/// guidance the document reader has always given.
#[tokio::test]
async fn a_documents_token_holds_only_for_its_own_request_and_publication() -> Result<()> {
    const STALE: &str =
        "The document or continuation is stale. Refresh the index or restart the read.";
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let long: String = (1..=4000)
        .map(|line| format!("Requirement {line} of the settlement plan.\n"))
        .collect();
    publish(&fixture, 2, &[("docs/plan.md", &long)]).await?;
    // The smallest reply that a read may ask for, with full detail.
    let limit = airk_core::evidence_read::MIN_REPLY_BYTES;
    let request = json!({
        "base": {"kind":"named","name":fixture.projects[2]},
        "operation": {"op":"read","input":{"path":"docs/plan.md","detail":true}},
        "limits": {"max_bytes":limit},
    });
    let first = found(&fixture, request.clone()).await?;
    let size = serde_json::to_vec(&first)?.len() as u64;
    assert!(size <= limit, "a page of {size} bytes");
    let mut resumed = request.clone();
    resumed["continuation"] = json!(first.continuation.as_ref().context("a second page")?);
    let second = found(&fixture, resumed.clone()).await?;
    let size = serde_json::to_vec(&second)?.len() as u64;
    assert!(size <= limit, "a page of {size} bytes");
    assert_eq!(second.context, first.context);
    // A new connection goes on where the page ended: together the pages are the
    // beginning of the document, without a gap or a repeated excerpt.
    let text = |reply: &EvidenceReadReply| -> Result<String> {
        let EvidenceResult::Read(output) = &reply.result else {
            anyhow::bail!("not a read");
        };
        let ReadOutput::Document(document) = output.as_ref() else {
            anyhow::bail!("not a document");
        };
        ensure!(!document.locations.is_empty(), "an empty page");
        Ok(document
            .locations
            .iter()
            .map(|excerpt| excerpt.text.as_str())
            .collect())
    };
    let compact = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let (one, two) = (compact(&text(&first)?), compact(&text(&second)?));
    let whole = compact(&long);
    let rest = whole
        .strip_prefix(&one)
        .context("the first page is not the beginning")?;
    assert!(
        compact(rest).starts_with(&two),
        "the second page does not follow the first"
    );
    // The same token again is the same page.
    let again = found(&fixture, resumed.clone()).await?;
    assert_eq!(compact(&text(&again)?), two);

    let mut folder = resumed.clone();
    folder["base"]["name"] = json!(fixture.indexes[2]);
    let mut qualified = resumed.clone();
    qualified["operation"]["input"]["folder"] = json!(fixture.indexes[2]);
    let mut wider = resumed.clone();
    wider["limits"]["max_bytes"] = json!(limit * 2);
    for changed in [folder, qualified, wider] {
        let error = refusal(&fixture, changed.clone()).await?;
        assert_eq!(
            (error.code.as_str(), error.message.as_str()),
            ("stale", STALE),
            "{changed}"
        );
    }

    let open = open_selection(&[&fixture.indexes[2].to_string()], &[]);
    let mut arguments = json!({"path":"docs/plan.md"});
    let opened = pipe_read(&fixture, open.clone(), "read_source", &arguments)
        .await?
        .map_err(|refused| anyhow::anyhow!("{refused}"))?;
    arguments["continuation"] = opened["structuredContent"]["continuation"].clone();
    ensure!(arguments["continuation"].is_string(), "{opened}");
    publish(
        &fixture,
        2,
        &[("docs/plan.md", &format!("Revised.\n{long}"))],
    )
    .await?;
    let error = refusal(&fixture, resumed).await?;
    assert_eq!(
        (error.code.as_str(), error.message.as_str()),
        ("stale", STALE)
    );
    let legacy = pipe_read(&fixture, open, "read_source", &arguments)
        .await?
        .map_err(|refused| anyhow::anyhow!("{refused}"))?;
    let error = &legacy["structuredContent"]["error"];
    assert_eq!(
        (&error["code"], &error["message"]),
        (&json!("stale"), &json!(STALE)),
        "{legacy}"
    );
    Ok(())
}

/// What an agent learns of a selection it may not read is one refusal,
/// whatever the reason, and a group named beside its own folder keeps its
/// rules.
#[tokio::test]
async fn an_agents_open_selection_hides_why_and_keeps_group_rules() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    publish(&fixture, 2, &PAGES).await?;
    let find = json!({"query":"wb_page","kind":"definition","limit":32});
    let read = async |indexes: &[&str], groups: &[&str], arguments: &Value| -> Result<Value> {
        pipe_read(
            &fixture,
            open_selection(indexes, groups),
            "search",
            arguments,
        )
        .await?
        .map_err(|refused| anyhow::anyhow!("{refused}"))
    };
    let (folder, group) = (
        fixture.indexes[2].to_string(),
        fixture.projects[2].to_string(),
    );
    let shown = |reply: &Value| -> Vec<String> {
        reply["structuredContent"]["result"]["output"]["results"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|result| result["path"].as_str().map(str::to_owned))
            .collect()
    };
    set_rules(
        &fixture,
        1,
        2,
        &[(2, "", RuleMode::Subtree), (2, "api", RuleMode::Exclude)],
    )
    .await?;
    let both = read(&[], &[&group], &find).await?;
    assert_eq!(shown(&both), ["svc/page_c.rs"], "{both}");

    // A stored owner context is outside the agent tool's accepted arguments.
    let mut again = find.clone();
    again["context"] = json!({"publications":[]});
    let rejected = read(&[], &[&group], &again).await?;
    assert_eq!(
        rejected["structuredContent"]["error"]["code"],
        "invalid_arguments"
    );

    // A name that is unknown, and one of a folder that the owner switched off.
    let unknown = read(&["Nowhere"], &[], &find).await?;
    apply(
        &fixture,
        2,
        CatalogOperation::SetAgentAvailability {
            id: fixture.indexes[2],
            expected_revision: Some(CatalogRevision::INITIAL),
            enabled: false,
            exclusions: Vec::new(),
        },
    )
    .await?;
    let off = read(&[&folder], &[], &find).await?;
    assert_eq!(off["isError"], true, "{off}");
    assert_eq!(off, unknown);
    assert_eq!(read(&[], &[&group], &find).await?, unknown);
    Ok(())
}

/// A folder whose worker used up its starts. Alone it answers with the public
/// code and what to do, and beside a folder that answers it is only a gap.
#[tokio::test]
async fn a_worker_that_cannot_start_says_so_and_leaves_the_others_their_rows() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let (stuck, group) = (fixture.indexes[0], fixture.projects[2]);
    let engine = airk_cli::runtime_pair::engine_identity_at(&fixture.candidate)?;
    {
        let binding = fixture.registrations[0].binding.to_string();
        let namespace = ServiceRegistry::open_saved(&fixture.control)?.incarnation()?;
        let mut registry = ServiceRegistry::open(&fixture.control, namespace)?;
        for attempt in 1..=3 {
            registry.recovery_failed(&binding, engine, attempt)?;
        }
    }
    let _service = fixture.start().await?;
    publish(&fixture, 2, &PAGES).await?;
    let one = json!({"kind":"named","name":stuck});
    let api = json!({"include":[{"mode":"subtree","at":{"path":"api"}}]});
    let file = json!({"op":"read","input":{"path":"api/probe.rs"}});
    for request in [
        json!({"base":one,"operation":pages(8)}),
        json!({"base":one,"operation":pages(8),"locations":api}),
        json!({"base":one,"operation":file}),
    ] {
        let error = refusal(&fixture, request.clone()).await?;
        assert_eq!(
            serde_json::to_value(&error)?,
            json!({"code":"worker_start_exhausted","retryable":false,
                "message":"Restore access to the folder and its index storage, then use Restart project to retry. If the worker still fails to start, review its startup log."}),
            "{request}"
        );
    }
    let input = json!({"depth":2,"limit":100});
    for request in [
        json!({"base":one,"input":input}),
        json!({"base":one,"input":input,"locations":api}),
    ] {
        let refused = tree(&fixture, request.clone()).await?.err();
        assert_eq!(
            refused.as_deref(),
            Some("worker_start_exhausted"),
            "{request}"
        );
    }

    let alone = found(
        &fixture,
        json!({"base":{"kind":"named","name":group},"operation":pages(8)}),
    )
    .await?;
    set_rules(
        &fixture,
        1,
        2,
        &[(0, "api", RuleMode::Subtree), (2, "", RuleMode::Subtree)],
    )
    .await?;
    let both = found(
        &fixture,
        json!({"base":{"kind":"named","name":group},"operation":pages(8)}),
    )
    .await?;
    assert!(!paths(&alone)?.is_empty());
    assert_eq!(paths(&both)?, paths(&alone)?);
    assert_eq!(
        serde_json::to_value(&both.status)?["coverage_gaps"],
        json!([{"reason":"member_unavailable","index_id":stuck}])
    );
    Ok(())
}

/// Holds the start of one folder's worker as a call to the system that does not
/// return. The real worker opens its own ownership file first of all, and a batch
/// lock on that file makes Windows wait with the open until this value is gone.
/// Nothing in the service knows about it.
struct HeldStart {
    file: fs::File,
    wait: Box<windows_sys::Win32::System::IO::OVERLAPPED>,
}
impl HeldStart {
    fn new(fixture: &Fixture, folder: usize) -> Result<Self> {
        let binding = fixture.registrations[folder].binding;
        Self::at(&fixture.control.join(format!("worker-1.4-{binding}.lock")))
    }

    /// The service itself opens the ownership file when a third start failed. A
    /// lock file of the index is opened by the worker alone, later in its start.
    fn in_index(fixture: &Fixture, folder: usize) -> Result<Self> {
        let saved = &fixture.registrations[folder];
        let index = Path::new(&saved.data_root).join("collections-1.4");
        Self::at(&index.join(&saved.collection).join("manifest.lock"))
    }

    fn at(path: &Path) -> Result<Self> {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows_sys::Win32::{
            Foundation::{ERROR_IO_PENDING, GetLastError},
            Storage::FileSystem::{
                FILE_FLAG_OVERLAPPED, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
            },
            System::IO::DeviceIoControl,
        };
        const FSCTL_REQUEST_BATCH_OPLOCK: u32 = 0x0009_0008;
        if !path.try_exists()? {
            fs::write(path, [])?;
        }
        let file = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_OVERLAPPED)
            .open(path)?;
        let mut wait = Box::new(windows_sys::Win32::System::IO::OVERLAPPED::default());
        // SAFETY: The handle is open for overlapped calls. The request has no
        // buffers, and `wait` stays in place until Drop has seen it completed.
        let (granted, error) = unsafe {
            let done = DeviceIoControl(
                file.as_raw_handle(),
                FSCTL_REQUEST_BATCH_OPLOCK,
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                &mut *wait,
            );
            (done, GetLastError())
        };
        ensure!(
            granted == 0 && error == ERROR_IO_PENDING,
            "{} could not be held: {error}",
            path.display()
        );
        Ok(Self { file, wait })
    }

    /// Whether the worker has reached the file and waits there.
    fn reached(&self) -> bool {
        use std::os::windows::io::AsRawHandle;
        let mut count = 0;
        // SAFETY: Both the handle and the pending request belong to this value.
        unsafe {
            windows_sys::Win32::System::IO::GetOverlappedResult(
                self.file.as_raw_handle(),
                &*self.wait,
                &mut count,
                0,
            ) != 0
        }
    }
}
impl Drop for HeldStart {
    fn drop(&mut self) {
        use std::os::windows::io::AsRawHandle;
        let mut count = 0;
        // SAFETY: The request is cancelled and waited for, so the system no longer
        // writes to `wait` when it is freed. Closing the file lets the worker go on.
        unsafe {
            windows_sys::Win32::System::IO::CancelIoEx(self.file.as_raw_handle(), &*self.wait);
            windows_sys::Win32::System::IO::GetOverlappedResult(
                self.file.as_raw_handle(),
                &*self.wait,
                &mut count,
                1,
            );
        }
    }
}

const NOT_STARTED: &str = "AIRK could not start reading this folder. On a Mac, check whether macOS is asking for access, then try again.";

/// The unshaped reply to one tree read of the owner.
async fn raw_tree(fixture: &Fixture, mut request: Value) -> Result<Value> {
    request["read_attempt"] = attempt(LONG)?;
    let method = ControlMethod::LocationTree {
        request: Box::new(serde_json::from_value(request)?),
    };
    Ok(serde_json::to_value(
        crate::common::registry::request(&fixture.control, method).await?,
    )?)
}

/// The start of a folder gives no answer. Its owner is told so on every read of
/// that folder alone, and a group keeps the folders that answer. An agent keeps
/// the replies it had, and nobody learns of a folder that is not theirs to read.
#[tokio::test]
async fn a_folder_whose_start_gives_no_answer_is_named_to_its_owner_alone() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    publish(&fixture, 2, &PAGES).await?;
    set_rules(
        &fixture,
        1,
        2,
        &[(0, "api", RuleMode::Subtree), (2, "", RuleMode::Subtree)],
    )
    .await?;
    let all = [
        (0, "api", RuleMode::Subtree),
        (1, "api", RuleMode::Subtree),
        (2, "", RuleMode::Subtree),
    ];
    set_rules(&fixture, 3, 1, &all).await?;
    let ids = fixture
        .indexes
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let folder = |at: usize| json!({"kind":"named","name":fixture.indexes[at]});
    let group = |at: usize| json!({"kind":"named","name":fixture.projects[at]});
    let owner = |base: Value| json!({"base":base,"operation":pages(8)});
    // Folder 1 is not for agents, and no agent reply may name it.
    apply(
        &fixture,
        2,
        CatalogOperation::SetAgentAvailability {
            id: fixture.indexes[1],
            expected_revision: Some(CatalogRevision::INITIAL),
            enabled: false,
            exclusions: Vec::new(),
        },
    )
    .await?;
    let holds = [HeldStart::new(&fixture, 0)?, HeldStart::new(&fixture, 1)?];

    // The read that meets the failed start waits as long as before, and no longer.
    let begun = Instant::now();
    let first = refusal(&fixture, owner(folder(0))).await?;
    let first_wait = begun.elapsed();
    ensure!(holds[0].reached(), "the start was not the one that waited");
    assert_eq!(
        serde_json::to_value(&first)?,
        json!({"code":"project_restart_backoff","retryable":false,"message":NOT_STARTED})
    );
    assert!(
        (Duration::from_secs(9)..Duration::from_secs(14)).contains(&first_wait),
        "{first_wait:?}"
    );

    // The worker still waits, so each of these meets the earlier start.
    let begun = Instant::now();
    let definition = json!({"query":"wb_page","kind":"definition"});
    let agent = |selection| pipe_read(&fixture, selection, "search", &definition);
    let groups = fixture
        .projects
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let tree_input = json!({"depth":2,"limit":100});
    let id = ids[0].as_str();
    let find = ["search", "wb_page", "--in", id];
    let state = ["index", "status", "--in", id, "--json"];
    let (one, short, two, tree_one, tree_two, agent_one, agent_two, agent_none, text, status) = tokio::join!(
        refusal(&fixture, owner(folder(0))),
        async {
            let reply = ask(&fixture, owner(group(2)), Duration::from_secs(5)).await;
            (reply, begun.elapsed())
        },
        found(&fixture, owner(group(2))),
        raw_tree(&fixture, json!({"base":folder(0),"input":tree_input})),
        raw_tree(&fixture, json!({"base":group(2),"input":tree_input})),
        agent(open_selection(&[id], &[])),
        agent(open_selection(&[], &[groups[2].as_str()])),
        agent(open_selection(&[], &[groups[0].as_str()])),
        public(&fixture, &find),
        public(&fixture, &state),
    );
    let waited = begun.elapsed();
    eprintln!("the first read ended after {first_wait:?}, the others after {waited:?}");

    // Agents first: these replies are the ones they had before.
    for (reply, name) in [
        (agent_one?, "folder"),
        (agent_two?, "group"),
        (agent_none?, "two"),
    ] {
        let shown = match &reply {
            Ok(reply) | Err(reply) => reply.to_string(),
        };
        eprintln!("agent {name}: {shown}");
        for private in ["project_restart_backoff", "macOS", ids[1].as_str()] {
            ensure!(!shown.contains(private), "{name} names {private}: {shown}");
        }
        let body = match &reply {
            Ok(reply) => &reply["structuredContent"]["error"],
            Err(reply) => reply,
        };
        assert_eq!(
            body["code"], "scoped_connection_unavailable",
            "{name}: {shown}"
        );
        assert_eq!(body["retryable"], true, "{name}: {shown}");
    }

    assert_eq!(
        serde_json::to_value(one?)?,
        json!({"code":"project_restart_backoff","retryable":true,"retry_after_ms":100,"message":NOT_STARTED})
    );
    // The deadline of a read ends it as before, also in a group. The client keeps
    // the same deadline, so either side can be the first to say it.
    let (short, ended) = short;
    match short {
        Ok(reply) => {
            let error = reply.err().context("a read outlived its deadline")?;
            assert_eq!(error.code, "read_attempt_expired");
        }
        Err(error) => assert!(format!("{error:#}").contains("deadline"), "{error:#}"),
    }
    assert!(
        (Duration::from_secs(4)..Duration::from_secs(9)).contains(&ended),
        "{ended:?}"
    );

    let two = two?;
    assert_eq!(
        paths(&two)?,
        ["api/page_a.rs", "api/page_b.rs", "svc/page_c.rs"]
    );
    assert_eq!(search(&two)?.total, ResultTotal::AtLeast { count: 3 });
    assert_eq!(two.continuation, None);
    let told = serde_json::to_value(&two)?;
    assert_eq!(told["status"]["coverage"], "partial");
    assert_eq!(
        told["status"]["coverage_gaps"],
        json!([{"reason":"member_unavailable","index_id":ids[0]}])
    );
    ensure!(
        !told.to_string().contains(&ids[1]),
        "another group's folder: {told}"
    );

    // One after another: a start that waits holds up every new connection, and a
    // healthy folder asked meanwhile is busy, as it always was. The group of three
    // meets the earlier start of folder 0 and then the first one of folder 1.
    let begun = Instant::now();
    let three = found(&fixture, owner(group(1))).await?;
    let three_wait = begun.elapsed();
    ensure!(holds[1].reached(), "folder 1 was not started");
    assert_eq!(paths(&three)?, paths(&two)?);
    assert_eq!(search(&three)?.total, ResultTotal::AtLeast { count: 3 });
    let both = json!([
        {"reason":"member_unavailable","index_id":ids[0]},
        {"reason":"member_unavailable","index_id":ids[1]}
    ]);
    let told = serde_json::to_value(&three)?;
    assert_eq!(told["status"]["coverage_gaps"], both);

    let begun = Instant::now();
    let none = found(&fixture, owner(group(0))).await?;
    let none_wait = begun.elapsed();
    eprintln!("two blocked folders: {three_wait:?} with a healthy one, {none_wait:?} alone");
    for wait in [three_wait, none_wait] {
        assert!(wait < Duration::from_secs(45), "{wait:?}");
    }
    assert!(search(&none)?.results.is_empty());
    assert_eq!(search(&none)?.total, ResultTotal::AtLeast { count: 0 });
    assert_eq!(none.continuation, None);
    let told = serde_json::to_value(&none)?;
    assert_eq!(told["status"]["members"], json!([]));
    assert_eq!(told["status"]["coverage_gaps"], both);
    ensure!(
        !told.to_string().contains(&ids[2]),
        "another group's folder: {told}"
    );

    assert_eq!(
        tree_one?,
        json!({"status":"retry","code":"project_restart_backoff","retry_after_ms":100})
    );
    let tree_two = tree_two?;
    let reply = &tree_two["reply"];
    assert_eq!(
        reply["status"]["coverage_gaps"],
        json!([{"reason":"member_unavailable","index_id":ids[0]}]),
        "{tree_two}"
    );
    let rows = reply["rows"].as_array().context("tree rows")?;
    assert!(
        !rows.is_empty()
            && rows
                .iter()
                .all(|row| row["at"]["index_id"] == json!(ids[2]))
    );

    let text = text?;
    let shown = String::from_utf8(text.stderr)?;
    assert_eq!(text.status.code(), Some(1), "{shown}");
    assert!(shown.contains(NOT_STARTED), "{shown}");
    // The status makes shorter waits of its own, so it ends within its 3 seconds.
    let status = status?;
    assert_eq!(status.status.code(), Some(1));
    let told: Value = serde_json::from_slice(&status.stdout)?;
    eprintln!("index status: {told}");
    assert_eq!(told["error"]["code"], "project_restart_backoff", "{told}");
    assert_eq!(told["error"]["message"], NOT_STARTED, "{told}");
    assert!(waited < Duration::from_secs(45), "{waited:?}");
    drop(holds);
    Ok(())
}

/// The first read of an agent meets the failed start and learns nothing new. Its
/// owner is told while the next start waits, and trying again then works.
#[tokio::test]
async fn a_folder_that_did_not_start_answers_when_it_is_tried_again() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let id = fixture.indexes[0].to_string();
    let held = HeldStart::new(&fixture, 0)?;
    let mut mcp = McpSession::start_configured(&fixture, &id)?;
    let reply = mcp.call_mcp(2, "search", json!({"query":"boundaryneedle","limit":1}))?;
    ensure!(held.reached(), "the start was not the one that waited");
    drop(held);
    let met = Instant::now();
    assert_eq!(
        reply["result"]["structuredContent"],
        super::agent_tools::unavailable(),
        "{reply}"
    );
    let request = json!({"base":{"kind":"named","name":id},
        "operation":{"op":"search","input":{"query":"boundaryneedle","limit":1}}});
    let status = public(&fixture, &["index", "status", "--in", &id]).await?;
    let next = ask(&fixture, request.clone(), LONG).await?;
    // The next start waits at least 2 seconds, and a slow computer can pass them.
    if met.elapsed() < Duration::from_millis(1_900) {
        let next = next
            .err()
            .context("a folder answered before its next start")?;
        assert_eq!(
            serde_json::to_value(&next)?,
            json!({"code":"project_restart_backoff","retryable":false,"message":NOT_STARTED})
        );
        let status = String::from_utf8(status.stderr)?;
        assert!(status.contains(NOT_STARTED), "{status}");
    } else {
        eprintln!("the wait before the next start passed unseen");
    }
    let until = Instant::now() + LONG;
    let answered = loop {
        match ask(&fixture, request.clone(), LONG).await? {
            Ok(reply) => break reply,
            Err(error) => {
                ensure!(
                    Instant::now() < until,
                    "the folder never answered: {error:?}"
                );
                assert_eq!(error.code, "project_restart_backoff");
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    };
    assert!(!search(&answered)?.results.is_empty());
    assert_eq!(
        serde_json::to_value(&answered.status)?["coverage"],
        "complete"
    );
    fixture.assert_sources_unchanged()
}

const USED_UP: &str = "Restore access to the folder and its index storage, then use Restart project to retry. If the worker still fails to start, review its startup log.";

/// The third start of a folder gives no answer either, so its starts are used up
/// while that worker has not left. Its owner is told the same then as afterwards,
/// and a group keeps the folder that answers. Agents keep the replies they had,
/// and no read charges another start.
#[tokio::test]
async fn a_folder_that_used_up_its_starts_says_so_while_the_last_one_hangs() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let engine = airk_cli::runtime_pair::engine_identity_at(&fixture.candidate)?;
    let scope = fixture.registrations[0].binding.to_string();
    {
        let namespace = ServiceRegistry::open_saved(&fixture.control)?.incarnation()?;
        let mut registry = ServiceRegistry::open(&fixture.control, namespace)?;
        for attempt in 1..=2 {
            registry.recovery_failed(&scope, engine, attempt)?;
        }
    }
    let failures = || -> Result<u32> {
        let saved = ServiceRegistry::open_saved(&fixture.control)?;
        Ok(saved.recovery_budget(&scope, engine)?.failures)
    };

    let _service = fixture.start().await?;
    publish(&fixture, 2, &PAGES).await?;
    let rules = [(0, "api", RuleMode::Subtree), (2, "", RuleMode::Subtree)];
    set_rules(&fixture, 1, 2, &rules).await?;
    let ids = fixture
        .indexes
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let (id, set) = (ids[0].as_str(), fixture.projects[2].to_string());
    let (one, group) = (
        json!({"kind":"named","name":id}),
        json!({"kind":"named","name":set}),
    );
    let api = json!({"include":[{"mode":"subtree","at":{"path":"api"}}]});
    let input = json!({"depth":2,"limit":100});
    let definition = json!({"query":"wb_page","kind":"definition"});
    let state = ["index", "status", "--in", id, "--json"];
    let gap = json!([{"reason":"member_unavailable","index_id":id}]);
    let used_up = json!({"code":"worker_start_exhausted","retryable":false,"message":USED_UP});

    let held = HeldStart::in_index(&fixture, 0)?;
    let third = refusal(&fixture, json!({"base":one,"operation":pages(8)})).await?;
    ensure!(held.reached(), "the start was not the one that waited");
    assert_eq!(serde_json::to_value(&third)?, used_up);
    assert_eq!(failures()?, 3);

    let agent = |selection| pipe_read(&fixture, selection, "search", &definition);
    let mut held = Some(held);
    for last_start_hangs in [true, false] {
        if !last_start_hangs {
            // An agent waits for that worker until the service has seen it leave.
            drop(held.take());
            let until = Instant::now() + LONG;
            loop {
                let (Ok(told) | Err(told)) = agent(open_selection(&[id], &[])).await?;
                if !told.to_string().contains("scoped_connection_unavailable") {
                    break;
                }
                ensure!(Instant::now() < until, "the worker never left");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        let begun = Instant::now();
        let (
            search_one,
            search_group,
            placed,
            tree_one,
            tree_group,
            status,
            agent_one,
            agent_group,
        ) = tokio::join!(
            refusal(&fixture, json!({"base":one,"operation":pages(8)})),
            found(&fixture, json!({"base":group,"operation":pages(8)})),
            ask(
                &fixture,
                json!({"base":group,"operation":pages(8),"locations":api}),
                LONG
            ),
            raw_tree(&fixture, json!({"base":one,"input":input})),
            raw_tree(&fixture, json!({"base":group,"input":input})),
            public(&fixture, &state),
            agent(open_selection(&[id], &[])),
            agent(open_selection(&[], &[set.as_str()])),
        );
        eprintln!("hangs: {last_start_hangs}, waited {:?}", begun.elapsed());

        // Agents first: these replies are the ones they had before.
        for (reply, name) in [(agent_one?, "folder"), (agent_group?, "group")] {
            let shown = match &reply {
                Ok(reply) | Err(reply) => reply.to_string(),
            };
            eprintln!("agent {name}: {shown}");
            for private in [
                "worker_start_exhausted",
                "project_restart_backoff",
                "Restart project",
                "macOS",
            ] {
                ensure!(!shown.contains(private), "{name} names {private}: {shown}");
            }
            let body = match &reply {
                Ok(reply) => &reply["structuredContent"],
                Err(reply) => reply,
            };
            if last_start_hangs {
                let error = body.get("error").unwrap_or(body);
                assert_eq!(error["code"], "scoped_connection_unavailable", "{shown}");
                assert_eq!(error["retryable"], true, "{shown}");
            } else {
                assert_eq!(body["status"]["coverage"], "partial", "{shown}");
                assert_eq!(body["status"]["coverage_gaps"], gap, "{shown}");
            }
        }
        assert_eq!(serde_json::to_value(search_one?)?, used_up);
        // Either folder can hold this place, and one of them did not answer.
        let placed = placed?.err().context("the place was decided")?;
        assert_eq!(placed.code, "location_folder_required");
        assert_eq!(
            tree_one?,
            json!({"status":"failure","code":"worker_start_exhausted"})
        );
        let status = status?;
        let told: Value = serde_json::from_slice(&status.stdout)?;
        assert_eq!(status.status.code(), Some(1), "{told}");
        assert_eq!(told["error"]["code"], "worker_start_exhausted", "{told}");
        assert_eq!(told["error"]["retryable"], false, "{told}");

        let search_group = search_group?;
        assert_eq!(
            paths(&search_group)?,
            ["api/page_a.rs", "api/page_b.rs", "svc/page_c.rs"]
        );
        assert_eq!(
            search(&search_group)?.total,
            ResultTotal::AtLeast { count: 3 }
        );
        assert_eq!(search_group.continuation, None);
        let told = serde_json::to_value(&search_group)?;
        assert_eq!(told["status"]["coverage"], "partial");
        assert_eq!(told["status"]["coverage_gaps"], gap);

        let tree_group = tree_group?;
        let reply = &tree_group["reply"];
        assert_eq!(reply["status"]["coverage_gaps"], gap, "{tree_group}");
        let rows = reply["rows"].as_array().context("tree rows")?;
        assert!(
            !rows.is_empty()
                && rows
                    .iter()
                    .all(|row| row["at"]["index_id"] == json!(ids[2]))
        );
        assert_eq!(failures()?, 3, "a read charged another start");
    }
    Ok(())
}

/// A folder that was never indexed. The owner's search and tree succeed with no
/// rows and say why, and a named document is worth another try. Only a location
/// that would be missing refuses, because its absence cannot be held. An agent
/// is not told the cause.
#[tokio::test]
async fn a_folder_without_an_index_tells_only_the_owner_why() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let new = fixture.indexes[1];
    let base = json!({"kind":"named","name":new});
    let gaps = |cause: Option<&str>| {
        let mut gap = json!({"reason":"member_unavailable","index_id":new});
        if let Some(cause) = cause {
            gap["cause"] = json!(cause);
        }
        json!([gap])
    };
    let reply = found(&fixture, json!({"base":base,"operation":pages(8)})).await?;
    let output = search(&reply)?;
    assert!(output.results.is_empty());
    assert_eq!(output.total, ResultTotal::AtLeast { count: 0 });
    assert_eq!(reply.continuation, None);
    let status = serde_json::to_value(&reply.status)?;
    assert_eq!(status["members"], json!([]));
    assert_eq!(status["coverage"], "partial");
    assert_eq!(status["coverage_gaps"], gaps(Some("not_indexed")));
    assert_eq!(status["index_freshness"], "unknown");

    let input = json!({"depth":2,"limit":100});
    let empty = tree(&fixture, json!({"base":base,"input":input}))
        .await?
        .map_err(|code| anyhow::anyhow!("the tree was refused: {code}"))?;
    assert!(empty.rows.is_empty() && empty.continuation.is_none());
    assert_eq!(
        serde_json::to_value(&empty.status)?["coverage_gaps"],
        gaps(Some("not_indexed"))
    );
    let located = json!({"include":[{"mode":"subtree","at":{"path":"api"}}]});
    let absent = tree(
        &fixture,
        json!({"base":base,"locations":located,"input":input}),
    )
    .await?;
    assert_eq!(absent.err().as_deref(), Some("scoped_read_unavailable"));

    let document = json!({"op":"read","input":{"path":"api/plan.md"}});
    let later = refusal(&fixture, json!({"base":base,"operation":document})).await?;
    assert_eq!(
        (later.code.as_str(), later.retryable),
        ("index_unavailable", true)
    );

    let folder = new.to_string();
    let agent = async |tool: &str, arguments: Value| -> Result<Value> {
        pipe_read(&fixture, open_selection(&[&folder], &[]), tool, &arguments)
            .await?
            .map_err(|refused| anyhow::anyhow!("{refused}"))
    };
    let shown = agent("search", json!({"query":"wb_page"})).await?;
    assert_eq!(
        shown["structuredContent"]["status"]["coverage_gaps"],
        gaps(None),
        "{shown}"
    );
    let visible = &shown["structuredContent"];
    assert_eq!(visible["status"]["members"], json!([]), "{shown}");
    assert_eq!(visible["status"]["index_freshness"], "unknown", "{shown}");
    assert!(visible["status"].get("folders").is_none(), "{shown}");
    assert_eq!(visible["result"]["output"]["results"], json!([]), "{shown}");
    let refused = agent("read_source", json!({"path":"api/plan.md"})).await?;
    assert_eq!(
        refused["structuredContent"],
        super::agent_tools::unavailable(),
        "{refused}"
    );
    Ok(())
}

pub(super) async fn tree(
    fixture: &Fixture,
    mut request: Value,
) -> Result<std::result::Result<LocationTreeReply, String>> {
    request["read_attempt"] = attempt(LONG)?;
    match crate::common::registry::request(
        &fixture.control,
        ControlMethod::LocationTree {
            request: Box::new(serde_json::from_value(request)?),
        },
    )
    .await?
    {
        ControlResponse::LocationTree { reply } => Ok(Ok(*reply)),
        ControlResponse::Failure { code } => Ok(Err(code)),
        ControlResponse::Retry(retry)
            if airk_core::catalog_management::catalog_read_retry_message(&retry.code).is_some() =>
        {
            Ok(Err(retry.code))
        }
        other => anyhow::bail!("unexpected tree: {}", serde_json::to_value(&other)?),
    }
}

/// The folder tree of a group: both folders in turn, across pages, and
/// without what a new rule leaves out. An edit makes the token stale.
#[tokio::test]
async fn a_group_tree_pages_through_its_folders_and_applies_its_rules() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    publish(&fixture, 0, &[("api/deep/note.md", "Below the arm.\n")]).await?;
    let request = |limit: u32, token: Option<&str>| {
        let mut request = json!({
            "base": {"kind":"named","name":fixture.projects[0]},
            "input": {"depth":2,"limit":limit},
        });
        if let Some(token) = token {
            request["continuation"] = json!(token);
        }
        request
    };
    let rows = |reply: &LocationTreeReply| -> Vec<(IndexId, String)> {
        reply
            .rows
            .iter()
            .map(|row| (row.at.index_id, row.path.clone()))
            .collect()
    };
    let (one, two) = (fixture.indexes[0], fixture.indexes[1]);
    let expected = [
        (one, "api".to_owned()),
        (one, "api/deep".to_owned()),
        (two, "api".to_owned()),
    ];
    let whole = tree(&fixture, request(100, None))
        .await?
        .map_err(anyhow::Error::msg)?;
    assert_eq!(rows(&whole), expected);
    assert_eq!(whole.total, ResultTotal::Exact { count: 3 });
    assert_eq!(whole.status.scope, "group:Fictional Project 0");
    assert_eq!(whole.continuation, None);
    // What lies below one directory comes from its folder alone.
    let mut below = request(100, None);
    below["input"]["parent"] = json!({"folder":one,"path":"api"});
    let below = tree(&fixture, below).await?.map_err(anyhow::Error::msg)?;
    assert_eq!(rows(&below), [(one, "api/deep".to_owned())]);
    assert_eq!(below.status.members.len(), 1);

    let mut joined = Vec::new();
    let mut token: Option<String> = None;
    let mut first = None;
    loop {
        let page = tree(&fixture, request(1, token.as_deref()))
            .await?
            .map_err(anyhow::Error::msg)?;
        assert_eq!(page.total, ResultTotal::Exact { count: 3 });
        joined.extend(rows(&page));
        token = page.continuation;
        first = first.or_else(|| token.clone());
        if token.is_none() {
            break;
        }
        ensure!(joined.len() < 3, "the pages do not end");
    }
    assert_eq!(joined, expected);

    set_rules(
        &fixture,
        1,
        0,
        &[
            (0, "api", RuleMode::Subtree),
            (0, "api/deep", RuleMode::Exclude),
            (1, "api", RuleMode::Subtree),
        ],
    )
    .await?;
    assert_eq!(
        tree(&fixture, request(1, first.as_deref())).await?.err(),
        Some("stale_continuation".into())
    );
    let edited = tree(&fixture, request(100, None))
        .await?
        .map_err(anyhow::Error::msg)?;
    assert_eq!(
        rows(&edited),
        [(one, "api".to_owned()), (two, "api".to_owned())]
    );
    assert_eq!(edited.status.selection.exclude.len(), 1);
    Ok(())
}

fn t07_search(base: Value, input: Value) -> Value {
    json!({"base":{"kind":"named","name":base},"operation":{"op":"search","input":input}})
}

async fn t07_depth_fixture(fixture: &Fixture, folder: usize, prefix: &str) -> Result<Vec<String>> {
    let text = "// trim_depth_marker\n";
    let names: Vec<_> = (0..520).map(|i| format!("{prefix}row_{i:04}.rs")).collect();
    let files: Vec<_> = names.iter().map(|path| (path.as_str(), text)).collect();
    publish(fixture, folder, &files).await?;
    Ok(names)
}

#[tokio::test]
async fn t07_large_folder_stops_at_depth_512() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let names = t07_depth_fixture(&fixture, 2, "scale/").await?;
    let mut request = t07_search(
        json!(fixture.indexes[2]),
        json!({"query":"trim_depth_marker","kind":"text","order":"path","limit":32}),
    );
    let started = Instant::now();
    let mut seen = Vec::new();
    for page_number in 0..16 {
        let page_started = Instant::now();
        let page = found(&fixture, request.clone()).await?;
        let output = search(&page)?;
        let total = if page_number < 15 {
            ResultTotal::Exact { count: 520 }
        } else {
            ResultTotal::AtLeast { count: 520 }
        };
        assert_eq!(output.total, total);
        assert_eq!(output.results.len(), 32);
        seen.extend(paths(&page)?);
        eprintln!(
            "depth={} elapsed_ms={}",
            seen.len(),
            page_started.elapsed().as_millis()
        );
        if page_number < 15 {
            request["continuation"] = json!(page.continuation.context("next search page")?);
        } else {
            assert_eq!(page.continuation, None);
            let gaps = serde_json::to_value(&page.status)?["coverage_gaps"].clone();
            assert!(gaps.to_string().contains("\"depth_limit\""), "{gaps}");
        }
    }
    assert_eq!(seen, names[..512]);
    eprintln!("depth_sequence_ms={}", started.elapsed().as_millis());
    Ok(())
}

#[tokio::test]
async fn t07_definition_among_three_thousand_callers() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let service = fixture.start().await?;
    let names: Vec<_> = (0..3000)
        .map(|i| format!("calls/caller_{i:04}.rs"))
        .collect();
    let mut files: Vec<_> = names
        .iter()
        .map(|path| {
            (
                path.as_str(),
                "pub fn call_target() -> i32 { trim_caller_marker() }\n",
            )
        })
        .collect();
    files.push((
        "definition.rs",
        "pub fn trim_caller_marker() -> i32 { 1 }\n",
    ));
    publish(&fixture, 2, &files).await?;
    let baseline = t07_peak_working_sets(&service)?;
    let started = Instant::now();
    let page = found(
        &fixture,
        t07_search(
            json!(fixture.indexes[2]),
            json!({"query":"trim_caller_marker","kind":"definition"}),
        ),
    )
    .await?;
    let elapsed = started.elapsed();
    let peaks = t07_peak_working_sets(&service)?;
    eprintln!(
        "definition_search_callers=3000 elapsed_ms={} lifetime_peak_working_sets_before={baseline:?} lifetime_peak_working_sets_after={peaks:?}",
        elapsed.as_millis()
    );
    assert_eq!(paths(&page)?, ["definition.rs"]);
    assert_eq!(search(&page)?.total, ResultTotal::Exact { count: 1 });
    assert_eq!(page.continuation, None);
    Ok(())
}

const T07_DUPLICATE_PATH: &str = "api/t07_same_path.md";

fn t07_duplicate_request(fixture: &Fixture) -> Value {
    json!({
        "base":{"kind":"named","name":fixture.projects[0]},
        "operation":{"op":"read","input":{"path":T07_DUPLICATE_PATH}}
    })
}

#[tokio::test]
async fn t07_same_path_in_indexed_and_unpublished_folders() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    publish(&fixture, 0, &[(T07_DUPLICATE_PATH, "# Indexed contents\n")]).await?;
    fs::write(
        Path::new(&fixture.registrations[1].root).join(T07_DUPLICATE_PATH),
        "# Unpublished contents\n",
    )?;
    let mut request = t07_duplicate_request(&fixture);
    let automatic = found(&fixture, request.clone()).await?;
    assert_eq!(automatic.context.publications.len(), 1);
    assert_eq!(
        automatic.context.publications[0].index_id,
        fixture.indexes[0]
    );
    let value = serde_json::to_value(&automatic.result)?;
    assert!(value.to_string().contains("Indexed contents"), "{value}");
    assert!(
        !value.to_string().contains("Unpublished contents"),
        "{value}"
    );

    request["operation"]["input"]["folder"] = json!(fixture.indexes[1]);
    let unavailable = refusal(&fixture, request).await?;
    assert_eq!(
        (unavailable.code.as_str(), unavailable.retryable),
        ("index_unavailable", true)
    );
    Ok(())
}

#[tokio::test]
async fn t07_same_path_with_a_silent_indexed_folder_refuses_owner_and_agent() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    for (folder, text) in [
        (0, "# First indexed document\n"),
        (1, "# Second indexed document\n"),
    ] {
        let registration = &fixture.registrations[folder];
        let root = Path::new(&registration.root);
        fs::write(root.join(T07_DUPLICATE_PATH), text)?;
        airk_kernel::Kernel::open_service_collection(
            root,
            Some(PathBuf::from(&registration.data_root)),
            &registration.collection,
        )?
        .index()?;
    }
    // Exercise the settled worker-exhaustion state with the second publication
    // still present. The service may not treat the silent worker as unindexed.
    let engine = airk_cli::runtime_pair::engine_identity_at(&fixture.candidate)?;
    let namespace = ServiceRegistry::open_saved(&fixture.control)?.incarnation()?;
    let mut registry = ServiceRegistry::open(&fixture.control, namespace)?;
    let binding = fixture.registrations[1].binding.to_string();
    for attempt in 1..=3 {
        let budget = registry.recovery_failed(&binding, engine, attempt)?;
        assert_eq!(budget.failures, attempt as u32);
    }
    drop(registry);
    let _service = fixture.start().await?;

    let mut request = t07_duplicate_request(&fixture);
    request["operation"]["input"]["folder"] = json!(fixture.indexes[0]);
    let control = found(&fixture, request.clone()).await?;
    assert!(serde_json::to_string(&control.result)?.contains("First indexed document"));
    let refused = refusal(&fixture, t07_duplicate_request(&fixture)).await?;
    assert_eq!(refused.code, "location_folder_required", "{refused:?}");

    let group = fixture.projects[0].to_string();
    let reply = read_envelope(
        &fixture,
        open_selection(&[], &[&group]),
        "read_source",
        &json!({"path":T07_DUPLICATE_PATH}),
    )
    .await?;
    let fixed = read_envelope(
        &fixture,
        open_selection(&[], &[&group]),
        "read_source",
        &json!({"path":"api/t07_missing_document.md"}),
    )
    .await?;
    assert_eq!(reply["isError"], true, "{reply}");
    assert_eq!(
        reply["structuredContent"]["error"]["code"], "scoped_read_unavailable",
        "{reply}"
    );
    assert_eq!(reply, fixed);
    Ok(())
}

#[tokio::test]
async fn t07_sql_deadline_expires_inside_selected_statement() -> Result<()> {
    use airk_store::current::lexical::{FileEligibility, MatchBounds};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let owner = source_fixture_owner()?;
    let root = owner.path().join("source");
    fs::create_dir(&root)?;
    for i in 0..2048 {
        fs::write(
            root.join(format!("row_{i:04}.md")),
            "# Sqlinterruptiontoken\n",
        )?;
    }
    let kernel = airk_kernel::Kernel::open(&root, Some(owner.path().join("data")))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let store = airk_store::FileStore::new(
        kernel
            .data_dir()
            .join("collections-1.2")
            .join(kernel.collection()),
    );
    let scope = store
        .current_scope(
            kernel.root().to_str().context("fixture path")?,
            kernel.collection(),
        )?
        .context("current fixture scope")?;
    let read = store.current_read(&scope)?;
    let corpus = read.selected_corpus(&mut |_, _| FileEligibility::Admitted, || false)?;
    let bound = MatchBounds {
        matches: 1,
        filtered: 0,
    };
    let checks = Arc::new(AtomicUsize::new(0));
    let clock = Arc::clone(&checks);
    let error = read
        .selected_matches(&corpus, "sqlinterruptiontoken", true, bound, move || {
            // The first observation is admission. Expire at SQLite's first progress callback.
            clock.fetch_add(1, Ordering::SeqCst) >= 1
        })
        .err()
        .context("the SQL statement ignored its deadline")?;
    let sqlite = error
        .downcast_ref::<rusqlite::Error>()
        .context(format!("{error:#}"))?;
    assert_eq!(
        sqlite.sqlite_error_code(),
        Some(rusqlite::ErrorCode::OperationInterrupted)
    );
    assert!(checks.load(Ordering::SeqCst) >= 2);
    let settled = read.selected_matches(&corpus, "sqlinterruptiontoken", true, bound, || false)?;
    assert_eq!(
        settled.term_chunks,
        vec![("sqlinterruptiontoken".into(), 2048)]
    );
    assert_eq!(settled.matches.len(), 1);
    Ok(())
}

#[tokio::test]
async fn t07_large_common_term_with_most_matches_withheld() -> Result<()> {
    t07_selected_ranking(true).await
}

#[tokio::test]
async fn t07_large_common_term_with_most_matches_filtered() -> Result<()> {
    t07_selected_ranking(false).await
}

async fn t07_selected_ranking(withhold: bool) -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let hidden_paths: Vec<_> = (0..2048)
        .map(|i| format!("discard/row_{i:04}.md"))
        .collect();
    let mut files: Vec<_> = hidden_paths
        .iter()
        .map(|p| (p.as_str(), "trimranktoken\n"))
        .collect();
    files.extend([
        (
            "kept/a.rs",
            "// trimranktoken one two three four five six seven eight\n",
        ),
        ("kept/z.rs", "// trimranktoken\n"),
    ]);
    publish(&fixture, 2, &files).await?;
    let input = json!({"query":"trimranktoken","kind":"text","limit":32});
    let mut narrowed = t07_search(json!(fixture.indexes[2]), input);
    narrowed["locations"] = json!({"include":[{"mode":"subtree","at":{"path":"kept"}}]});
    let expected = found(&fixture, narrowed.clone()).await?;
    assert_eq!(paths(&expected)?, ["kept/z.rs", "kept/a.rs"]);
    assert_eq!(search(&expected)?.total, ResultTotal::Exact { count: 2 });
    if withhold {
        apply(
            &fixture,
            1,
            CatalogOperation::SetAgentAvailability {
                id: fixture.indexes[2],
                expected_revision: Some(CatalogRevision::INITIAL),
                enabled: true,
                exclusions: vec![location(&fixture, 2, "discard")],
            },
        )
        .await?;
    }
    let started = Instant::now();
    if withhold {
        let index = fixture.indexes[2].to_string();
        let reply = read_envelope(
            &fixture,
            open_selection(&[&index], &[]),
            "search",
            &narrowed["operation"]["input"],
        )
        .await?;
        let page = &reply["structuredContent"];
        let output = &page["result"]["output"];
        let results = output["results"]
            .as_array()
            .with_context(|| format!("agent search: {page}"))?;
        assert_eq!(
            results.iter().map(|row| &row["path"]).collect::<Vec<_>>(),
            [&json!("kept/z.rs"), &json!("kept/a.rs")]
        );
        assert_eq!(output["total"], json!({"kind":"exact","count":2}));
        assert!(output.get("filtered").is_none(), "{output}");
        assert!(page["continuation"].is_null(), "{page}");
        assert!(
            page["status"]["coverage_gaps"]
                .to_string()
                .contains("\"restricted\""),
            "{page}"
        );
    } else {
        narrowed
            .as_object_mut()
            .context("search request")?
            .remove("locations");
        narrowed["operation"]["input"]["filters"] = json!({"exclude_extensions":[".md"]});
        let measured = found(&fixture, narrowed).await?;
        let output = search(&measured)?;
        assert_eq!(output.total, ResultTotal::Exact { count: 2 });
        assert_eq!(output.results, search(&expected)?.results);
        assert_eq!(measured.continuation, None);
        let notice = output
            .filtered
            .as_ref()
            .context("filtered document matches")?;
        assert_eq!(notice.hidden, [ResultCategory::Documents]);
        assert!(!notice.hid_every_match);
    }
    eprintln!(
        "selected_ranking withhold={withhold} elapsed_ms={}",
        started.elapsed().as_millis()
    );
    Ok(())
}

/// Windows retains lifetime peaks for the fixture's exact service job members.
fn t07_peak_working_sets(service: &OwnedProcess) -> Result<Vec<(u32, usize)>> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ},
    };
    let mut peaks = Vec::new();
    for pid in service.job.member_pids()? {
        // SAFETY: read-only access to a PID from the retained private job.
        let handle =
            unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, 0, pid) };
        ensure!(
            !handle.is_null(),
            "open owned process {pid}: {}",
            std::io::Error::last_os_error()
        );
        // SAFETY: a successful OpenProcess transfers ownership to this handle.
        let process = unsafe { OwnedHandle::from_raw_handle(handle) };
        if !service.job.member_pids()?.contains(&pid) {
            anyhow::bail!("process {pid} left the fixture job before observation");
        }
        // SAFETY: this zeroed POD record is initialized with its size below.
        let mut counters: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
        let size = u32::try_from(std::mem::size_of_val(&counters))?;
        counters.cb = size;
        // SAFETY: the process handle remains open and the record is writable.
        let read = unsafe { GetProcessMemoryInfo(process.as_raw_handle(), &mut counters, size) };
        ensure!(
            read != 0,
            "observe owned process {pid}: {}",
            std::io::Error::last_os_error()
        );
        peaks.push((pid, counters.PeakWorkingSetSize));
    }
    ensure!(
        !peaks.is_empty(),
        "the owned service job had no observable processes"
    );
    Ok(peaks)
}

#[tokio::test]
async fn t07_large_selection_resumes_after_publication_or_member_loss() -> Result<()> {
    use airk_core::{
        evidence_report::{CoverageGap, CoverageState},
        index_freshness::IndexFreshness,
    };
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let gate = Gate::new(&fixture)?;
    let _service = fixture.start_with_env(&[gate.env()?]).await?;
    t07_depth_fixture(&fixture, 2, "scale/").await?;
    publish(&fixture, 0, &[("api/second.rs", "// trim_depth_marker\n")]).await?;
    set_rules(
        &fixture,
        1,
        2,
        &[(2, "", RuleMode::Subtree), (0, "api", RuleMode::Subtree)],
    )
    .await?;
    let initial = t07_search(
        json!(fixture.projects[2]),
        json!({"query":"trim_depth_marker","kind":"text","order":"path","limit":32}),
    );
    gate.allow_delivery()?;
    let first = found(&fixture, initial.clone())
        .await
        .context("initial 521-result selection")?;
    assert_eq!(search(&first)?.total, ResultTotal::Exact { count: 521 });
    let mut resumed = initial;
    resumed["continuation"] = json!(first.continuation.context("the live combined token")?);
    // An ordinary revised publication invalidates the previous token.
    publish(
        &fixture,
        2,
        &[("scale/revised.rs", "// trim_depth_marker\n")],
    )
    .await?;
    gate.allow_delivery()?;
    let stale = refusal(&fixture, resumed.clone())
        .await
        .context("resume after revised publication")?;
    assert_eq!(stale.code, "stale_continuation", "{stale:?}");
    eprintln!("the live 521-result selection refused its revised-publication token as stale");
    resumed
        .as_object_mut()
        .context("search request")?
        .remove("continuation");
    gate.allow_delivery()?;
    let next = found(&fixture, resumed.clone())
        .await
        .context("first page of the revised selection")?;
    assert_eq!(search(&next)?.total, ResultTotal::Exact { count: 522 });
    resumed["continuation"] = json!(next.continuation.context("token for available pair")?);
    // Move only the owned index storage, leaving the admitted source and group in place.
    let storage = Path::new(&fixture.registrations[0].data_root);
    let absent = storage.with_extension("t07-unavailable");
    let trace = gate.arm_trace()?;
    gate.allow_delivery()?;
    fs::rename(storage, &absent).context("move only the first member's owned storage aside")?;
    let started = Instant::now();
    let answer = ask(&fixture, resumed, LONG).await;
    fs::rename(&absent, storage).context("restore the fixture's owned member storage")?;
    eprintln!(
        "resumed read elapsed_ms={}\n{}",
        started.elapsed().as_millis(),
        fs::read_to_string(trace)?
    );
    let reply = answer
        .context("resume while the first member's storage is absent")?
        .map_err(|error| {
            anyhow::anyhow!("a silent member beside a healthy folder refused the read: {error:?}")
        })?;
    let results = search(&reply)?;
    assert!(results.results.is_empty(), "{results:?}");
    assert!(
        matches!(results.total, ResultTotal::AtLeast { .. }),
        "{results:?}"
    );
    assert_eq!(reply.status.coverage, CoverageState::Partial);
    assert_eq!(reply.status.index_freshness, Some(IndexFreshness::Unknown));
    assert_eq!(reply.continuation, None);
    assert!(
        reply
            .status
            .members
            .iter()
            .any(|member| member.index_id == fixture.indexes[2])
    );
    let unavailable: Vec<_> = reply
        .status
        .coverage_gaps
        .iter()
        .filter(|gap| matches!(gap, CoverageGap::MemberUnavailable { .. }))
        .cloned()
        .collect();
    assert_eq!(
        unavailable,
        [CoverageGap::MemberUnavailable {
            index_id: fixture.indexes[0],
            cause: None
        }]
    );
    Ok(())
}

#[tokio::test]
async fn t07_windows_case_folded_denial_reaches_search_read_and_owner_tree() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    publish(
        &fixture,
        2,
        &[
            ("api/Allowed/visible.md", "# TrimCaseToken\n"),
            ("api/Private/secret.md", "# TrimCaseToken\n"),
        ],
    )
    .await?;
    apply(
        &fixture,
        1,
        CatalogOperation::SetAgentAvailability {
            id: fixture.indexes[2],
            expected_revision: Some(CatalogRevision::INITIAL),
            enabled: true,
            exclusions: vec![location(&fixture, 2, "api/pRiVaTe")],
        },
    )
    .await?;
    let id = fixture.indexes[2].to_string();
    let picked = open_selection(&[&id], &[]);
    let found = read_envelope(
        &fixture,
        picked.clone(),
        "search",
        &json!({"query":"TrimCaseToken","kind":"text"}),
    )
    .await?;
    let results = found["structuredContent"]["result"]["output"]["results"]
        .as_array()
        .with_context(|| format!("agent did not answer: {found}"))?;
    let actual: Vec<_> = results.iter().map(|row| row["path"].as_str()).collect();
    assert_eq!(actual, [Some("api/Allowed/visible.md")]);
    let denied = read_envelope(
        &fixture,
        picked,
        "read_source",
        &json!({"path":"api/Private/secret.md"}),
    )
    .await?;
    assert_eq!(
        denied["structuredContent"]["error"]["code"], "scoped_read_unavailable",
        "{denied}"
    );
    // This is the owner's published tree, so the agent denial leaves it intact.
    let reply = tree(
        &fixture,
        json!({
            "base":{"kind":"named","name":fixture.projects[2]},
            "input":{"depth":3,"limit":100},
        }),
    )
    .await?
    .map_err(anyhow::Error::msg)?;
    let visible: Vec<_> = reply.rows.iter().map(|row| row.path.as_str()).collect();
    assert!(
        visible.contains(&"api/Allowed") && visible.contains(&"api/Private"),
        "{visible:?}"
    );
    Ok(())
}

#[tokio::test]
async fn t07_group_in_review_reports_the_missing_denial_beside_permitted_rule() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let text = "pub fn t07_review_marker() {}\n";
    publish(&fixture, 0, &[("api/allowed.rs", text)]).await?;
    publish(&fixture, 2, &[("api/denied.rs", text)]).await?;
    set_rules(
        &fixture,
        1,
        2,
        &[(0, "api", RuleMode::Subtree), (2, "api", RuleMode::Subtree)],
    )
    .await?;
    apply(
        &fixture,
        2,
        CatalogOperation::SetAgentAvailability {
            id: fixture.indexes[2],
            expected_revision: Some(CatalogRevision::INITIAL),
            enabled: false,
            exclusions: vec![],
        },
    )
    .await?;
    let request = t07_search(
        json!(fixture.projects[2]),
        json!({"query":"t07_review_marker","kind":"definition"}),
    );
    assert_eq!(
        search(&found(&fixture, request.clone()).await?)?.total,
        ResultTotal::Exact { count: 2 }
    );
    let root = Path::new(&fixture.registrations[2].root);
    fs::rename(root, root.with_extension("t07-review"))?;
    let raw = serde_json::to_value(refusal(&fixture, request).await?)?;
    assert_eq!(raw["code"], "group_review_required", "{raw}");
    let rules = raw["details"]["rules"]
        .as_array()
        .context("missing rule reviews")?;
    assert_eq!(rules.len(), 1, "only the denied member needs review: {raw}");
    let group = fixture.projects[2].to_string();
    let reply = read_envelope(
        &fixture,
        open_selection(&[], &[&group]),
        "search",
        &json!({"query":"t07_review_marker","kind":"definition"}),
    )
    .await?;
    let page = &reply["structuredContent"];
    let rows = page["result"]["output"]["results"]
        .as_array()
        .context("agent did not get its allowed member")?;
    assert_eq!(rows.len(), 1, "{page}");
    assert_eq!(rows[0]["path"], "api/allowed.rs", "{page}");
    assert_eq!(
        page["status"]["coverage_gaps"],
        json!([
            {"reason":"unsupported_format","index_id":fixture.indexes[0]},
            {"reason":"restricted"}
        ]),
        "{page}"
    );
    Ok(())
}

#[tokio::test]
async fn t07_delete_a_grouped_folder_then_save_the_repaired_group() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let text = "pub fn t07_after_group_repair() {}\n";
    publish(&fixture, 0, &[("api/remaining.rs", text)]).await?;
    publish(&fixture, 2, &[("api/departing.rs", text)]).await?;
    set_rules(
        &fixture,
        1,
        2,
        &[(0, "", RuleMode::Subtree), (2, "", RuleMode::Subtree)],
    )
    .await?;
    let request = t07_search(
        json!(fixture.projects[2]),
        json!({"query":"t07_after_group_repair","kind":"definition"}),
    );
    assert_eq!(
        search(&found(&fixture, request.clone()).await?)?.total,
        ResultTotal::Exact { count: 2 }
    );
    let owned = fixture.owner.path().canonicalize()?;
    let root = Path::new(&fixture.registrations[2].root).canonicalize()?;
    ensure!(
        root != owned && root.starts_with(&owned),
        "refuse to delete a source outside the test fixture"
    );
    fs::remove_dir_all(&root)?;
    assert!(!root.exists(), "the grouped source remained after deletion");
    assert_eq!(
        refusal(&fixture, request.clone()).await?.code,
        "group_review_required"
    );
    let id = fixture.indexes[2].to_string();
    removed(&fixture, &["folder", "remove", &id], "combined2").await?;
    assert_eq!(
        refusal(&fixture, request.clone()).await?.code,
        "group_review_required"
    );
    set_rules(&fixture, 2, 2, &[(0, "", RuleMode::Subtree)]).await?;
    let repaired = found(&fixture, request).await?;
    assert_eq!(paths(&repaired)?, ["api/remaining.rs"]);
    assert_eq!(search(&repaired)?.total, ResultTotal::Exact { count: 1 });
    assert_eq!(repaired.status.members[0].index_id, fixture.indexes[0]);
    Ok(())
}

#[tokio::test]
async fn t07_project_scope_reads_one_registered_folder() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let path = "api/t07_selection.md";
    publish(&fixture, 0, &[(path, "# Selected project folder\n")]).await?;
    publish(&fixture, 1, &[(path, "# Unselected project folder\n")]).await?;
    set_rules(&fixture, 1, 0, &[(0, "api", RuleMode::Subtree)]).await?;
    let group = fixture.projects[0].to_string();
    let reply = read_envelope(
        &fixture,
        open_selection(&[], &[&group]),
        "read_source",
        &json!({"path":path}),
    )
    .await?;
    let seen = &reply["structuredContent"];
    assert_eq!(
        seen["status"]["members"].as_array().map(Vec::len),
        Some(1),
        "{seen}"
    );
    assert_eq!(
        seen["status"]["members"][0]["index_id"],
        json!(fixture.indexes[0]),
        "{seen}"
    );
    assert!(
        seen.to_string().contains("Selected project folder"),
        "{seen}"
    );
    assert!(
        !seen.to_string().contains("Unselected project folder"),
        "{seen}"
    );
    Ok(())
}

pub(super) fn t07_short_path(path: &Path) -> Result<PathBuf> {
    use std::{
        ffi::OsString,
        os::windows::ffi::{OsStrExt, OsStringExt},
    };
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
    let input: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut output = [0_u16; 32768];
    // SAFETY: the input is NUL-terminated and the output has the reported capacity.
    let length =
        unsafe { GetShortPathNameW(input.as_ptr(), output.as_mut_ptr(), output.len() as u32) }
            as usize;
    ensure!(
        length > 0 && length < output.len(),
        "8.3 lookup for {}: {}",
        path.display(),
        std::io::Error::last_os_error()
    );
    let short = PathBuf::from(OsString::from_wide(&output[..length]));
    ensure!(
        short.file_name() != path.file_name() && short.file_name().is_some(),
        "NTFS did not supply a distinct 8.3 spelling for {}",
        path.display()
    );
    assert_eq!(fs::canonicalize(&short)?, fs::canonicalize(path)?);
    Ok(short)
}

#[tokio::test]
async fn t07_native_short_registration_observes_the_overlapping_denial() -> Result<()> {
    t07_alias_denial(false).await
}

#[tokio::test]
#[ignore = "requires an owned NTFS directory symbolic link"]
async fn t07_native_link_registration_observes_the_overlapping_denial() -> Result<()> {
    t07_alias_denial(true).await
}

async fn t07_alias_denial(link: bool) -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    let private_folder = "api/Long Sensitive Fixture Folder";
    let path = format!("{private_folder}/secret.md");
    let original = "# Native alias denial witness\n";
    publish(&fixture, 2, &[(&path, original)]).await?;
    let real = Path::new(&fixture.registrations[2].root).join(private_folder);
    let spelling = if link {
        let alias = fixture.owner.path().join("source-link");
        t07_make_directory_link(&real, &alias)?;
        alias
    } else {
        t07_short_path(&real)?
    };
    assert_eq!(fs::canonicalize(&spelling)?, fs::canonicalize(&real)?);
    assert_eq!(fs::read_to_string(spelling.join("secret.md"))?, original);

    let storage = fixture.owner.path().join("t07-alias-data");
    let setup = reviewed(
        &fixture,
        &[
            "folder",
            "add",
            spelling.to_str().context("source spelling")?,
            "--name",
            "t07-alias",
            "--storage",
            storage.to_str().context("owned alias storage")?,
            "--watch",
            "off",
        ],
    )
    .await?;
    let receipt: airk_core::catalog_setup::IndexSetupReceipt =
        serde_json::from_value(setup["receipt"].clone())?;
    receipt.validate()?;
    assert_eq!(
        fs::canonicalize(&receipt.request.registration.root)?,
        fs::canonicalize(&real)?
    );
    let index = receipt.index_id.to_string();
    let indexed = public(
        &fixture,
        &["index", "refresh", "--in", &index, "--wait", "--json"],
    )
    .await?;
    common::ctl::data(&indexed)?;
    reviewed(&fixture, &["folder", "edit", &index, "--mcp", "on"]).await?;

    let scope = open_selection(&[&index], &[]);
    let read = async |path: &str| {
        read_envelope(
            &fixture,
            scope.clone(),
            "read_source",
            &json!({"path":path}),
        )
        .await
    };
    let control = read("secret.md").await?;
    assert_eq!(
        control["structuredContent"]["status"]["members"][0]["index_id"],
        json!(receipt.index_id),
        "{control}"
    );
    assert!(
        control.to_string().contains("Native alias denial witness"),
        "{control}"
    );
    apply(
        &fixture,
        1,
        CatalogOperation::SetAgentAvailability {
            id: fixture.indexes[2],
            expected_revision: Some(CatalogRevision::INITIAL),
            enabled: true,
            exclusions: vec![location(&fixture, 2, private_folder)],
        },
    )
    .await?;
    let denied = read("secret.md").await;
    let missing = read("missing.md").await;
    if link {
        fs::remove_dir(&spelling)?;
    }
    let denied = denied?;
    assert_eq!(denied["isError"], true, "{denied}");
    assert_eq!(
        denied["structuredContent"]["error"]["code"], "scoped_read_unavailable",
        "{denied}"
    );
    assert_eq!(denied, missing?);
    Ok(())
}

pub(super) fn t07_make_directory_link(target: &Path, link: &Path) -> Result<()> {
    std::os::windows::fs::symlink_dir(target, link)
        .context("the fixture requires permission to create an owned NTFS directory symbolic link")
}
