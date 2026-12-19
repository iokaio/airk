// SPDX-License-Identifier: Apache-2.0
//! Private, read-only timing and packet witnesses for the installed console regression.
use super::{
    claims::{Claims, TurnKey},
    protocol::RequestFrame,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::Write,
    sync::{Mutex, OnceLock},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

fn passage_observations() -> Option<std::path::PathBuf> {
    let path = super::claude::i4_console_root()?.join("passage-observations");
    (path.canonicalize().ok()? == path).then_some(path)
}

/// Let the verified test driver hold the disposable service after W4 was
/// admitted, before the returning console paints or starts another read.
#[cfg(test)]
pub(crate) fn reconnect_gate() -> std::io::Result<()> {
    let Some(directory) = passage_observations() else {
        return Ok(());
    };
    if !directory.join("hold-reconnect").try_exists()? {
        return Ok(());
    }
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(directory.join("reconnect-admitted"))?;
    let deadline = Instant::now() + std::time::Duration::from_secs(15);
    while !directory.join("reconnect-released").try_exists()? {
        if Instant::now() >= deadline {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "private reconnect gate was not released",
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    Ok(())
}

fn journal() -> Option<&'static Mutex<File>> {
    static JOURNAL: OnceLock<Option<Mutex<File>>> = OnceLock::new();
    JOURNAL
        .get_or_init(|| {
            let path = passage_observations()?;
            let file = path.join(format!("admission-{}.jsonl", std::process::id()));
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(file)
                .ok()
                .map(Mutex::new)
        })
        .as_ref()
}

fn now_micros() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros()
}

fn record(row: Value) {
    if let Some(journal) = journal()
        && let Ok(mut file) = journal.lock()
    {
        let _ = writeln!(file, "{row}");
    }
}

fn digest(value: &Value) -> Option<String> {
    (!value.is_null()).then(|| format!("{:x}", Sha256::digest(value.to_string().as_bytes())))
}

pub(super) struct OwnerFrame {
    row: Value,
    key: Option<TurnKey>,
}

impl OwnerFrame {
    pub(super) fn capture(frame: &RequestFrame, claims: &Claims, now: Instant) -> Option<Self> {
        journal()?;
        let request: Value = serde_json::from_str(frame.request.get()).ok()?;
        let (method, body) = request.as_object()?.iter().next()?;
        let (name, body) = match method.as_str() {
            "prepare_turn" | "send" => (method.as_str(), body),
            "workbench_admission_claim" => {
                let (action, detail) = body.as_object()?.iter().next()?;
                (action.as_str(), detail)
            }
            _ => return None,
        };
        let key = serde_json::from_value(json!([body["conversation_id"], body["click_id"]])).ok();
        let remaining = key
            .and_then(|key| claims.deadline_for_trace(key))
            .map(|deadline| deadline.saturating_duration_since(now).as_micros());
        let row = json!({
            "epoch_us":now_micros(), "phase":name, "conversation":body["conversation_id"], "click":body["click_id"],
            "packet":body.get("packet_id").unwrap_or(&body["packet"]["packet_id"]),
            "submitted_sha256":digest(&body["packet"]), "preview_binding_sha256":digest(&body["preview_binding"]),
            "scope_sha256":digest(&body["current_scope"]), "send_anyway":body["send_anyway"],
            "claim_remaining_before_us":remaining
        });
        Some(Self { row, key })
    }

    pub(super) fn finish(mut self, value: &Value, claims: &Claims) {
        self.row["status"] = value["status"].clone();
        self.row["code"] = value["code"].clone();
        self.row["prepared_sha256"] = json!(digest(&value["result"]["outcome"]["request"]));
        self.row["claim_remaining_after_us"] = json!(
            self.key
                .and_then(|key| claims.deadline_for_trace(key))
                .map(|deadline| deadline
                    .saturating_duration_since(Instant::now())
                    .as_micros())
        );
        self.row["returned_epoch_us"] = json!(now_micros());
        record(self.row);
    }
}

pub(super) fn claim_expired(key: TurnKey) {
    if journal().is_some() {
        record(
            json!({"phase":"claim_expired", "epoch_us":now_micros(), "conversation":key.0, "click":key.1}),
        );
    }
}

pub(super) struct PublicationRead {
    epoch: u128,
    start: Instant,
}

impl PublicationRead {
    pub(super) fn start() -> Option<Self> {
        journal()?;
        let epoch = now_micros();
        record(json!({"phase":"publication_read_started", "epoch_us":epoch}));
        Some(Self {
            epoch,
            start: Instant::now(),
        })
    }
}

impl Drop for PublicationRead {
    fn drop(&mut self) {
        record(json!({"phase":"publication_read", "epoch_us":self.epoch,
            "duration_us":self.start.elapsed().as_micros()}));
    }
}
