// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    identity::Incarnation,
    index_catalog::{IndexId, SourceRootId},
};
use anyhow::{Context, Result};

fn at(path: &str) -> Location {
    Location {
        index_id: IndexId::from_identity(Incarnation::from_bytes([1; 16])),
        source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([2; 16])),
        path: path.into(),
    }
}

fn to(path: &str) -> Became {
    Became::Renamed(path.into())
}

/// Each kind has its own number and its own list. A folder that moved together
/// with the one around it has no line, and like a renamed one it is no missing
/// path. An untracked folder can still be missing.
#[test]
fn every_kind_is_counted_and_listed_for_itself() -> Result<()> {
    let found = vec![
        (at("d"), to("open/d")),
        (at("a"), to("b")),
        (at("a/inner"), Became::MovedAlong),
        (at("u"), Became::Untracked),
        (at("p"), Became::Unplaced),
    ];
    let paths: Vec<_> = accounted(&found).into_iter().map(|at| at.path).collect();
    assert_eq!(paths, ["a", "a/inner", "d", "p"]);
    let report = report(found.clone(), true, 128, 4096).context("a report")?;
    assert_eq!(
        serde_json::to_value(&report)?,
        serde_json::json!({
            "renamed_total": 2,
            "untracked_total": 1,
            "unplaced_total": 1,
            "truncated": false,
            "folders": [
                {"from": at("a"), "to": "b"},
                {"from": at("d"), "to": "open/d"},
            ],
            "untracked": [at("u")],
            "unplaced": [at("p")],
        })
    );
    assert!(
        super::report(found, false, 128, 4096)
            .context("a report")?
            .truncated
    );
    let along = vec![(at("a/inner"), Became::MovedAlong)];
    assert_eq!(super::report(along, true, 128, 4096), None);
    assert_eq!(super::report(vec![], true, 128, 4096), None);
    Ok(())
}

/// The numbers stay right when the lists are cut, and the folder that pauses
/// the updates is named first.
#[test]
fn numbers_stay_and_lists_are_cut_to_the_entries_and_the_room() -> Result<()> {
    let mut found: Vec<_> = (0..200)
        .map(|n| (at(&format!("a{n:03}")), to(&format!("b{n:03}"))))
        .collect();
    found.push((at("z"), Became::Unplaced));
    found.push((at("y"), Became::Untracked));
    let shown = |entries, room| -> Result<_> {
        let report = report(found.clone(), true, entries, room).context("a report")?;
        assert_eq!(
            (
                report.renamed_total,
                report.untracked_total,
                report.unplaced_total
            ),
            (200, 1, 1)
        );
        assert!(report.truncated);
        let bytes = serde_json::to_vec(&report)?.len();
        assert!(bytes + FIELD_BYTES <= room, "{bytes} in {room}");
        Ok((
            report.unplaced.len(),
            report.untracked.len(),
            report.folders.len(),
        ))
    };
    assert_eq!(shown(128, 64 * 1024)?, (1, 1, 126));
    assert_eq!(shown(1, 64 * 1024)?, (1, 0, 0));
    assert_eq!(shown(0, 64 * 1024)?, (0, 0, 0));
    let (unplaced, untracked, folders) = shown(128, 2048)?;
    assert_eq!((unplaced, untracked), (1, 1));
    assert!((1..126).contains(&folders), "{folders}");
    assert_eq!(
        report(found.clone(), true, 128, 64),
        None,
        "not even the numbers fit"
    );
    Ok(())
}
