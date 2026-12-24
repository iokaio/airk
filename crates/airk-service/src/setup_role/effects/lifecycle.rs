// SPDX-License-Identifier: Apache-2.0
//! The only control exchange setup has with an installed service: ask its
//! health, then shut that exact instance down.
//!
//! The installed service may be older than this build and refuses every
//! protocol but its own, so each request carries the protocol its verified
//! installation record names. The frames below are the part of I1 that has not
//! changed since protocol 1. Setup reads only the fields its proof needs and
//! ignores the rest, so a later Health document cannot stop an older service
//! from being drained, or the reverse. No other method can be sent from here;
//! every other client still speaks the build's own protocol and is refused by
//! a service with another one.
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    service::MAX_FRAME_BYTES,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{path::Path, time::Duration};
use tokio::io::{AsyncRead, AsyncWrite};

/// The first protocol whose Health and Shutdown frames are the ones below. A
/// build that changes those frames raises this bound.
const OLDEST_PROTOCOL: u32 = 1;
const CONNECT: Duration = Duration::from_secs(5);
const HEALTH_REPLY: Duration = Duration::from_secs(30);
const SHUTDOWN_REPLY: Duration = Duration::from_secs(10);

/// The control protocol a verified installation record names, when this setup
/// can drain it. `newest` is the protocol of this build.
pub(in crate::setup_role) fn recorded_protocol(
    record: &airk_core::install_record::InstallRecord,
    newest: u32,
) -> Result<u32> {
    let protocol = record.contracts.i1_protocol;
    ensure!(
        protocol != 0,
        "service_drain_unsupported: the AIRK {} installation record names no control protocol, so this setup cannot stop it safely. It was left installed and unchanged",
        record.version
    );
    ensure!(
        (OLDEST_PROTOCOL..=newest).contains(&protocol),
        "service_drain_unsupported: AIRK {} uses control protocol {protocol}; this setup can stop protocols {OLDEST_PROTOCOL} to {newest}. It was left installed and unchanged",
        record.version
    );
    Ok(protocol)
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Method {
    Health,
    Shutdown,
}

#[derive(Serialize)]
struct Request {
    protocol: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    expected_instance: Option<Incarnation>,
    method: Method,
}

#[derive(Debug, Deserialize)]
struct Observation {
    version: String,
    protocol: u32,
    instance: Incarnation,
    process_id: u32,
    executable_sha256: String,
    user: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Reply {
    Health {
        observation: Box<Observation>,
    },
    Stopping,
    Incompatible {
        protocol: u32,
    },
    Failure {
        code: String,
    },
    #[serde(other)]
    Other,
}

impl Reply {
    fn describe(&self) -> String {
        match self {
            Self::Health { .. } => "a health report".into(),
            Self::Stopping => "stopping".into(),
            Self::Incompatible { protocol } => format!("control protocol {protocol} only"),
            Self::Failure { code } => code.clone(),
            Self::Other => "an unexpected reply".into(),
        }
    }
}

fn missing(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause.downcast_ref::<std::io::Error>().is_some_and(|io| {
            matches!(
                io.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            )
        })
    })
}

type Stream = crate::local_ipc::Stream;

/// A connection to the service, or `None` when nothing listens.
async fn connect(control: &Path) -> Result<Option<Stream>> {
    match std::fs::symlink_metadata(control) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    let address = crate::local_ipc::endpoint(control, "control")?;
    match tokio::time::timeout(CONNECT, crate::local_ipc::connect(&address)).await {
        Ok(Ok(stream)) => Ok(Some(stream)),
        Ok(Err(error)) if missing(&error) => Ok(None),
        Ok(Err(error)) => Err(error),
        Err(_) => bail!("the control endpoint did not answer within 5 s"),
    }
}

async fn send(stream: &mut (impl AsyncWrite + Unpin), request: &Request) -> Result<()> {
    crate::local_ipc::write_message_limited(stream, request, CONNECT, MAX_FRAME_BYTES).await
}

async fn receive(stream: &mut (impl AsyncRead + Unpin), deadline: Duration) -> Result<Reply> {
    crate::local_ipc::read_message_limited(stream, deadline, MAX_FRAME_BYTES)
        .await?
        .context("it disconnected before its control response")
}

/// A kept installation has already drained. An answering service, whatever its
/// protocol, is a conflict to resolve through its owning uninstall, never a
/// drain target.
pub(in crate::setup_role) async fn require_no_service(control: &Path) -> Result<()> {
    ensure!(
        connect(control)
            .await
            .context("service_drain_unproven: setup could not tell whether a service is running")?
            .is_none(),
        "clean_break_uninstall_required: a service is still present at {}; uninstall it first",
        control.display()
    );
    Ok(())
}

/// The service answering at `control`, when it answers `protocol` and is this
/// user's service running one of `images`. Asks only for its health.
async fn identify(
    control: &Path,
    protocol: u32,
    images: &[Sha256Digest],
) -> Result<Option<(Observation, Sha256Digest)>> {
    let Some(mut stream) = connect(control).await? else {
        return Ok(None);
    };
    let health = Request {
        protocol,
        expected_instance: None,
        method: Method::Health,
    };
    send(&mut stream, &health).await?;
    let observation = match receive(&mut stream, HEALTH_REPLY).await? {
        Reply::Health { observation } => *observation,
        other => bail!(
            "it did not answer Health on its recorded control protocol {protocol} ({})",
            other.describe()
        ),
    };
    ensure!(
        observation.protocol == protocol,
        "it reports control protocol {}, but its installation record names {protocol}",
        observation.protocol
    );
    ensure!(
        observation.user == crate::local_ipc::current_user()?,
        "it belongs to another user"
    );
    let image: Sha256Digest = observation
        .executable_sha256
        .parse()
        .context("it reported no executable digest")?;
    ensure!(
        images.contains(&image),
        "it runs an image ({image}) this installation did not place; stop it with its own airk, then retry"
    );
    Ok(Some((observation, image)))
}

