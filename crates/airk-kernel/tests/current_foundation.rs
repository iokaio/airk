// SPDX-License-Identifier: Apache-2.0
//! Qualifies real DiskANN algorithms across the authenticated store/journal boundary.
use airk_core::{
    SearchQuery,
    graph_storage::{GraphHead, GraphScope, PreparedGraphDelta},
    identity::{Incarnation, Sha256Digest, framed_digest},
};
use airk_retrieval::vector::mutable::{self, MutableDiskIndex};
use airk_store::{
    FileStore,
    current::lexical::LexicalManifest,
    current::{
        CurrentHead, CurrentScope, PendingTransaction,
        graph::{GraphOverlay, GraphOverlayLimits, SealedGraph},
    },
    quota::{Quota, Reservation},
};
use anyhow::{Context, Result};
use std::{sync::Arc, time::Instant};

const DIMENSIONS: usize = 8;
const CAPACITY: u64 = 16 * 1024 * 1024;

#[path = "current_foundation/update.rs"]
mod current_update;

fn pipeline() -> Sha256Digest {
    framed_digest(b"current-foundation-original-fixture/1", &[])
}
fn key(id: u32) -> Sha256Digest {
    framed_digest(b"current-foundation-input/1", &[&id.to_be_bytes()])
}
fn vector(id: u32) -> Vec<f32> {
    let mut state = u64::from(id) + 0x1234_5678;
    let mut vector: Vec<f32> = (0..DIMENSIONS)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            ((state % 20_001) as f32 - 10_000.0) / 10_000.0
        })
        .collect();
    let norm = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
    for value in &mut vector {
        *value /= norm;
    }
    vector
}
struct Fixture {
    _directory: tempfile::TempDir,
    quota: Quota,
    store: FileStore,
    scope: CurrentScope,
}
impl Fixture {
    fn new() -> Result<Self> {
        Self::with_pipeline(pipeline())
    }
    fn with_pipeline(embedding_pipeline: Sha256Digest) -> Result<Self> {
        let directory = unlinked_tempdir()?;
        let quota = Quota::open(directory.path().join("state"))?;
        let store = FileStore::new(quota.root().join("collections-1.2/foundation"));
        std::fs::create_dir_all(store.directory())?;
        let scope = CurrentScope {
            collection: "foundation".into(),
            root: directory
                .path()
                .join("original-source")
                .to_string_lossy()
                .into_owned(),
            incarnation: Incarnation::from_bytes([1; 16]),
        };
        let graph_scope = GraphScope {
            collection: scope.collection.clone(),
            root: scope.root.clone(),
            incarnation: scope.incarnation,
            graph_instance: Incarnation::from_bytes([2; 16]),
            specification: mutable::specification(DIMENSIONS, embedding_pipeline)?,
            record_bytes: mutable::record_bytes(DIMENSIONS)?,
        };
        let manifest = LexicalManifest::empty()?;
        let manifest_bytes = manifest.canonical_bytes()?;
        let head = CurrentHead {
            version: 2,
            scope: scope.clone(),
            sequence: 0,
            artifact_root: airk_store::current::map::empty_root(&scope)?,
            lexical_sequence: 0,
            lexical_commit: manifest.digest()?,
            graph_head: GraphHead::empty(graph_scope)?,
        };
        let lock = store.lock()?;
        let mut current = store.current_write(&lock, &quota, &scope, CAPACITY)?;
        let initial_token = head.token()?;
        current.initialize(head)?;
        current.install_initial_lexical_manifest(&initial_token, &manifest_bytes)?;
        drop(current);
        drop(lock);
        Ok(Self {
            _directory: directory,
            quota,
            store,
            scope,
        })
    }
    fn candidate(&self) -> Result<(Reservation, CurrentHead, Arc<GraphOverlay>)> {
        let reservation = self
            .quota
            .reserve(&self.scope.collection, 8 * 1024 * 1024)?;
        let read = self.store.current_read(&self.scope)?;
        let head = read.head().clone();
        let overlay = Arc::new(GraphOverlay::new(
            &reservation,
            read,
            GraphOverlayLimits {
                maximum_bytes: 4 * 1024 * 1024,
                ..Default::default()
            },
        )?);
        Ok((reservation, head, overlay))
    }
    fn seal(overlay: Arc<GraphOverlay>) -> Result<SealedGraph> {
        Arc::try_unwrap(overlay)
            .map_err(|_| anyhow::anyhow!("DiskANN retained its overlay"))?
            .seal()
    }
    fn prepare(&self, head: &CurrentHead, graph: &SealedGraph) -> Result<PendingTransaction> {
        let mut target = head.clone();
        target.sequence += 1;
        target.graph_head = graph.descriptor().target.clone();
        let lock = self.store.lock()?;
        self.store
            .current_write(&lock, &self.quota, &self.scope, CAPACITY)?
            .prepare(&head.token()?, target, graph, &[], None)
    }
    fn publish(&self, head: &CurrentHead, graph: &SealedGraph) -> Result<CurrentHead> {
        let pending = self.prepare(head, graph)?;
        let lock = self.store.lock()?;
        let mut current = self
            .store
            .current_write(&lock, &self.quota, &self.scope, CAPACITY)?;
        current.mark_applying(&pending)?;
        current.commit(&pending, pending.target.lexical_commit)?;
        current.head()
    }
    fn populate(&self, count: u32) -> Result<CurrentHead> {
        let (_reservation, head, overlay) = self.candidate()?;
        let mut graph = MutableDiskIndex::create(overlay.clone(), DIMENSIONS, pipeline())?;
        for id in 1..=count {
            assert_eq!(graph.insert(key(id), &vector(id))?, id);
        }
        drop(graph);
        let sealed = Self::seal(overlay)?;
        self.publish(&head, &sealed)
    }
}

