// SPDX-License-Identifier: Apache-2.0
//! T07 step 8: Find, Read and the folder tree through a running service, a
//! real worker and the protected pipe.
//!
//! The fixture's groups: group 0 holds `api` of folders 0 and 1, group 1
//! holds `impl` of folder 0, and group 2 holds folder 2 whole. Every
//! expectation is written out from the files that a test saves.
use super::{
    super::*,
    evidence_delivery::{apply, ask, attempt},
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
