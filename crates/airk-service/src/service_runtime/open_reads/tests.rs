// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_catalog_control::catalog_admission::MAX_AGENT_SELECTIONS;
use airk_core::{
    agent_availability::{AvailabilitySnapshot, FolderPolicy},
    catalog_management::CatalogSource,
    group_rules::{
        GroupMember, GroupRule, GroupSummary, RootWitness, RuleId, RuleMode, RuleReviewReason,
    },
    identity::Sha256Digest,
    index_catalog::{
        CatalogRevision, IndexDefinition, IndexId, QueryProject, QueryProjectId, SourceImportState,
        SourceRootId,
    },
    location_selection::{Location, LocationRequest},
    read_scope::ReadAudience,
    service::ProjectRegistration,
};
use airk_kernel::location_resolution::{BaseChoice, Target, Within};
use std::{collections::BTreeSet, sync::Mutex};

fn id(byte: u8) -> Incarnation {
    Incarnation::from_bytes([byte; 16])
}

/// One folder, "Payments".
fn listing() -> CatalogListing {
    let revision = CatalogRevision::INITIAL;
    CatalogListing {
        namespace: id(8),
        revision: Some(revision),
        indexes: vec![IndexDefinition {
            id: IndexId::from_identity(id(1)),
            name: "Payments".into(),
            backing: ProjectRegistration::new(
                "/w/payments".into(),
                "/w/payments-data".into(),
                "main".into(),
            )
            .unwrap(),
            definition_revision: revision,
            source_revision: revision,
            policy: None,
            tombstone: false,
            index_data: None,
            source_import: SourceImportState::Complete,
            description: None,
        }],
        projects: Vec::new(),
        memberships: Vec::new(),
        sources: Vec::new(),
    }
}

/// Find names a folder before anything has asked whether the agent may read it.
/// When no lease is left, a folder that exists is refused exactly like a name
/// that does not, so the full plane tells no one which names resolve.
#[test]
fn a_full_lease_plane_does_not_tell_a_known_name_from_an_unknown_one() {
    let mut nonce = 0u128;
    let mut plane = agent_plane::AgentPlane::new(
        id(9),
        Box::new(|| 1_000),
        Box::new(move || {
            nonce += 1;
            Incarnation::from_bytes(nonce.to_be_bytes())
        }),
        Box::new(|_| Ok(())),
    );
    let listing = listing();
    let asked = |plane: &mut agent_plane::AgentPlane, name: &str| {
        let names = [name.to_owned()];
        let named = agent_scope::named_scope(
            &listing,
            agent_scope::Requested::Named {
                indexes: &names,
                sets: &[],
            },
        );
        let mut leased = None;
        let answer = leased_base(&listing, named, |identity, revision| {
            let (lease, _) = plane.lease(id(200), identity, revision);
            leased = Some(lease.as_ref().err().copied());
            lease.map_err(|_| AGENT_SELECTION_CAPACITY)
        });
        (
            answer
                .map(|(base, _)| base.index_ids)
                .map_err(super::super::evidence_read::agent_refusal),
            leased,
        )
    };
    // With room, the name resolves and gets its lease.
    let (healthy, leased) = asked(&mut plane, "Payments");
    assert_eq!(healthy.unwrap(), [listing_folder()]);
    assert_eq!(leased, Some(None));
    drop(plane.close());
    for n in 0..MAX_AGENT_SELECTIONS {
        let connection = Incarnation::from_bytes((n as u128 + 1).to_be_bytes());
        let scope = Sha256Digest::from_bytes([7; 32]);
        plane
            .lease(connection, scope, CatalogRevision::INITIAL)
            .0
            .unwrap();
    }
    let (known, leased) = asked(&mut plane, "Payments");
    // The known name did reach the full plane.
    assert_eq!(leased, Some(Some(agent_plane::LeaseRefused::Capacity)));
    let (unknown, leased) = asked(&mut plane, "Nowhere");
    assert_eq!(leased, None);
    let (known, unknown) = (known.unwrap_err(), unknown.unwrap_err());
    assert_eq!(known, unknown);
    assert_eq!(
        known["structuredContent"]["error"]["code"],
        "scoped_read_unavailable"
    );
}

