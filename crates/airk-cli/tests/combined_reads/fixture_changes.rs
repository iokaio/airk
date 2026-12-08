// SPDX-License-Identifier: Apache-2.0
//! A filesystem notification only wakes an observer. RequestEpoch, the exact
//! job, or the Store removal record still has to confirm the requested state.
use anyhow::{Context, Result};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{path::Path, time::Instant};

pub(crate) struct FixtureChanges {
    _watcher: RecommendedWatcher,
    changes: tokio::sync::mpsc::Receiver<()>,
    errors: tokio::sync::oneshot::Receiver<notify::Error>,
}

impl FixtureChanges {
    pub(crate) fn watch(directory: &Path) -> Result<Self> {
        let (wake, changes) = tokio::sync::mpsc::channel(1);
        let (failure, errors) = tokio::sync::oneshot::channel();
        let mut failure = Some(failure);
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                match event {
                    // Observing the registry must not wake itself on a file read.
                    Ok(event) if !matches!(event.kind, EventKind::Access(_)) => {
                        let _ = wake.try_send(());
                    }
                    Err(error) => {
                        if let Some(sender) = failure.take() {
                            let _ = sender.send(error);
                        }
                    }
                    _ => {}
                }
            })?;
        watcher.watch(directory, RecursiveMode::NonRecursive)?;
        Ok(Self {
            _watcher: watcher,
            changes,
            errors,
        })
    }

    pub(crate) async fn changed(&mut self, until: Instant) -> Result<()> {
        tokio::select! {
            biased;
            error = &mut self.errors => Err(error.context("fixture observer stopped")?.into()),
            _ = tokio::time::sleep_until(until.into()) => anyhow::bail!("fixture observation deadline reached"),
            value = self.changes.recv() => value.context("fixture observer closed"),
        }
    }
}

#[tokio::test]
async fn a_published_change_before_or_after_observation_wakes_the_fixture() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut events = FixtureChanges::watch(dir.path())?;
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    let output = dir.path().join("commit");
    std::fs::write(&output, b"first")?;
    events.changed(deadline).await?;
    assert_eq!(std::fs::read(&output)?, b"first");
    let (changed, written) = tokio::join!(events.changed(deadline), async {
        std::fs::write(&output, b"second")
    });
    changed?;
    written?;
    assert_eq!(std::fs::read(output)?, b"second");
    Ok(())
}
