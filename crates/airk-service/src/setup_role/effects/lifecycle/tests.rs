// SPDX-License-Identifier: Apache-2.0
//! The drain against a stand-in service that answers one control protocol and
//! owns a real child process. Like the service, it writes its answer, closes the
//! connection and waits for nothing more from that client. On Windows the
//! client's end stays open while setup blocks its thread to see the process
//! exit, because an asynchronous pipe closes only when its runtime runs again.
use super::*;
use airk_ipc::{endpoint, test_support::PrivateTempDir};
use serde_json::{Value, json};
use std::{
    process::{Child, Command, Stdio},
    thread::JoinHandle,
};
use tokio::{io::AsyncReadExt, sync::oneshot};

const DEADLINE: Duration = Duration::from_secs(20);
const INSTANCE: &str = "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";

/// What the stand-in answers.
pub(in crate::setup_role) struct Service {
    /// The one protocol it accepts.
    pub speaks: u32,
    /// The protocol its Health names.
    pub reports: u32,
    pub version: &'static str,
    pub image: String,
    pub user: String,
    pub shutdown: Value,
    /// It receives this method and disconnects without an answer. After a
    /// `shutdown` its process ends.
    pub silent_on: Option<&'static str>,
    connection_only: bool,
}

impl Service {
    pub fn new(version: &'static str, speaks: u32, image: &Sha256Digest) -> Result<Self> {
        Ok(Self {
            speaks,
            reports: speaks,
            version,
            image: image.to_string(),
            user: endpoint::current_user()?,
            shutdown: json!({"status": "stopping"}),
            silent_on: None,
            connection_only: false,
        })
    }

    fn reply(&self, request: &Value, process_id: u32) -> Value {
        if request["protocol"] != self.speaks {
            return json!({"status": "incompatible", "protocol": self.speaks});
        }
        if request["method"] == "shutdown" {
            return self.shutdown.clone();
        }
        // The fields of a 1.9.201 Health that setup does not use stand for
        // everything a service may add or drop between versions.
        json!({"status": "health", "observation": {
            "storage_formats": null,
            "build": null,
            "build_error": null,
            "version": self.version,
            "protocol": self.reports,
            "instance": INSTANCE,
            "process_id": process_id,
            "executable_sha256": self.image,
            "user": self.user,
            "uptime_ms": 12,
            "field_of_another_version": {"nested": true},
        }})
    }
}

/// A process that lives until its standard input closes.
fn process() -> Result<Child> {
    let program = if cfg!(windows) {
        std::path::PathBuf::from(std::env::var_os("SystemRoot").context("SystemRoot")?)
            .join("System32/sort.exe")
    } else {
        "/bin/cat".into()
    };
    Ok(Command::new(program)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()?)
}

pub(in crate::setup_role) struct Running {
    stop: oneshot::Sender<()>,
    thread: JoinHandle<Result<(Vec<Value>, bool)>>,
}

impl Running {
    /// Serve `control` on a thread of its own: the drain blocks its caller
    /// until the process exits.
    pub fn start(control: &Path, service: Service) -> Result<Self> {
        let address = endpoint::endpoint(control, "control")?;
        let (stop, stopped) = oneshot::channel();
        let (ready, bound) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(serve(address, service, ready, stopped))
        });
        bound
            .recv_timeout(DEADLINE)
            .context("the stand-in service did not bind")?;
        Ok(Self { stop, thread })
    }

    /// The requests it received, and whether one of them stopped it.
    pub fn finish(self) -> Result<(Vec<Value>, bool)> {
        let _ = self.stop.send(());
        self.thread
            .join()
            .map_err(|_| anyhow::anyhow!("the stand-in service panicked"))?
    }
}