fn listing_folder() -> IndexId {
    IndexId::from_identity(id(1))
}

const TEAM: QueryProjectId = QueryProjectId::from_identity(Incarnation::from_bytes([30; 16]));
/// The witness that the owner reviewed for both roots of `team`.
const REVIEWED: RootWitness = RootWitness(Sha256Digest::from_bytes([7; 32]));

fn folder(byte: u8) -> IndexId {
    IndexId::from_identity(id(byte))
}

fn root(byte: u8) -> SourceRootId {
    SourceRootId::from_identity(id(byte + 10))
}

/// Folder 1 at `/w/payments` and folder 2 at `/w/private`. The group Team takes
/// `src` and `docs` of the first without `src/vendor`, and all of the second.
fn team() -> CatalogListing {
    let mut listing = listing();
    let revision = CatalogRevision::INITIAL;
    let private = IndexDefinition {
        id: folder(2),
        name: "Private".into(),
        ..listing.indexes[0].clone()
    };
    listing.indexes.push(private);
    listing.sources = [(1, "/w/payments"), (2, "/w/private")]
        .map(|(byte, path)| CatalogSource {
            id: root(byte),
            index_id: folder(byte),
            canonical_path: path.into(),
            owner: true,
            enabled: true,
            aliases: Vec::new(),
        })
        .into();
    let rule = |byte, mode, path: &str| {
        let at = Location {
            index_id: folder(byte),
            source_root_id: root(byte),
            path: path.into(),
        };
        GroupRule {
            id: RuleId::group(TEAM, &at, mode),
            at,
            mode,
            reviewed_root: REVIEWED,
            review: None,
        }
    };
    let rules = [
        vec![
            rule(1, RuleMode::Subtree, "src"),
            rule(1, RuleMode::Exclude, "src/vendor"),
            rule(1, RuleMode::Subtree, "docs"),
        ],
        vec![rule(2, RuleMode::Subtree, "")],
    ];
    listing.projects = vec![QueryProject {
        id: TEAM,
        name: "Team".into(),
        definition_revision: revision,
        scope_revision: revision,
        defaults_revision: revision,
        default_indexes: Vec::new(),
        description: None,
        group: GroupSummary::of(&rules.concat()),
    }];
    listing.memberships = [1, 2]
        .into_iter()
        .zip(rules)
        .map(|(byte, rules)| GroupMember {
            project_id: TEAM,
            index_id: folder(byte),
            revision,
            rules,
        })
        .collect();
    listing
}

/// One look: the root and the directories below it.
type Asked = (PathBuf, Vec<String>);

/// What the test's file system was asked, and what it answers. The drive of
/// `/w/private` hangs until the test ends.
#[derive(Clone)]
struct Disk {
    asked: Arc<Mutex<Vec<Asked>>>,
    hangs: Arc<Mutex<std::sync::mpsc::Receiver<()>>>,
    begun: tokio::sync::mpsc::UnboundedSender<()>,
    witness: Option<RootWitness>,
    missing: &'static str,
}

impl Disk {
    fn look(&self, root: &Path, paths: &[String]) -> Option<RootLook> {
        (self.asked.lock().unwrap()).push((root.to_path_buf(), paths.to_vec()));
        if root == Path::new("/w/private") {
            let _ = self.begun.send(());
            let _ = self.hangs.lock().unwrap().recv();
        }
        Some(RootLook {
            witness: self.witness,
            directories: paths.iter().map(|path| path != self.missing).collect(),
        })
    }

    fn asked(&self) -> Vec<Asked> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }
}

fn payments_asked() -> Asked {
    (
        PathBuf::from("/w/payments"),
        ["src", "src/vendor", "docs"].map(String::from).to_vec(),
    )
}

