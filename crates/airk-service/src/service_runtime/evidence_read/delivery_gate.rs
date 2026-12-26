// SPDX-License-Identifier: Apache-2.0
//! Test seam of a disposable I4 service (debug, `test-i4-fixture`): every
//! `EvidenceRead` parks after the members answered and the reply was fitted,
//! before the availability recheck and the delivery check. A test changes a publication, an availability record or a grant
//! while the read is parked, then releases it and observes what the executor
//! delivers. It never exists in a release or installed image.
//!
//! Protocol, one parked read at a time: the read creates `parked` in the
//! directory named by [`ENV`], then waits for `release`, removes both and
//! continues. The wait ends with the read's deadline, as every phase of the
//! read does.
//!
//! A read also stops at each earlier [`Step`] whose `hold-<step>` file the test
//! put in the directory: it creates `<step>`, which holds the milliseconds that
//! its own deadline leaves it, and waits for `hold-<step>` to go.
use super::{Stopped, bounded};
use airk_mcp::read_attempt::ReadAttemptContext;
use airk_store::service::registry::catalog::look::Eyes;
use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
    time::Duration,
};

/// The directory of the gate, given to the foreground service only.
pub const ENV: &str = "AIRK_TEST_EVIDENCE_DELIVERY_GATE";

static GATE: OnceLock<PathBuf> = OnceLock::new();

/// Called only by the foreground service after full I4 fixture admission.
pub(in crate::service_runtime) fn enable_for_admitted_i4() {
    if let Some(directory) = std::env::var_os(ENV).filter(|value| !value.is_empty()) {
        GATE.get_or_init(|| PathBuf::from(directory));
    }
}

/// Where a test can hold a read before its delivery.
#[derive(Clone, Copy)]
pub(in crate::service_runtime) enum Step {
    /// A directory question in an agent availability look is outstanding.
    AvailabilityLook,
    /// The scope is resolved, and no folder was asked.
    Setup,
    /// The selection is proved, and no member was opened for the operation.
    Members,
    /// A map is about to ask the one folder that the hold file names.
    Member,
    /// A map has its rows, and nobody looked at the files that they cite.
    Checks,
    /// An open tree worker session has not handed its answer to the executor.
    TreeWorker,
    /// A folder tree has every member's answer.
    Tree,
    /// A native Admin chunk is ready, and no byte of it is written.
    Chunk,
    /// The native writer accepted the first byte of a frame.
    Frame,
}

impl Step {
    fn name(self) -> &'static str {
        match self {
            Self::AvailabilityLook => "availability-look",
            Self::Setup => "setup",
            Self::Members => "members",
            Self::Member => "member",
            Self::Checks => "checks",
            Self::TreeWorker => "tree-worker",
            Self::Tree => "tree",
            Self::Chunk => "chunk",
            Self::Frame => "frame",
        }
    }
}

pub(in crate::service_runtime) fn hold_group_exclusion() {
    hold_exclusion_probe("group-exclusion");
}

pub(in crate::service_runtime) fn hold_folder_exclusion(index: airk_core::index_catalog::IndexId) {
    hold_exclusion_probe(&format!("folder-exclusion-{index}"));
}

/// Stand in for a native disk call that cannot be stopped when the reply's time runs out.
fn hold_exclusion_probe(name: &str) {
    use std::io::Read;
    let Some(port) = GATE.get().and_then(|directory| {
        std::fs::read_to_string(directory.join(format!("hold-{name}")))
            .ok()?
            .strip_prefix("rendezvous:")?
            .parse::<u16>()
            .ok()
    }) else {
        return;
    };
    if let Ok(mut accepted) = std::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)) {
        let _ = accepted.read(&mut [0]);
    }
}

/// Keep a question outstanding as a stalled registered drive would. This is
/// called by the look only when the registry actually needs directory answers.
pub(super) fn availability_eyes(eyes: &Eyes, context: &ReadAttemptContext) -> Eyes {
    let (eyes, context) = (eyes.clone(), context.clone());
    Arc::new(move |wanted, deadline| {
        let (eyes, context) = (eyes.clone(), context.clone());
        Box::pin(async move {
            hold(Step::AvailabilityLook, &context).await.ok()?;
            eyes(wanted, deadline).await
        })
    })
}

/// Hold a question for the folder whose ID the hold file of
/// [`Step::Member`] holds. A question for another folder goes on.
pub(super) async fn hold_member(
    folder: airk_core::index_catalog::IndexId,
    context: &ReadAttemptContext,
) -> Result<(), Stopped> {
    let named = GATE.get().and_then(|directory| {
        std::fs::read_to_string(directory.join(format!("hold-{}", Step::Member.name()))).ok()
    });
    if named.is_some_and(|named| named == folder.to_string()) {
        hold(Step::Member, context).await?;
    }
    Ok(())
}

/// A Members hold containing a port uses a private loopback rendezvous.
/// One connection identifies one admitted read, and EOF releases that read.
fn member_rendezvous(directory: &std::path::Path) -> Option<u16> {
    std::fs::read_to_string(directory.join("hold-members"))
        .ok()?
        .strip_prefix("rendezvous:")?
        .parse()
        .ok()
}

