// SPDX-License-Identifier: Apache-2.0
//! A filesystem notification only wakes an observer. RequestEpoch, the exact
//! job, or the Store removal record still has to confirm the requested state.
use anyhow::{Context, Result};
use notify::{Config, EventKind, RecursiveMode, Watcher};
use std::{
    io,
    path::{Path, PathBuf},
    time::Instant,
};

// FSEvents may coalesce startup events and omit a Unix socket creation. Poll
// the fixture directory entries on Darwin so the first wake denotes a change.
#[cfg(target_os = "macos")]
type FixtureWatcher = notify::PollWatcher;
#[cfg(not(target_os = "macos"))]
type FixtureWatcher = notify::RecommendedWatcher;

pub(crate) struct FixtureChanges {
    _watcher: FixtureWatcher,
    changes: tokio::sync::mpsc::Receiver<()>,
    errors: tokio::sync::oneshot::Receiver<notify::Error>,
}

impl FixtureChanges {
    pub(crate) fn watch(directory: &Path) -> Result<Self> {
        let (wake, changes) = tokio::sync::mpsc::channel(1);
        let (failure, errors) = tokio::sync::oneshot::channel();
        let config = Config::default();
        #[cfg(target_os = "macos")]
        let config = config
            .with_poll_interval(std::time::Duration::from_millis(100))
            .with_compare_contents(true);
        let mut watcher =
            FixtureWatcher::new(event_handler(directory.to_owned(), wake, failure), config)?;
        watcher.watch(directory, RecursiveMode::NonRecursive)?;
        Ok(Self {
            _watcher: watcher,
            changes,
            errors,
        })
    }

    #[cfg(unix)]
    pub(crate) fn include_socket_directory(&mut self, socket: &Path) -> Result<()> {
        // The native socket may be published after the last control-root write.
        let directory = socket
            .parent()
            .context("fixture control socket has no parent")?;
        self._watcher
            .watch(&directory.canonicalize()?, RecursiveMode::NonRecursive)?;
        Ok(())
    }

    /// A missed or coalesced socket notification must not consume the whole
    /// startup deadline. The caller still has to prove readiness over IPC.
    pub(crate) async fn startup_step(&mut self, until: Instant) -> Result<bool> {
        let check = Instant::now() + std::time::Duration::from_millis(250);
        tokio::select! {
            biased;
            result = self.changed(until) => result.map(|()| true),
            _ = tokio::time::sleep_until(check.into()), if check < until => Ok(false),
        }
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

fn event_handler(
    directory: PathBuf,
    wake: tokio::sync::mpsc::Sender<()>,
    failure: tokio::sync::oneshot::Sender<notify::Error>,
) -> impl FnMut(notify::Result<notify::Event>) {
    let mut failure = Some(failure);
    move |event| {
        let changed = match event {
            // Reading the registry must not wake its own observer.
            Ok(event) => !matches!(event.kind, EventKind::Access(_)),
            Err(error) if child_disappeared(&directory, &error) => true,
            Err(error) => {
                if let Some(sender) = failure.take() {
                    let _ = sender.send(error);
                }
                false
            }
        };
        if changed {
            let _ = wake.try_send(());
        }
    }
}

fn child_disappeared(directory: &Path, error: &notify::Error) -> bool {
    // PollWatcher can enumerate a temporary child just before it is renamed.
    let missing = match &error.kind {
        notify::ErrorKind::Io(error) => error.kind() == io::ErrorKind::NotFound,
        notify::ErrorKind::PathNotFound => true,
        _ => false,
    };
    missing
        && !error.paths.is_empty()
        && error
            .paths
            .iter()
            .all(|path| path.parent() == Some(directory))
}

#[tokio::test(start_paused = true)]
async fn a_disappearing_control_child_wakes_startup_without_moving_the_deadline() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let control = owner.path().join("control");
    std::fs::create_dir(&control)?;
    let (wake, changes) = tokio::sync::mpsc::channel(1);
    let (failure, errors) = tokio::sync::oneshot::channel();
    let mut handle = event_handler(control.clone(), wake, failure);
    let mut observer = FixtureChanges {
        _watcher: FixtureWatcher::new(|_| {}, Config::default())?,
        changes,
        errors,
    };

    handle(Err(
        notify::Error::io(io::ErrorKind::NotFound.into()).add_path(control.join(".tmp-observer"))
    ));
    let deadline = Instant::now() + std::time::Duration::from_millis(100);
    assert!(observer.startup_step(deadline).await?);
    let error = observer.startup_step(deadline).await.unwrap_err();
    assert_eq!(error.to_string(), "fixture observation deadline reached");
    assert!(!control.join("control.sock").exists());

    assert!(!child_disappeared(
        &control,
        &notify::Error::path_not_found()
    ));
    assert!(!child_disappeared(
        &control,
        &notify::Error::io(io::ErrorKind::PermissionDenied.into())
            .add_path(control.join(".tmp-observer")),
    ));
    handle(Err(notify::Error::path_not_found().add_path(control)));
    let error = observer.startup_step(deadline).await.unwrap_err();
    assert!(error.downcast_ref::<notify::Error>().is_some());
    Ok(())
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

#[cfg(unix)]
#[tokio::test]
async fn startup_fallback_checks_ready_socket_when_no_event_is_delivered() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let control = owner.path().join("control");
    std::fs::create_dir(&control)?;
    let mut changes = FixtureChanges::watch(&control)?;
    // The socket is outside the only watched directory, so it cannot wake it.
    let address = owner.path().join("ready.sock");
    let listener = tokio::net::UnixListener::bind(&address)?;
    let until = Instant::now() + std::time::Duration::from_secs(2);
    assert!(!changes.startup_step(until).await?);
    let _connection = tokio::net::UnixStream::connect(&address).await?;
    let _accepted = listener.accept().await?;
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn a_socket_published_outside_the_control_root_wakes_startup() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let control = scratch.path().join("control");
    let sockets = scratch.path().join("sockets");
    std::fs::create_dir(&control)?;
    std::fs::create_dir(&sockets)?;
    let address = sockets.join("control.sock");
    let mut changes = FixtureChanges::watch(&control)?;
    changes.include_socket_directory(&address)?;
    let listener = tokio::net::UnixListener::bind(address)?;
    changes
        .changed(Instant::now() + std::time::Duration::from_secs(5))
        .await?;
    assert!(listener.local_addr()?.as_pathname().is_some());
    assert!(std::fs::read_dir(&control)?.next().is_none());
    Ok(())
}