/// The drive of one member hangs. An agent that may not read that member, and
/// an owner whose window or request leaves it out, are answered as if it were
/// not there: its place is never asked for. A read that uses it ends with its
/// time, says that it may be repeated, and holds up no other read.
#[tokio::test]
async fn a_member_that_a_read_does_not_use_is_never_looked_at() {
    let listing = team();
    let base = BaseChoice {
        folders: Vec::new(),
        groups: vec![TEAM],
    };
    let policy = |byte, available| FolderPolicy {
        index_id: folder(byte),
        roots: [root(byte)].into(),
        available,
        exclusions: Vec::new(),
    };
    let shared = AvailabilitySnapshot::project(
        3,
        &[policy(1, true), policy(2, false)],
        &[],
        &BTreeSet::new(),
    );
    let whole = LocationRequest::default();
    let typed: LocationRequest = serde_json::from_value(json!({
        "include": [{"mode": "subtree", "at": {"folder": "Payments", "path": "src"}}],
    }))
    .unwrap();
    let payments = [folder(1)];
    let owner = ReadSelection {
        listing: &listing,
        base: &base,
        within: Within::default(),
        audience: ReadAudience::Owner,
        availability: None,
        request: &whole,
        target: Target::Selection,
    };
    let agent = ReadSelection {
        audience: ReadAudience::Agent,
        availability: Some(&shared),
        ..owner
    };
    let granted = ReadSelection {
        within: Within {
            held: Some(&payments),
            requested: None,
        },
        ..owner
    };
    let narrowed = ReadSelection {
        within: Within {
            held: None,
            requested: Some(&payments),
        },
        ..owner
    };
    let (_release, hangs) = std::sync::mpsc::channel();
    let (begun, mut hanging) = tokio::sync::mpsc::unbounded_channel();
    let disk = Disk {
        asked: Arc::default(),
        hangs: Arc::new(Mutex::new(hangs)),
        begun,
        witness: Some(REVIEWED),
        missing: "",
    };
    let probes = RootProbes::default();
    let read = async |selection: ReadSelection<'_>, context: &ReadAttemptContext| {
        let disk = disk.clone();
        let look =
            move |root: &Path, paths: &[String], _: &dyn Fn() -> bool| disk.look(root, paths);
        super::super::evidence_read::bounded(context, async {
            Ok(review_places_with(&probes, &selection, context, look)
                .await
                .ok())
        })
        .await
    };
    let context = |limit| ReadAttemptContext::new(Instant::now() + limit, Default::default());
    let long = Duration::from_secs(60);

    // The owner's read of the whole group uses the member, and its caller leaves.
    let whole_read = context(long);
    let (ended, ()) = tokio::join!(read(owner, &whole_read), async {
        hanging.recv().await.unwrap();
        whole_read.cancellation().cancel();
    });
    let ended = ended.expect_err("the read ended early");
    assert_eq!(ended.code, "read_attempt_expired");
    assert!(ended.retryable);
    disk.asked();

    for (name, selection, asked) in [
        ("agent", agent, payments_asked()),
        ("grant", granted, payments_asked()),
        ("window", narrowed, payments_asked()),
        (
            "typed location",
            ReadSelection {
                request: &typed,
                ..owner
            },
            (
                PathBuf::from("/w/payments"),
                ["src", "src/vendor"].map(String::from).to_vec(),
            ),
        ),
        (
            "file",
            ReadSelection {
                target: Target::File {
                    folder: Some("Payments"),
                    path: "docs/guide.md",
                },
                ..owner
            },
            (PathBuf::from("/w/payments"), vec!["docs".to_owned()]),
        ),
    ] {
        // The member's one probe still hangs, so a read that waited for it
        // could not answer within its time.
        let answer = read(selection, &context(long)).await;
        assert!(matches!(answer, Ok(Some(None))), "{name}");
        assert_eq!(disk.asked(), [asked], "{name}");
    }

    // Reads that need it expire one after another and add no call.
    for _ in 0..3 {
        let ended = read(owner, &context(Duration::from_millis(20))).await;
        assert_eq!(ended.unwrap_err().code, "read_attempt_expired");
        disk.asked();
    }
    assert!(hanging.try_recv().is_err(), "one call waits for the drive");
}

