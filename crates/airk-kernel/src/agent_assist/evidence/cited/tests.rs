// SPDX-License-Identifier: Apache-2.0
//! The look for copies at and one past each of its bounds, over a small real
//! index.
use super::*;
use crate::agent_assist::evidence::fixture::{Indexed, indexed, member, without};
use sha2::{Digest, Sha256};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

const CITED: &str = "fn cited() {}\n";
const OTHER: &str = "fn other() {}\n";

/// Paths, number and completeness of what one look found.
type Seen = (Vec<String>, u32, bool);

fn look(folder: &Indexed, withheld: &[&str], sought: Sought, looks: usize) -> Result<Seen> {
    let read = folder.kernel.current_reader()?;
    let asked = Arc::new(AtomicUsize::new(0));
    let found = copies(
        &read,
        &airk_ingest::remembered_folders::RememberedFolders::none(),
        &member(),
        &without(withheld),
        Sha256Digest::from_bytes(Sha256::digest(CITED).into()),
        sought,
        Instant::now() + Duration::from_secs(60),
        &(Arc::new(move || asked.fetch_add(1, Ordering::Relaxed) >= looks) as _),
    )?;
    Ok((
        found.places.into_iter().map(|place| place.path).collect(),
        found.count,
        found.complete,
    ))
}

fn seen(paths: &[&str], complete: bool) -> Seen {
    (
        paths.iter().map(|path| (*path).to_owned()).collect(),
        paths.len() as u32,
        complete,
    )
}

#[test]
fn a_look_for_copies_that_a_bound_ends_is_incomplete() -> Result<()> {
    let folder = indexed(&[
        ("a.rs", CITED),
        ("b.rs", OTHER),
        ("c.rs", CITED),
        ("d.rs", OTHER),
    ])?;
    let sought = |page, pages, checked| Sought {
        page,
        pages,
        checked,
    };
    for (bounds, paths, complete) in [
        // Two pages of two files are the whole selection, and one is not.
        (sought(2, 2, 2), &["a.rs", "c.rs"][..], true),
        (sought(2, 1, 2), &["a.rs"][..], false),
        (sought(1, 4, 2), &["a.rs", "c.rs"][..], true),
        (sought(1, 3, 2), &["a.rs", "c.rs"][..], false),
        // A second copy that is not looked at may be one.
        (sought(8, 1, 1), &["a.rs"][..], false),
    ] {
        assert_eq!(
            look(&folder, &[], bounds, usize::MAX)?,
            seen(paths, complete)
        );
    }
    // Out of time before the first file.
    assert_eq!(look(&folder, &[], sought(8, 1, 8), 0)?, seen(&[], false));
    Ok(())
}

#[test]
fn withheld_copies_use_up_no_bound_and_are_not_told() -> Result<()> {
    let folder = indexed(&[
        ("a/one.rs", CITED),
        ("a/three.rs", CITED),
        ("a/two.rs", CITED),
        ("z.rs", CITED),
    ])?;
    let tight = Sought {
        page: 1,
        pages: 1,
        checked: 1,
    };
    assert_eq!(
        look(&folder, &["a"], tight, usize::MAX)?,
        seen(&["z.rs"], true)
    );
    Ok(())
}

#[test]
fn a_copy_that_changed_or_left_since_the_index_is_none() -> Result<()> {
    let folder = indexed(&[("a.rs", CITED), ("b.rs", CITED), ("c.rs", CITED)])?;
    folder.write("a.rs", OTHER)?;
    folder.remove("b.rs")?;
    assert_eq!(
        look(&folder, &[], Sought::service(), usize::MAX)?,
        seen(&["c.rs"], true)
    );
    Ok(())
}