pub(in crate::service_runtime) fn split_frame() -> bool {
    GATE.get()
        .is_some_and(|directory| directory.join("hold-frame").exists())
}

/// Record the phase of a native read only when its owned fixture arms the trace.
pub(in crate::service_runtime) fn trace(event: std::fmt::Arguments<'_>) {
    use std::io::Write;
    let Some(directory) = GATE.get() else {
        return;
    };
    if let Ok(mut output) = std::fs::OpenOptions::new()
        .append(true)
        .open(directory.join("read-trace"))
    {
        let _ = writeln!(output, "{event}");
    }
}

pub(super) fn observe_member_frame(value: &serde_json::Value) -> anyhow::Result<()> {
    use std::io::Write;
    let Some(directory) = GATE.get() else {
        return Ok(());
    };
    let path = directory.join("member-frame-bytes");
    if !path.is_file() {
        return Ok(());
    }
    let mut seen = std::fs::OpenOptions::new().append(true).open(path)?;
    writeln!(seen, "{}", serde_json::to_vec(value)?.len())?;
    Ok(())
}

/// Hold this read at `step` while the test's hold file exists.
pub(in crate::service_runtime) async fn hold(
    step: Step,
    context: &ReadAttemptContext,
) -> Result<(), Stopped> {
    let Some(directory) = GATE.get() else {
        return Ok(());
    };
    if matches!(step, Step::Members)
        && let Some(port) = member_rendezvous(directory)
    {
        return bounded(context, async {
            use tokio::io::AsyncReadExt;

            let unavailable =
                |_| super::stop(airk_core::evidence_read::EvidenceRefused::ScopedReadUnavailable);
            let mut signal = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
                .await
                .map_err(unavailable)?;
            let _ = signal.read(&mut [0]).await.map_err(unavailable)?;
            Ok(())
        })
        .await;
    }
    let hold = directory.join(format!("hold-{}", step.name()));
    if !hold.exists() {
        return Ok(());
    }
    let left = context
        .deadline()
        .saturating_duration_since(std::time::Instant::now());
    // Complete before it is visible, so that the test never reads a part.
    let (writing, reached) = (directory.join("writing"), directory.join(step.name()));
    let _ = std::fs::write(&writing, left.as_millis().to_string())
        .and_then(|()| std::fs::rename(&writing, &reached));
    if matches!(step, Step::TreeWorker) {
        // Only the read executor can end this outstanding reply. A second
        // deadline here would mask a missing worker-read timeout.
        return std::future::pending().await;
    }
    bounded(context, async {
        while hold.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Ok(())
    })
    .await
}

/// Park this read until the test releases it, or until its deadline.
pub(super) async fn park(context: &ReadAttemptContext) -> Result<(), Stopped> {
    let Some(directory) = GATE.get() else {
        return Ok(());
    };
    if member_rendezvous(directory).is_some() {
        return Ok(());
    }
    let (parked, release) = (directory.join("parked"), directory.join("release"));
    if std::fs::write(&parked, b"parked").is_err() {
        return Err(super::stop(
            airk_core::evidence_read::EvidenceRefused::ScopedReadUnavailable,
        ));
    }
    bounded(context, async {
        // A test file appears, so there is no event to wait on; the poll
        // interval only paces the check and the deadline still bounds it.
        while !release.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let _ = std::fs::remove_file(&release);
        let _ = std::fs::remove_file(&parked);
        Ok(())
    })
    .await
}

/// Emulate a reader that accepts the frame header and then lets no more bytes
/// into the native pipe. The Windows pipe quota can grow with a pending write,
/// so filling it with a large response alone cannot prove backpressure.
pub(in crate::service_runtime) struct TreePipe<'a, S> {
    stream: &'a mut S,
    blocked: Option<(PathBuf, usize)>,
}

impl<'a, S> TreePipe<'a, S> {
    pub(in crate::service_runtime) fn new(stream: &'a mut S, is_tree: bool) -> Self {
        let blocked = GATE.get().and_then(|directory| {
            (is_tree && directory.join("hold-tree-write").exists())
                .then(|| (directory.join("tree-write-ended"), 4))
        });
        Self { stream, blocked }
    }
}

impl<S: tokio::io::AsyncWrite + Unpin> tokio::io::AsyncWrite for TreePipe<'_, S> {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        bytes: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        use std::{pin::Pin, task::Poll};

        let this = self.get_mut();
        let Some((_, left)) = &mut this.blocked else {
            return Pin::new(&mut *this.stream).poll_write(cx, bytes);
        };
        if *left == 0 {
            // The production deadline owns the wake and drops this writer.
            return Poll::Pending;
        }
        let bytes = &bytes[..bytes.len().min(*left)];
        let result = Pin::new(&mut *this.stream).poll_write(cx, bytes);
        if let Poll::Ready(Ok(count)) = result {
            *left -= count;
        }
        result
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut *self.get_mut().stream).poll_flush(cx)
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut *self.get_mut().stream).poll_shutdown(cx)
    }
}

impl<S> Drop for TreePipe<'_, S> {
    fn drop(&mut self) {
        if let Some((ended, 0)) = &self.blocked {
            let _ = std::fs::write(ended, b"writer ended after the header");
        }
    }
}
