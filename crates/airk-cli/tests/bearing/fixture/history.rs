// SPDX-License-Identifier: Apache-2.0
//! Exact, bounded Git object snapshots for the history-group replay fixtures.

use super::{
    super::format::{History, sha1},
    git_command,
};
use anyhow::{Context, Result, ensure};
use std::{
    io::{Read, Seek, Write},
    path::Path,
    process::Stdio,
};

const MAX_PACK_BYTES: usize = 32 * 1024 * 1024;
const SHA1_LINE_BYTES: usize = 41;
const SHORT_OUTPUT: usize = 1024;

struct Ref {
    name: String,
    object: String,
    commit: String,
}

pub(super) fn materialize(
    source: &Path,
    fixture: &Path,
    checkout: &str,
    history: &History,
) -> Result<()> {
    // The caller hands this a fresh temporary worktree. Keeping the anonymous
    // stdin files here also confines Git's pack import to the fixture.
    let git = |dir, args: &[&str], input, max| bounded_git(dir, args, fixture, input, max);
    let layout = git(
        source,
        &[
            "rev-parse",
            "--show-prefix",
            "--show-object-format",
            "--is-shallow-repository",
        ],
        &[],
        SHORT_OUTPUT,
    )?;
    ensure!(
        std::str::from_utf8(&layout)?
            .lines()
            .eq(["", "sha1", "false"]),
        "history source requires a full SHA-1 repository at its root"
    );

    let read_ref = |dir, selector: &str| -> Result<String> {
        let result = git(
            dir,
            &["rev-parse", "--verify", "--end-of-options", selector],
            &[],
            SHORT_OUTPUT,
        )?;
        let id = std::str::from_utf8(result.trim_ascii())?;
        ensure!(sha1(id), "Git did not return a full SHA-1 object ID");
        Ok(id.to_owned())
    };
    let read_commit = |dir, object: &str| read_ref(dir, &format!("{object}^{{commit}}"));
    ensure!(
        read_commit(source, checkout)? == checkout,
        "history checkout pin must name a commit"
    );

    let mut pins = Vec::new();
    for (namespace, declared) in [("heads", &history.refs), ("tags", &history.tags)] {
        for (name, expected) in declared {
            let name = format!("refs/{namespace}/{name}");
            let object =
                read_ref(source, &name).with_context(|| format!("missing history ref {name}"))?;
            let commit = read_commit(source, &object)
                .with_context(|| format!("history ref {name} does not resolve to a commit"))?;
            ensure!(
                &commit == expected,
                "history ref {name} expected {expected}, found {commit}"
            );
            pins.push(Ref {
                name,
                object,
                commit,
            });
        }
    }

    let mut tips = format!("{checkout}\n");
    for pin in &pins {
        tips.push_str(&pin.object);
        tips.push('\n');
    }
    let commits = git(
        source,
        &[
            "rev-list",
            &format!("--max-count={}", history.depth + 1),
            "--stdin",
        ],
        tips.as_bytes(),
        (history.depth + 1) * SHA1_LINE_BYTES,
    )?;
    ensure!(
        std::str::from_utf8(&commits)?.lines().count() <= history.depth,
        "history commit count exceeds depth {}",
        history.depth
    );

    let objects = git(
        source,
        &[
            "rev-list",
            "--objects",
            "--no-object-names",
            "--missing=error",
            "--stdin",
        ],
        tips.as_bytes(),
        history.max_objects * SHA1_LINE_BYTES,
    )
    .with_context(|| {
        format!(
            "could not enumerate history within {} objects",
            history.max_objects
        )
    })?;
    let ids = std::str::from_utf8(&objects)?;
    let count = ids.lines().count();
    ensure!(
        count > 0 && count <= history.max_objects && ids.lines().all(sha1),
        "invalid or over-bound history object list"
    );
    let sizes = git(
        source,
        &["cat-file", "--batch-check=%(objectsize)"],
        &objects,
        count * 21,
    )?;
    check_sizes(&sizes, count, history.max_bytes)?;

    let pack = git(
        source,
        &[
            "pack-objects",
            "--stdout",
            "--threads=1",
            "--window-memory=32m",
            "--no-reuse-delta",
            "--no-reuse-object",
        ],
        &objects,
        MAX_PACK_BYTES,
    )
    .context("could not pack the pinned history within 32 MiB")?;
    git(
        fixture,
        &[
            "init",
            "--quiet",
            "--template=",
            "--object-format=sha1",
            "--initial-branch=bearing-replay",
        ],
        &[],
        SHORT_OUTPUT,
    )?;
    git(
        fixture,
        &["index-pack", "--stdin", "--strict"],
        &pack,
        SHORT_OUTPUT,
    )
    .context("could not install the pinned history")?;

    for pin in &pins {
        git(
            fixture,
            &["update-ref", "--no-deref", &pin.name, &pin.object],
            &[],
            SHORT_OUTPUT,
        )
        .with_context(|| format!("could not install history ref {}", pin.name))?;
        let installed = read_ref(fixture, &pin.name)
            .with_context(|| format!("missing materialized history ref {}", pin.name))?;
        let commit = read_commit(fixture, &installed).with_context(|| {
            format!(
                "materialized history ref {} does not resolve to a commit",
                pin.name
            )
        })?;
        ensure!(
            installed == pin.object && commit == pin.commit,
            "materialized history ref {} expected {}, found {commit}",
            pin.name,
            pin.commit
        );
    }
    git(
        fixture,
        &["update-ref", "--no-deref", "HEAD", checkout],
        &[],
        SHORT_OUTPUT,
    )?;
    ensure!(
        read_ref(fixture, "HEAD")? == checkout,
        "materialized HEAD does not match its checkout pin"
    );
    Ok(())
}

fn check_sizes(bytes: &[u8], count: usize, max: usize) -> Result<()> {
    let mut remaining = max;
    let mut sizes = std::str::from_utf8(bytes)?.lines();
    for _ in 0..count {
        let size = sizes
            .next()
            .context("missing Git object size")?
            .parse::<usize>()
            .context("invalid Git object size")?;
        remaining = remaining
            .checked_sub(size)
            .with_context(|| format!("history expanded object bytes exceed {max}"))?;
    }
    ensure!(sizes.next().is_none(), "unexpected extra Git object size");
    Ok(())
}

fn bounded_git(
    directory: &Path,
    args: &[&str],
    fixture: &Path,
    input: &[u8],
    limit: usize,
) -> Result<Vec<u8>> {
    let stdin = if input.is_empty() {
        Stdio::null()
    } else {
        let mut file = tempfile::tempfile_in(fixture)?;
        file.write_all(input)?;
        file.rewind()?;
        Stdio::from(file)
    };
    let mut child = git_command(directory)
        .args(args)
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("start Git {}", args[0]))?;
    let mut output = Vec::new();
    let read = child
        .stdout
        .take()
        .expect("piped Git stdout")
        .take(limit as u64 + 1)
        .read_to_end(&mut output);
    if read.is_err() || output.len() > limit {
        let _ = child.kill();
    }
    let status = child.wait()?;
    read?;
    ensure!(
        output.len() <= limit,
        "Git {} output exceeded its bound",
        args[0]
    );
    ensure!(status.success(), "Git {} failed ({status})", args[0]);
    Ok(output)
}

#[cfg(test)]
mod tests;
