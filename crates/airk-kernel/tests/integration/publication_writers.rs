// SPDX-License-Identifier: Apache-2.0
//! Original local protocol fixtures qualify publication, not real provider quality.
use super::current_inspection::InspectCurrent;
use airk_core::ArtifactSource;
use airk_ingest::providers::{LiveRequest, ProviderCommand};
use airk_kernel::Kernel;
use airk_store::FileStore;
use anyhow::{Result, ensure};
use std::{fs, path::Path, process::Command};

fn producer(program: &Path, mode: Option<&str>) -> ProviderCommand {
    ProviderCommand {
        program: program.into(),
        args: mode.into_iter().map(str::to_owned).collect(),
        timeout_ms: 30_000,
    }
}

#[test]
fn actual_ctags_and_lsp_writers_publish_reopenable_receipts() -> Result<()> {
    let tools = tempfile::tempdir()?;
    let executable = tools.path().join(if cfg!(windows) {
        "provider.exe"
    } else {
        "provider"
    });
    let compiled = Command::new("rustc")
        .arg("--edition=2024")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/publication_provider.rs"))
        .arg("-o")
        .arg(&executable)
        .output()?;
    ensure!(
        compiled.status.success(),
        "fixture compile failed: {}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::create_dir(root.path().join("src"))?;
    let source = "pub fn one() -> u32 { 1 }\n";
    fs::write(root.path().join("src/lib.rs"), source)?;
    fs::write(
        root.path().join("Cargo.toml"),
        "[package]\nname = \"original\"\nversion = \"0.1.0\"\n",
    )?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.index()?;
    let store = FileStore::new(data.path().join("collections-1.2/default"));
    let baseline = store.current_test_catalog()?.unwrap();
    let native = baseline.load_artifact("src/lib.rs")?.facts;
    let mut parent = baseline.token;
    for adapter in ["ctags", "lsp"] {
        let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
        kernel.run_provider(
            adapter,
            &LiveRequest {
                command: producer(&executable, (adapter == "lsp").then_some("lsp")),
                producer: "original-publication-fixture".into(),
                producer_version: "1".into(),
                build_inputs: vec!["Cargo.toml".into()],
                paths: vec!["src/lib.rs".into()],
            },
        )?;
        super::current_inspection::assert_plain_import_uses_strict_reads(&store)?;
        let catalog = store.current_test_catalog()?.unwrap();
        assert!(catalog.token.generation > parent.generation);
        assert_eq!(catalog.snapshot.imported_facts.len(), 1);
        assert_eq!(catalog.snapshot.imported_facts[0].name, "one");
        assert_eq!(
            serde_json::to_value(catalog.load_artifact("src/lib.rs")?.facts)?,
            serde_json::to_value(&native)?
        );
        parent = catalog.token;
        let reopened = Kernel::open(root.path(), Some(data.path().into()))?;
        assert_eq!(
            reopened.file_info("src/lib.rs")?.generation,
            parent.generation
        );
        assert_eq!(fs::read_to_string(root.path().join("src/lib.rs"))?, source);
    }
    Ok(())
}