/// Each finding reaches the rule and the group that the reader gets, and a
/// folder that left the library is found without a look at its place.
#[tokio::test]
async fn a_look_adds_what_it_found_to_the_rules_of_the_group() {
    let base = BaseChoice {
        folders: Vec::new(),
        groups: vec![TEAM],
    };
    let request = LocationRequest::default();
    let payments = [folder(1)];
    let found = async |listing: &CatalogListing, witness, missing: &'static str| {
        let selection = ReadSelection {
            listing,
            base: &base,
            within: Within {
                held: Some(&payments),
                requested: None,
            },
            audience: ReadAudience::Owner,
            availability: None,
            request: &request,
            target: Target::Selection,
        };
        let look = move |_: &Path, paths: &[String], _: &dyn Fn() -> bool| {
            Some(RootLook {
                witness,
                directories: paths.iter().map(|path| path != missing).collect(),
            })
        };
        let context = ReadAttemptContext::for_transport(Default::default());
        let reviewed = review_places_with(&RootProbes::default(), &selection, &context, look).await;
        let reviewed = reviewed.unwrap_or_else(|_| panic!("the look of the test answers"));
        reviewed.map(|listing| {
            let rules = listing.memberships[0].rules.iter();
            (
                rules.map(|rule| rule.review).collect::<Vec<_>>(),
                listing.projects[0].group.review.len(),
            )
        })
    };
    use RuleReviewReason::{FolderRemoved, LocationMissing, RootReplaced};
    let listing = team();
    let other = RootWitness(Sha256Digest::from_bytes([8; 32]));
    assert_eq!(found(&listing, Some(REVIEWED), "").await, None);
    // An excluded directory that is gone applies again when it returns.
    assert_eq!(found(&listing, Some(REVIEWED), "src/vendor").await, None);
    assert_eq!(
        found(&listing, Some(REVIEWED), "docs").await,
        Some((vec![None, None, Some(LocationMissing)], 1))
    );
    for witness in [Some(other), None] {
        assert_eq!(
            found(&listing, witness, "").await,
            Some((vec![Some(RootReplaced); 3], 3))
        );
    }
    let mut removed = team();
    removed.sources.remove(0);
    assert_eq!(
        found(&removed, Some(REVIEWED), "").await,
        Some((vec![Some(FolderRemoved); 3], 3))
    );
    // A folder whose sources change is not ready to read, and the read says so.
    let mut changing = team();
    changing.indexes[0].source_import = SourceImportState::PendingMetadata;
    assert_eq!(found(&changing, None, "").await, None);
}

/// The whole group as its owner reads it.
fn whole_group<'a>(
    listing: &'a CatalogListing,
    base: &'a BaseChoice,
    request: &'a LocationRequest,
) -> ReadSelection<'a> {
    ReadSelection {
        listing,
        base,
        within: Within::default(),
        audience: ReadAudience::Owner,
        availability: None,
        request,
        target: Target::Selection,
    }
}