async fn serve(
    address: String,
    service: Service,
    ready: std::sync::mpsc::Sender<()>,
    mut stopped: oneshot::Receiver<()>,
) -> Result<(Vec<Value>, bool)> {
    let mut listener = endpoint::Listener::bind(&address)?;
    let mut child = process()?;
    let mut requests = Vec::new();
    ready.send(())?;
    let drained = loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            _ = &mut stopped => break false,
        };
        let mut stream = match accepted {
            // The presence probe closes without sending a frame. On macOS it can
            // disconnect before the stand-in listener can inspect its peer.
            Err(error) if service.connection_only && error.is::<endpoint::PeerRejected>() => {
                continue;
            }
            result => result?,
        };
        let request = tokio::select! {
            // A request that has arrived counts, even when the test has ended.
            biased;
            request = endpoint::read_message::<_, Value>(&mut stream, DEADLINE) => request?,
            _ = &mut stopped => break false,
        };
        let Some(request) = request else {
            continue;
        };
        let reply = service.reply(&request, child.id());
        let silent = service
            .silent_on
            .filter(|method| request["method"] == *method);
        requests.push(request);
        if let Some(method) = silent {
            drop(stream);
            if method == "shutdown" {
                break true;
            }
            continue;
        }
        endpoint::write_message(&mut stream, &reply, DEADLINE).await?;
        if reply["status"] == "stopping" {
            break true;
        }
    };
    if !drained {
        ensure!(
            child.try_wait()?.is_none(),
            "the service process stopped without a Shutdown"
        );
    }
    // The endpoint closes before the process ends, as a service's does.
    drop(listener);
    drop(child.stdin.take());
    // On Unix the drain's own wait may have reaped it.
    let _ = child.wait();
    Ok((requests, drained))
}

fn image(byte: u8) -> Sha256Digest {
    Sha256Digest::from_bytes([byte; 32])
}

fn health(protocol: u32) -> Value {
    json!({"protocol": protocol, "method": "health"})
}

