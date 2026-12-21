// SPDX-License-Identifier: Apache-2.0
//! Each publication carries the bodies that it writes. Equal bodies of another
//! source root, another folder or an earlier attempt have nothing to do with it.
use super::*;
use airk_core::{index_catalog::SourceRootId, scoped_reads::SourceDescriptor};
use std::path::Path;

fn id(byte: u8) -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([byte; 16]))
}

/// A folder whose catalog names these source roots, the first one included.
fn catalog(folder: &Folder, roots: &[&Path]) -> Result<()> {
    let sources = roots.iter().zip(1..).map(|(root, byte)| {
        Ok(SourceDescriptor {
            source_root_id: id(byte),
            original_root: root.to_str().context("UTF-8 fixture")?.into(),
        })
    });
    folder
        .kernel
        .observe_catalog_sources(sources.collect::<Result<_>>()?)
}

/// The source roots with stored lists. Each of them has both lists.
fn examined(folder: &Folder) -> Result<Vec<SourceRootId>> {
    let read = folder.kernel.current_reader()?;
    let omitted: Vec<_> = read.omitted_files()?.into_keys().collect();
    let repositories: Vec<_> = read.source_boundaries()?.into_keys().collect();
    assert_eq!(omitted, repositories);
    Ok(omitted)
}

/// Neither root has a repository or leaves out a file, so their lists are equal.
#[test]
fn two_source_roots_with_equal_lists_are_published_together() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    let docs = folder.root.with_file_name("docs");
    std::fs::create_dir(&docs)?;
    std::fs::write(docs.join("b.txt"), "beta\n")?;
    let docs = docs.canonicalize()?;
    folder.kernel.add_root("docs", &docs)?;
    catalog(&folder, &[&folder.root, &docs])?;
    folder.run(1, 0)?;
    assert_eq!(examined(&folder)?, [id(1), id(2)]);
    let read = folder.kernel.current_reader()?;
    let omitted = read.omitted_files()?;
    assert_eq!(omitted[&id(1)], omitted[&id(2)]);
    let repositories = read.source_boundaries()?;
    assert_eq!(repositories[&id(1)], repositories[&id(2)]);
    assert_eq!(folder.files()?, ["@docs/b.txt", "a.txt"]);
    Ok(())
}

/// A folder with an index and no lists yet. The next scan rewrites every file,
/// in more than one batch, and stores the lists of its one root.
fn before_its_lists() -> Result<Folder> {
    let folder = Folder::large()?;
    folder.run(1, 0)?;
    assert_eq!(examined(&folder)?, []);
    catalog(&folder, &[&folder.root])?;
    folder.rewrite_large("rewritten")?;
    Ok(folder)
}

/// One folder publishes from beginning to end while the other one has its last
/// bodies ready and not staged, and again while it is about to commit them.
#[test]
fn two_folders_with_equal_bodies_publish_at_the_same_moment() -> Result<()> {
    for at in [Step::Publishing, Step::Committing] {
        let (one, two) = (before_its_lists()?, before_its_lists()?);
        let kernel = two.kernel.clone();
        let reached = Arc::new(AtomicBool::new(false));
        let ran = reached.clone();
        observing_steps(
            move |step| {
                if step == at {
                    let kernel = kernel.clone();
                    // Its own thread, because this one is inside a publication.
                    std::thread::spawn(move || {
                        kernel.refresh_service_sources(Folder::request(2, 0))
                    })
                    .join()
                    .expect("the second folder's thread")?;
                    ran.store(true, Ordering::SeqCst);
                }
                Ok(())
            },
            || one.run(2, 0),
        )
        .with_context(|| format!("{at:?}"))?;
        assert!(reached.load(Ordering::SeqCst), "{at:?} was reached");
        for folder in [&one, &two] {
            assert_eq!(examined(folder)?, [id(1)], "{at:?}");
        }
    }
    Ok(())
}

/// A publication that stopped leaves nothing that the next one could miss.
#[test]
fn the_next_publication_after_an_interrupted_one_has_its_own_bodies() -> Result<()> {
    for at in [Step::Publishing, Step::Committing] {
        let folder = before_its_lists()?;
        let before = folder.selected()?;
        let error = observing_steps(
            move |step| {
                anyhow::ensure!(step != at, "stopped by the test");
                Ok(())
            },
            || folder.run(2, 0),
        )
        .err()
        .with_context(|| format!("stopped at {at:?} and still completed"))?;
        assert!(format!("{error:#}").contains("stopped by the test"));
        assert_eq!(folder.selected()?, before, "{at:?}");
        assert_eq!(examined(&folder)?, []);

        // The same sources and the same lists, in a second attempt.
        folder.run(3, 0)?;
        assert_eq!(examined(&folder)?, [id(1)], "{at:?}");
    }
    Ok(())
}
