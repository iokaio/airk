// SPDX-License-Identifier: Apache-2.0
//! Execute the maintained six v1 checks only in the registered disposable exporter.
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

pub(super) fn checks(install: &Path, exporter: &Path) -> Result<()> {
    let root = std::env::current_dir()?.canonicalize()?;
    ensure!(
        root == exporter && root.ends_with("source3"),
        "expected registered exporter"
    );
    let check = root.join("checks/test_csv_export.py");
    ensure!(
        check.canonicalize()? == check
            && fs::read(&check)?
                == include_bytes!(
                    "../../../../fixtures/workbench-v2/workspace/exporter/checks/test_csv_export.py"
                ),
        "exporter check differs"
    );
    let selector = install.join("console-test-python.json");
    airk_ipc::endpoint::require_owner_private(&selector)?;
    let (python, expected): (PathBuf, String) = serde_json::from_slice(&fs::read(selector)?)?;
    ensure!(
        python.is_absolute()
            && python
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("python.exe"))
            && python.canonicalize()? == python,
        "expected pinned test interpreter"
    );
    let hash =
        |path: &Path| -> Result<String> { Ok(format!("{:x}", Sha256::digest(fs::read(path)?))) };
    ensure!(hash(&python)? == expected, "test interpreter differs");
    let writer = root.join("src/csv.rs");
    let candidate = root.join("reviews/candidate-v2.rs");
    ensure!(
        writer.canonicalize()? == writer && candidate.canonicalize()? == candidate,
        "redirected test input"
    );
    let before = hash(&writer)?;
    let patch = hash(&candidate)?;
    let private = install.join("tmp");
    let mut command = Command::new(&python);
    command
        .env_clear()
        .current_dir(&private)
        .env("TEMP", &private)
        .env("TMP", &private);
    for name in ["SystemRoot", "WINDIR"] {
        command.env(
            name,
            std::env::var_os(name).context("missing Windows runtime folder")?,
        );
    }
    let result = command
        .args(["-I", "-S", "-B"])
        .arg(&check)
        .arg("-v")
        .output()?;
    let raw = String::from_utf8(result.stderr)?;
    let passed: Vec<_> = raw
        .lines()
        .filter(|line| line.ends_with(" ... ok"))
        .collect();
    ensure!(
        result.status.success()
            && passed.len() == 6
            && raw.lines().any(|line| line.starts_with("Ran 6 tests in ")),
        "exporter checks failed"
    );
    ensure!(
        hash(&writer)? == before && hash(&candidate)? == patch,
        "writer or candidate changed"
    );
    let content = format!(
        "Exporter test log\n6 passed · exit 0\nTested v1 writer SHA-256 {before}\nCandidate SHA-256 {patch}\nImporter was outside this run.\n\n{}\n",
        passed.join("\n")
    );
    let target = root.join("reviews/exporter-tests.txt");
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
    {
        Ok(mut output) => output.write_all(content.as_bytes())?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            ensure!(
                target.canonicalize()? == target && fs::read(&target)? == content.as_bytes(),
                "previous test log differs"
            );
        }
        Err(e) => return Err(e.into()),
    }
    Ok(())
}