/// Stop the service owning `control`, if one answers `protocol`, with
/// exact-image evidence: it must be this user's service running one of `images`
/// (the SHA-256 it reports of its own executable); then `Shutdown` fenced to
/// its instance and the exit of its process. A name or PID alone never
/// authorizes anything. Returns the outcome code and detail. The refusal code
/// says how far it got:
///
/// - `service_drain_unproven`: the service was not asked to stop;
/// - `service_drain_refused`: it was asked and said no;
/// - `service_drain_unconfirmed`: setup sent the request, and could not observe
///   its delivery, the answer or the exit;
/// - `service_drain_timeout`: it agreed and is still running.
pub(in crate::setup_role) async fn drain_service(
    control: &Path,
    protocol: u32,
    images: &[Sha256Digest],
) -> Result<(&'static str, String)> {
    drain_observing(control, protocol, images, |process_id| {
        airk_process::detached::wait_for_exit(process_id, super::EXIT)
    })
    .await
}

/// What became of the request to stop.
enum Answer {
    /// Nothing was sent: there was no second connection.
    NotAsked(Option<anyhow::Error>),
    /// The write failed, so the service may or may not have the request.
    Undelivered(anyhow::Error),
    /// The whole request was written, and no answer came back.
    Lost(anyhow::Error),
    Given(Reply),
}

async fn request_stop(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    shutdown: &Request,
) -> Answer {
    if let Err(error) = send(stream, shutdown).await {
        return Answer::Undelivered(error);
    }
    match receive(stream, SHUTDOWN_REPLY).await {
        Ok(reply) => Answer::Given(reply),
        Err(error) => Answer::Lost(error),
    }
}

/// Why the drain is unfinished; `exit` is the error of a wait that could not
/// observe the process, or `None` when it is still running.
fn unfinished(process: u32, answer: Answer, exit: Option<std::io::Error>) -> anyhow::Error {
    let (code, asked) = match answer {
        Answer::NotAsked(None) => (
            "service_drain_unproven",
            "stopped answering before setup asked it to stop".to_owned(),
        ),
        Answer::NotAsked(Some(error)) => (
            "service_drain_unproven",
            format!("was not asked to stop ({error:#})"),
        ),
        Answer::Undelivered(error) => (
            "service_drain_unconfirmed",
            format!("may not have received the request to stop ({error:#})"),
        ),
        Answer::Lost(error) => (
            "service_drain_unconfirmed",
            format!("was asked to stop, its answer was lost ({error:#})"),
        ),
        Answer::Given(_) if exit.is_none() => {
            ("service_drain_timeout", "was asked to stop".to_owned())
        }
        Answer::Given(_) => ("service_drain_unconfirmed", "was asked to stop".to_owned()),
    };
    let exit = match exit {
        None => format!("did not exit within {} seconds", super::EXIT.as_secs()),
        Some(error) => format!("its exit could not be observed: {error}"),
    };
    anyhow::anyhow!("{code}: the AIRK service (process {process}) {asked}, and {exit}")
}

/// `exited` waits for the process and says whether it ended in time.
async fn drain_observing(
    control: &Path,
    protocol: u32,
    images: &[Sha256Digest],
    exited: impl FnOnce(u32) -> std::io::Result<bool>,
) -> Result<(&'static str, String)> {
    let not_asked = |error: anyhow::Error| {
        anyhow::anyhow!(
            "service_drain_unproven: the service at {} was not asked to stop: {error:#}",
            control.display()
        )
    };
    let Some((observation, image)) = identify(control, protocol, images)
        .await
        .map_err(not_asked)?
    else {
        return Ok((
            "not_running",
            format!("no service answers at {}", control.display()),
        ));
    };
    let process = observation.process_id;
    let answer = match connect(control).await {
        Ok(None) => Answer::NotAsked(None),
        Err(error) => Answer::NotAsked(Some(error)),
        Ok(Some(mut stream)) => {
            let shutdown = Request {
                protocol,
                expected_instance: Some(observation.instance),
                method: Method::Shutdown,
            };
            request_stop(&mut stream, &shutdown).await
        }
    };
    if let Answer::Given(reply) = &answer
        && !matches!(reply, Reply::Stopping)
    {
        bail!(
            "service_drain_refused: the service (process {process}) was asked to stop and answered {}",
            reply.describe()
        );
    }
    // Its exit is the proof, whatever became of the request.
    match exited(process) {
        Ok(true) => {}
        Ok(false) => return Err(unfinished(process, answer, None)),
        Err(error) => return Err(unfinished(process, answer, Some(error))),
    }
    Ok((
        "stopped",
        format!(
            "service {} version {} (process {process}, image {image}, control protocol {protocol}) stopped and exited",
            observation.instance, observation.version
        ),
    ))
}

#[cfg(test)]
pub(in crate::setup_role) mod tests;