fn unlinked_tempdir() -> Result<tempfile::TempDir> {
    // Model guards require real ancestors; macOS exposes temporary paths through /var.
    Ok(tempfile::Builder::new().tempdir_in(std::env::temp_dir().canonicalize()?)?)
}

#[test]
fn current_reader_refuses_the_legacy_graph_store_without_modifying_it() -> Result<()> {
    let fixture = Fixture::new()?;
    let legacy = fixture.store.directory().join("current.sqlite3");
    let owner = fixture.store.directory().join("current-owner.json");
    let original_db = std::fs::read(&legacy)?;
    let original_owner = std::fs::read(&owner)?;
    let quota = fixture.quota.status()?.reserved_bytes;

    for _ in 0..2 {
        let error = fixture
            .store
            .current_read(&fixture.scope)
            .err()
            .context("the old DiskANN store was exposed as a current snapshot")?;
        assert!(error.is::<airk_store::index::IncompatibleIndex>());
        assert!(!fixture.store.plain_index_present()?);
        assert_eq!(std::fs::read(&legacy)?, original_db);
        assert_eq!(std::fs::read(&owner)?, original_owner);
        assert_eq!(fixture.quota.status()?.reserved_bytes, quota);
    }
    Ok(())
}

#[test]
#[ignore = "release timing qualification; run without competing builds or tests"]
fn authenticated_mutable_diskann_workload_measurement() -> Result<()> {
    for sample in 0..5 {
        let fixture = Fixture::new()?;
        let started = Instant::now();
        fixture.populate(512)?;
        let initial_us = started.elapsed().as_micros();
        for operation in ["append-10-percent", "delete-one"] {
            let started = Instant::now();
            let (reservation, head, overlay) = fixture.candidate()?;
            let mut graph =
                MutableDiskIndex::open_overlay(overlay.clone(), DIMENSIONS, pipeline())?;
            if operation == "append-10-percent" {
                for id in 513..=563 {
                    assert_eq!(graph.insert(key(id), &vector(id))?, id);
                }
            } else {
                graph.set_live(17, key(17), false)?;
            }
            let io = graph.io_statistics();
            drop(graph);
            let sealed = Fixture::seal(overlay)?;
            let preparation_us = started.elapsed().as_micros();
            let publish_started = Instant::now();
            fixture.publish(&head, &sealed)?;
            let publication_us = publish_started.elapsed().as_micros();
            println!(
                "{}",
                serde_json::json!({"sample":sample,"operation":operation,
                "initial_us":initial_us,"preparation_us":preparation_us,"publication_us":publication_us,
                "record_reads":io.record_reads,"record_writes":io.record_writes,
                "store":sealed.statistics()})
            );
            drop(sealed);
            drop(reservation);
        }
    }
    Ok(())
}
