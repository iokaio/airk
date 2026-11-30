// SPDX-License-Identifier: Apache-2.0

use std::{
    fs,
    path::{Path, PathBuf},
};

const LEGACY_ENTRY: &str = concat!("admit_", "legacy_after_read");

fn references(path: &Path) -> usize {
    fs::read_to_string(path)
        .unwrap()
        .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
        .filter(|word| *word == LEGACY_ENTRY)
        .count()
}

fn walk(root: &Path, sources: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let file_type = entry.file_type().unwrap();
        if file_type.is_dir() {
            walk(&entry.path(), sources);
        } else if file_type.is_file() && entry.path().extension().is_some_and(|ext| ext == "rs") {
            sources.push(entry.path());
        }
    }
}

#[test]
fn legacy_admission_is_confined_to_unmigrated_modules() {
    // Remove each caller as it migrates. Delete the compatibility entry point once this is empty.
    let allowed = [
        "api_docs.rs",
        "behavior.rs",
        "claims.rs",
        "definitions.rs",
        "diagnostic.rs",
        "expectations.rs",
        "persisted.rs",
        "proposals.rs",
        "prose.rs",
        "regression.rs",
        "revision_history.rs", // Legacy N12 and N33 dispatch only.
    ];
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/service_runtime/agent_hooks");
    let owner = root.join("admission.rs");
    assert_eq!(references(&owner), 1, "the definition only");
    assert_eq!(references(&root.with_extension("rs")), 1, "the import only");
    assert_eq!(
        references(&root.join("revision_history.rs")),
        3,
        "the import and the N12 and N33 legacy calls only"
    );

    let mut sources = Vec::new();
    walk(&root, &mut sources);
    let mut observed = sources
        .iter()
        .filter(|path| **path != owner && references(path) != 0)
        .map(|path| {
            path.strip_prefix(&root)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/")
        })
        .collect::<Vec<_>>();
    observed.sort_unstable();
    assert_eq!(observed, allowed);
}
