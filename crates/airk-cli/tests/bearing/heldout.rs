// SPDX-License-Identifier: Apache-2.0
use super::format::CaseBook;
use airk_core::identity::framed_digest;
use anyhow::{Result, ensure};
use std::{collections::BTreeSet, fs::File, io::Read, path::Path};

pub(super) const CASES_ENV: &str = "AIRK_BEARING_HELDOUT_CASES";
pub(super) const EXPECTATIONS_ENV: &str = "AIRK_BEARING_EXPECTATIONS";
const MAX_INPUT_BYTES: u64 = 1024 * 1024;

pub(super) fn merge(book: &mut CaseBook, path: Option<&Path>, checkout: &Path) -> Result<()> {
    let Some(path) = path else { return Ok(()) };
    let bytes = read_outside_checkout(path, checkout, "held-out case book")?;
    let mut extra: CaseBook = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|text| toml::from_str(text).ok())
        .ok_or_else(|| anyhow::anyhow!("invalid held-out case book"))?;
    ensure!(
        extra.schema == book.schema,
        "unsupported held-out case schema"
    );

    ensure!(
        extra
            .sources
            .keys()
            .all(|name| !book.sources.contains_key(name)),
        "held-out source name collision"
    );
    let mut variants: BTreeSet<_> = book
        .cases
        .iter()
        .map(|case| (case.id.as_str(), case.variant.as_str()))
        .collect();
    ensure!(
        extra
            .cases
            .iter()
            .all(|case| variants.insert((&case.id, &case.variant))),
        "held-out case ID/variant collision"
    );
    let first_held_out = book.cases.len();
    book.sources.append(&mut extra.sources);
    book.cases.append(&mut extra.cases);
    book.validate()
        .map_err(|_| anyhow::anyhow!("invalid held-out case book"))?;

    // Use the existing scenario identity as input, without exposing subset or
    // variant text. The alias is independent of the observation and label data.
    let mut keys: BTreeSet<_> = book.cases.iter().map(|case| case.key()).collect();
    for case in &mut book.cases[first_held_out..] {
        let digest = framed_digest(b"bearing-heldout-scenario/1", &[case.key().as_bytes()]);
        let key = format!("{}.heldout.{digest}", case.id);
        ensure!(keys.insert(key.clone()), "held-out scenario key collision");
        case.held_out_key = Some(key);
    }
    Ok(())
}

pub(super) fn read_outside_checkout(path: &Path, checkout: &Path, kind: &str) -> Result<Vec<u8>> {
    let unreadable = || anyhow::anyhow!("could not read the {kind}");
    let path = path.canonicalize().map_err(|_| unreadable())?;
    let checkout = checkout
        .canonicalize()
        .map_err(|_| anyhow::anyhow!("could not resolve the checkout"))?;
    ensure!(
        !inside(&path, &checkout),
        "{kind} must be outside the checkout"
    );
    let metadata = path.metadata().map_err(|_| unreadable())?;
    ensure!(metadata.is_file(), "{kind} must be a regular file");
    ensure!(
        metadata.len() <= MAX_INPUT_BYTES,
        "{kind} exceeds the size limit"
    );
    let file = File::open(path).map_err(|_| unreadable())?;
    ensure!(
        file.metadata().is_ok_and(|metadata| metadata.is_file()),
        "{kind} must be a regular file"
    );
    let mut bytes = Vec::new();
    file.take(MAX_INPUT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| unreadable())?;
    ensure!(
        bytes.len() as u64 <= MAX_INPUT_BYTES,
        "{kind} exceeds the size limit"
    );
    Ok(bytes)
}

fn inside(path: &Path, checkout: &Path) -> bool {
    #[cfg(windows)]
    {
        let mut parts = path.components();
        checkout.components().all(|base| {
            parts
                .next()
                .is_some_and(|part| part.as_os_str().eq_ignore_ascii_case(base.as_os_str()))
        })
    }
    #[cfg(not(windows))]
    {
        path.starts_with(checkout)
    }
}