/// The first of two folders answers in the moment its read ends. The answer is
/// not used, the second folder is not opened, and the refusal is that of an
/// expired read.
#[tokio::test]
async fn an_answer_that_comes_as_the_read_ends_opens_no_further_folder() {
    let (listing, request) = (team(), LocationRequest::default());
    let base = BaseChoice {
        folders: Vec::new(),
        groups: vec![TEAM],
    };
    let selection = whole_group(&listing, &base, &request);
    let asked: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
    let (begun, mut hanging) = tokio::sync::mpsc::unbounded_channel();
    let (answers, drive) = std::sync::mpsc::channel::<()>();
    let (told, answered) = std::sync::mpsc::channel::<()>();
    let drive = Arc::new(Mutex::new((drive, told)));
    let look = {
        let asked = asked.clone();
        move |root: &Path, paths: &[String], _: &dyn Fn() -> bool| {
            asked.lock().unwrap().push(root.to_path_buf());
            let _ = begun.send(());
            let drive = drive.lock().unwrap();
            let _ = drive.0.recv();
            let _ = drive.1.send(());
            Some(RootLook {
                witness: Some(REVIEWED),
                directories: vec![true; paths.len()],
            })
        }
    };
    let context = ReadAttemptContext::new(
        Instant::now() + Duration::from_millis(200),
        Default::default(),
    );
    let probes = RootProbes::default();
    let read = super::super::evidence_read::bounded(&context, async {
        Ok(review_places_with(&probes, &selection, &context, look)
            .await
            .is_ok_and(|found| found.is_none()))
    });
    let (ended, ()) = tokio::join!(read, async {
        hanging.recv().await.unwrap();
        // The read is not polled again before its answer is ready and its time
        // is over, because this holds the only thread that polls it.
        answers.send(()).unwrap();
        answered.recv().unwrap();
        while let Some(left) = context.deadline().checked_duration_since(Instant::now()) {
            std::thread::sleep(left + Duration::from_millis(1));
        }
    });
    let ended = ended.expect_err("the read has ended");
    assert_eq!(ended.code, "read_attempt_expired");
    assert!(ended.retryable);
    assert_eq!(asked.lock().unwrap().len(), 1);
}

/// A share that hangs leaves the library, and another takes its place, again and
/// again. Each one that hangs keeps its place in the service, so the calls stop
/// at the limit, and a read then ends with the refusal of an expired one.
#[tokio::test]
async fn a_folder_that_left_the_library_keeps_the_place_of_its_call() {
    let request = LocationRequest::default();
    let base = BaseChoice {
        folders: Vec::new(),
        groups: vec![TEAM],
    };
    let begun: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
    let (answers, drive) = std::sync::mpsc::channel::<()>();
    let drive = Arc::new(Mutex::new(drive));
    let (told, mut began) = tokio::sync::mpsc::unbounded_channel();
    let look = move |root: &Path, paths: &[String], _: &dyn Fn() -> bool| {
        if root.starts_with("/shares") {
            begun.lock().unwrap().push(root.to_path_buf());
            let _ = told.send(begun.lock().unwrap().len());
            let _ = drive.lock().unwrap().recv();
        }
        Some(RootLook {
            witness: Some(REVIEWED),
            directories: vec![true; paths.len()],
        })
    };
    let probes = RootProbes::with_limits(2, 2);
    let read = async |share: &str, context: &ReadAttemptContext| {
        let mut listing = team();
        // Only this share is registered now.
        listing.sources.truncate(1);
        listing.memberships.truncate(1);
        listing.sources[0].canonical_path = share.into();
        let selection = whole_group(&listing, &base, &request);
        super::super::evidence_read::bounded(context, async {
            Ok(
                review_places_with(&probes, &selection, context, look.clone())
                    .await
                    .is_ok_and(|found| found.is_none()),
            )
        })
        .await
    };
    let context = |limit| ReadAttemptContext::new(Instant::now() + limit, Default::default());
    let (short, long) = (Duration::from_millis(20), Duration::from_secs(60));
    for (share, calls) in [("/shares/one/w", 1), ("/shares/two/w", 2)] {
        assert_eq!(read("/w/healthy", &context(long)).await.ok(), Some(true));
        let left = context(long);
        let (ended, ()) = tokio::join!(read(share, &left), async {
            assert_eq!(began.recv().await, Some(calls));
            left.cancellation().cancel();
        });
        assert_eq!(ended.unwrap_err().code, "read_attempt_expired");
    }
    for share in ["/shares/three/w", "/shares/four/w", "/w/healthy"] {
        let ended = read(share, &context(short)).await.unwrap_err();
        assert_eq!(ended.code, "read_attempt_expired", "{share}");
        assert!(ended.retryable, "{share}");
    }
    assert!(began.try_recv().is_err(), "no call began beyond the limit");
    answers.send(()).unwrap();
    assert_eq!(read("/w/healthy", &context(long)).await.ok(), Some(true));
}