#[tokio::test]
async fn a_running_predecessor_is_stopped_in_the_protocol_its_record_names() -> Result<()> {
    for (version, protocol) in [("1.9.15", 1), ("1.9.201", 2)] {
        let root = PrivateTempDir::new()?;
        let running = Running::start(root.path(), Service::new(version, protocol, &image(7))?)?;

        let (outcome, detail) = drain_service(root.path(), protocol, &[image(6), image(7)]).await?;

        assert_eq!(outcome, "stopped");
        assert!(detail.contains(version), "{detail}");
        let (requests, stopped) = running.finish()?;
        assert!(stopped);
        assert_eq!(
            requests,
            [
                health(protocol),
                json!({"protocol": protocol, "expected_instance": INSTANCE, "method": "shutdown"}),
            ]
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_stopped_predecessor_needs_no_exchange() -> Result<()> {
    let root = PrivateTempDir::new()?;
    for control in [root.path().to_path_buf(), root.path().join("never-created")] {
        let (outcome, _) = drain_service(&control, 2, &[image(7)]).await?;
        assert_eq!(outcome, "not_running");
        require_no_service(&control).await?;
    }
    Ok(())
}

#[tokio::test]
async fn an_unproven_service_is_left_running() -> Result<()> {
    type Change = fn(&mut Service);
    let cases: [(&str, Change); 5] = [
        ("runs an image", |service| {
            service.image = image(9).to_string()
        }),
        ("no executable digest", |service| {
            service.image = "unknown".into()
        }),
        ("belongs to another user", |service| {
            service.user = "someone else".into()
        }),
        ("reports control protocol 3", |service| service.reports = 3),
        ("control protocol 4 only", |service| service.speaks = 4),
    ];
    for (reason, change) in cases {
        let root = PrivateTempDir::new()?;
        let mut service = Service::new("1.9.201", 2, &image(7))?;
        change(&mut service);
        let running = Running::start(root.path(), service)?;

        let error = drain_service(root.path(), 2, &[image(7)])
            .await
            .unwrap_err();

        let message = format!("{error:#}");
        assert!(message.starts_with("service_drain_unproven: "), "{message}");
        assert!(message.contains(reason), "{message}");
        let (requests, stopped) = running.finish()?;
        assert!(!stopped, "{reason}");
        assert_eq!(requests, [health(2)], "{reason}");
    }
    Ok(())
}

#[tokio::test]
async fn a_refused_shutdown_leaves_the_service_running() -> Result<()> {
    let root = PrivateTempDir::new()?;
    let mut service = Service::new("1.9.201", 2, &image(7))?;
    service.shutdown = json!({"status": "failure", "code": "instance_changed"});
    let running = Running::start(root.path(), service)?;

    let error = drain_service(root.path(), 2, &[image(7)])
        .await
        .unwrap_err();

    let message = error.to_string();
    assert!(message.starts_with("service_drain_refused: "), "{message}");
    assert!(
        message.ends_with("was asked to stop and answered instance_changed"),
        "{message}"
    );
    assert!(!running.finish()?.1);
    Ok(())
}

#[tokio::test]
async fn a_lost_answer_to_shutdown_is_settled_by_the_exit() -> Result<()> {
    let root = PrivateTempDir::new()?;
    let mut service = Service::new("1.9.201", 2, &image(7))?;
    service.silent_on = Some("shutdown");
    let running = Running::start(root.path(), service)?;
    let (outcome, _) = drain_service(root.path(), 2, &[image(7)]).await?;
    assert_eq!(outcome, "stopped");
    assert_eq!(running.finish()?.0.len(), 2);
    Ok(())
}

/// A user can tell "not asked to stop" from "asked to stop, exit not seen".
#[tokio::test]
async fn an_unfinished_drain_says_whether_the_service_was_asked() -> Result<()> {
    type Observe = fn(u32) -> std::io::Result<bool>;
    let unseen: Observe = |_| Err(std::io::ErrorKind::PermissionDenied.into());
    let hung: Observe = |_| Ok(false);
    let cases: [(Option<&str>, Observe, &str, &str); 5] = [
        (
            Some("health"),
            hung,
            "service_drain_unproven: ",
            "was not asked to stop",
        ),
        (
            Some("shutdown"),
            hung,
            "service_drain_unconfirmed: ",
            "was asked to stop, its answer was lost",
        ),
        (
            Some("shutdown"),
            unseen,
            "service_drain_unconfirmed: ",
            "was asked to stop, its answer was lost",
        ),
        (
            None,
            unseen,
            "service_drain_unconfirmed: ",
            "was asked to stop, and its exit could not be observed",
        ),
        (
            None,
            hung,
            "service_drain_timeout: ",
            "was asked to stop, and did not exit within 90 seconds",
        ),
    ];
    for (silent_on, observe, code, text) in cases {
        let root = PrivateTempDir::new()?;
        let mut service = Service::new("1.9.201", 2, &image(7))?;
        service.silent_on = silent_on;
        let running = Running::start(root.path(), service)?;

        let error = drain_observing(root.path(), 2, &[image(7)], observe)
            .await
            .unwrap_err();

        let message = error.to_string();
        assert!(message.starts_with(code), "{message}");
        assert!(message.contains(text), "{message}");
        running.finish()?;
    }
    Ok(())
}

/// Only a request that was written whole counts as asked.
#[tokio::test]
async fn a_failed_request_is_not_reported_as_a_lost_answer() -> Result<()> {
    use std::io::ErrorKind;
    let shutdown = Request {
        protocol: 2,
        expected_instance: Some(INSTANCE.parse()?),
        method: Method::Shutdown,
    };
    // The other end is gone, or goes when it has part of the request.
    for capacity in [0, 16] {
        let (mut ours, mut theirs) = tokio::io::duplex(capacity.max(1));
        let close = async move {
            if capacity > 0 {
                theirs.read_exact(&mut [0; 16]).await?;
            }
            drop(theirs);
            anyhow::Ok(())
        };
        let (answer, closed) = tokio::join!(request_stop(&mut ours, &shutdown), close);
        closed?;
        assert!(matches!(answer, Answer::Undelivered(_)), "{capacity}");
        let message = unfinished(7, answer, None).to_string();
        assert!(
            message.starts_with(
                "service_drain_unconfirmed: the AIRK service (process 7) may not have received the request to stop"
            ),
            "{message}"
        );
        assert!(
            message.ends_with("did not exit within 90 seconds"),
            "{message}"
        );
    }

    // The whole request arrives and the answer never does.
    let (mut ours, mut theirs) = tokio::io::duplex(4096);
    let service = async move {
        let request: Value = endpoint::read_message(&mut theirs, DEADLINE)
            .await?
            .context("no request")?;
        anyhow::Ok(request)
    };
    let (answer, request) = tokio::join!(request_stop(&mut ours, &shutdown), service);
    assert_eq!(request?["method"], "shutdown");
    assert!(matches!(answer, Answer::Lost(_)));

    // Nothing was sent, and the two reasons for that.
    for (error, text) in [
        (None, "stopped answering before setup asked it to stop"),
        (
            Some(anyhow::anyhow!("no second connection")),
            "was not asked to stop (no second connection)",
        ),
    ] {
        for exit in [None, Some(ErrorKind::PermissionDenied.into())] {
            let error = error
                .as_ref()
                .map(|error: &anyhow::Error| anyhow::anyhow!("{error}"));
            let message = unfinished(7, Answer::NotAsked(error), exit).to_string();
            assert!(message.starts_with("service_drain_unproven: "), "{message}");
            assert!(message.contains(text), "{message}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn a_kept_installation_refuses_any_answering_service() -> Result<()> {
    for protocol in [1, 2, 9] {
        let root = PrivateTempDir::new()?;
        let mut service = Service::new("1.9.201", protocol, &image(7))?;
        service.connection_only = true;
        let running = Running::start(root.path(), service)?;
        let error = require_no_service(root.path()).await.unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with("clean_break_uninstall_required: ")
        );
        let (requests, stopped) = running.finish()?;
        assert!(requests.is_empty(), "{requests:?}");
        assert!(!stopped);
    }
    Ok(())
}

#[test]
fn only_a_recorded_protocol_this_setup_knows_is_accepted() -> Result<()> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/split/i4/i4_trim_cases.json"
    ))?;
    let text = fixture["records"][0]["text"].as_str().context("record")?;
    let mut record: airk_core::install_record::InstallRecord = serde_json::from_str(text)?;
    // A record without the field is not an installation record at all.
    let mut missing: Value = serde_json::from_str(text)?;
    assert!(
        missing["contracts"]
            .as_object_mut()
            .context("contracts")?
            .remove("i1_protocol")
            .is_some()
    );
    assert!(serde_json::from_value::<airk_core::install_record::InstallRecord>(missing).is_err());
    for (recorded, newest, accepted) in [
        (0, 3, false),
        (1, 3, true),
        (2, 2, true),
        (2, 3, true),
        (3, 3, true),
        (4, 3, false),
        (3, 2, false),
    ] {
        record.contracts.i1_protocol = recorded;
        let observed = recorded_protocol(&record, newest);
        if accepted {
            assert_eq!(observed?, recorded);
        } else {
            let message = observed.unwrap_err().to_string();
            assert!(
                message.starts_with("service_drain_unsupported: "),
                "{message}"
            );
            assert!(message.contains("1.9.201"), "{message}");
            assert!(
                message.ends_with("left installed and unchanged"),
                "{message}"
            );
        }
    }
    Ok(())
}

/// The frames here are a part of I1 that this build's service also speaks.
#[test]
fn the_drain_frames_are_the_current_control_contract() -> Result<()> {
    use airk_core::service::{ControlMethod, ControlRequest, ControlResponse};
    let instance: Incarnation = INSTANCE.parse()?;
    let shutdown = serde_json::to_string(&Request {
        protocol: 2,
        expected_instance: Some(instance),
        method: Method::Shutdown,
    })?;
    assert_eq!(
        shutdown,
        format!(r#"{{"protocol":2,"expected_instance":"{INSTANCE}","method":"shutdown"}}"#)
    );
    let decoded: ControlRequest = serde_json::from_str(&shutdown)?;
    assert!(matches!(decoded.method, ControlMethod::Shutdown));
    assert_eq!(decoded.expected_instance, Some(instance));
    let decoded: ControlRequest = serde_json::from_str(r#"{"protocol":2,"method":"health"}"#)?;
    assert!(matches!(decoded.method, ControlMethod::Health));

    let reply = |response: &ControlResponse| -> Result<Reply> {
        Ok(serde_json::from_slice(&serde_json::to_vec(response)?)?)
    };
    assert!(matches!(
        reply(&ControlResponse::Stopping)?,
        Reply::Stopping
    ));
    assert!(matches!(
        reply(&ControlResponse::Incompatible { protocol: 2 })?,
        Reply::Incompatible { protocol: 2 }
    ));
    assert!(matches!(
        reply(&ControlResponse::AdminNativeClosed {})?,
        Reply::Other
    ));
    Ok(())
}
