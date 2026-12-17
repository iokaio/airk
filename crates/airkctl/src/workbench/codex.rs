// SPDX-License-Identifier: Apache-2.0
//! Codex app-server v2 on the guarded Workbench stdio channel.

use super::{host::outside_root, permission_material, protocol::EditMode};
use airk_core::service_events::workbench_lifecycle::{
    WorkbenchChangeFiles, WorkbenchProposedChange,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::ErrorKind,
    path::Path,
    time::Duration,
};

pub(super) const ADAPTER_VERSION: &str = "codex-app-server/1";
pub(super) const DESTINATION: &str = "OpenAI Codex configured account";
pub(super) const STARTUP_LIMIT: Duration = Duration::from_secs(35);
pub(super) const INTERRUPT_LIMIT: Duration = Duration::from_secs(1);
pub(super) const IMPORT_TIMEOUT: &str = "workbench_codex_import_timeout";
pub(super) const IMPORT_MESSAGE: &str = "Codex is still waiting for its local session import. Wait for the import to finish before sending again.";
const INITIALIZE: u64 = 1;
const ACCOUNT: u64 = 2;
const THREAD: u64 = 3;
const TURN: u64 = 4;
const INTERRUPT: u64 = 5;
const MAX_ITEMS: usize = 128;
const MAX_FILE_PATH_BYTES: usize = 64 * 1024;

pub(super) fn arguments() -> Vec<String> {
    [
        "-c",
        "features.multi_agent=false",
        "-c",
        "features.multi_agent_v2=false",
        "-c",
        "mcp_servers={}",
        "-c",
        "sandbox_workspace_write.writable_roots=[]",
        "-c",
        "sandbox_workspace_write.network_access=false",
        "-c",
        "sandbox_workspace_write.exclude_tmpdir_env_var=true",
        "-c",
        "sandbox_workspace_write.exclude_slash_tmp=true",
        "app-server",
        "--listen",
        "stdio://",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

pub(super) fn initialize() -> Value {
    request(
        INITIALIZE,
        "initialize",
        json!({"clientInfo":{"name":"airk_workbench","version":env!("CARGO_PKG_VERSION")},
               "capabilities":{"experimentalApi":false}}),
    )
}

pub(super) fn state_import_wait(message: &str) -> bool {
    (message.contains("state db backfill is running") && message.contains("waiting up to"))
        || (message.contains("timed out waiting for state db backfill")
            && message.contains("(status: running)"))
}

fn request(id: u64, method: &str, params: Value) -> Value {
    json!({"id":id,"method":method,"params":params})
}

fn approval_policy(mode: EditMode) -> &'static str {
    if mode == EditMode::AskBeforeEditing {
        "on-request"
    } else {
        "never"
    }
}

fn workspace_write(mode: EditMode) -> bool {
    mode == EditMode::Automatic
}

fn thread_start(mode: EditMode, cwd: &Path) -> Value {
    let sandbox = if mode == EditMode::FullAccess {
        "danger-full-access"
    } else if workspace_write(mode) {
        "workspace-write"
    } else {
        "read-only"
    };
    request(
        THREAD,
        "thread/start",
        json!({
            "cwd":cwd,"modelProvider":"openai","approvalPolicy":approval_policy(mode),
            "approvalsReviewer":"user","sandbox":sandbox,"ephemeral":true
        }),
    )
}

pub(super) fn turn_start(thread: &str, mode: EditMode, cwd: &Path, content: Vec<String>) -> Value {
    let input: Vec<_> = content
        .into_iter()
        .map(|text| json!({"type":"text","text":text,"text_elements":[]}))
        .collect();
    let sandbox = if mode == EditMode::FullAccess {
        json!({"type":"dangerFullAccess"})
    } else if workspace_write(mode) {
        json!({"type":"workspaceWrite","writableRoots":[cwd],"networkAccess":false,
               "excludeTmpdirEnvVar":true,"excludeSlashTmp":true})
    } else {
        json!({"type":"readOnly","networkAccess":false})
    };
    request(
        TURN,
        "turn/start",
        json!({
            "threadId":thread,"cwd":cwd,"input":input,"approvalPolicy":approval_policy(mode),
            "approvalsReviewer":"user","sandboxPolicy":sandbox
        }),
    )
}

fn sandbox_confirmed(result: &Value, mode: EditMode, cwd: &Path) -> bool {
    let sandbox = &result["sandbox"];
    if mode == EditMode::FullAccess {
        return sandbox["type"] == "dangerFullAccess";
    }
    let roots_inside = || {
        sandbox["writableRoots"].as_array().is_some_and(|roots| {
            roots.iter().all(|root| {
                root.as_str()
                    .and_then(|p| Path::new(p).canonicalize().ok())
                    .is_some_and(|p| p == cwd)
            })
        })
    };
    sandbox
        .get("networkAccess")
        .is_none_or(|enabled| enabled == false)
        && if workspace_write(mode) {
            sandbox["type"] == "workspaceWrite"
                && sandbox["excludeTmpdirEnvVar"] == true
                && sandbox["excludeSlashTmp"] == true
                && roots_inside()
        } else {
            sandbox["type"] == "readOnly"
        }
}

fn checked_id(value: &Value) -> Option<&str> {
    value
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 4096 && !id.chars().any(char::is_control))
}

fn rpc_id(value: &Value) -> Option<&Value> {
    (value.as_i64().is_some() || checked_id(value).is_some()).then_some(value)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Initialize,
    Account,
    Thread,
    Turn,
}

pub(super) struct Session {
    stage: Stage,
    thread: Option<String>,
    turn: Option<String>,
    file_changes: BTreeMap<String, Option<FileChange>>,
    permissions: BTreeSet<String>,
    streamed_items: BTreeSet<String>,
}

pub(super) enum Update {
    Ignore,
    Send(Value),
    Initialized,
    Ready(String),
    Acknowledged(String),
    Text(String),
    Permission(Permission),
    PermissionCleared(String),
    Finished(
        super::protocol::Terminal,
        Option<super::agent_feedback::Diagnostic>,
    ),
    Failure(super::agent_feedback::Diagnostic),
    Diagnostic(super::agent_feedback::Diagnostic),
    Refused(super::claims::Refusal),
    Lost,
}

impl Session {
    pub fn new() -> Self {
        Self {
            stage: Stage::Initialize,
            thread: None,
            turn: None,
            file_changes: BTreeMap::new(),
            permissions: BTreeSet::new(),
            streamed_items: BTreeSet::new(),
        }
    }

    pub fn initialized() -> [Value; 2] {
        [
            json!({"method":"initialized"}),
            request(ACCOUNT, "account/read", json!({"refreshToken":false})),
        ]
    }

    pub fn waiting_for_initialize(&self) -> bool {
        self.stage == Stage::Initialize
    }

    pub fn interrupt(&self) -> Option<Value> {
        Some(request(
            INTERRUPT,
            "turn/interrupt",
            json!({
                "threadId":self.thread.as_ref()?,"turnId":self.turn.as_ref()?
            }),
        ))
    }

    pub fn update(&mut self, frame: &Value, mode: EditMode, cwd: &Path) -> Update {
        if frame.get("jsonrpc").is_some_and(|version| version != "2.0") {
            return Update::Lost;
        }
        if let Some(method) = frame["method"].as_str() {
            let params = &frame["params"];
            return if let Some(id) = frame.get("id") {
                self.permission(method, params, id)
            } else {
                self.notification(method, params)
            };
        }
        let id = match self.stage {
            Stage::Initialize => INITIALIZE,
            Stage::Account => ACCOUNT,
            Stage::Thread => THREAD,
            Stage::Turn => TURN,
        };
        if frame["id"] != id {
            return Update::Ignore;
        }
        let result = &frame["result"];
        if frame.get("error").is_some() {
            return super::agent_feedback::rpc_error(frame).map_or(Update::Lost, Update::Failure);
        }
        if !result.is_object() {
            return Update::Lost;
        }
        match self.stage {
            Stage::Initialize if result["userAgent"].as_str().is_some_and(|v| !v.is_empty()) => {
                self.stage = Stage::Account;
                Update::Initialized
            }
            Stage::Account
                if result["account"]["type"]
                    .as_str()
                    .is_some_and(|kind| !kind.is_empty()) =>
            {
                self.stage = Stage::Thread;
                Update::Send(thread_start(mode, cwd))
            }
            Stage::Account if result.get("account").is_some_and(Value::is_null) => {
                Update::Refused(super::auth::NOT_SIGNED_IN)
            }
            Stage::Account => Update::Refused(super::auth::AUTH_UNAVAILABLE),
            Stage::Thread => {
                let thread = &result["thread"];
                let Some(id) = checked_id(&thread["id"]) else {
                    return Update::Lost;
                };
                if result["modelProvider"] != "openai"
                    || result["approvalPolicy"] != approval_policy(mode)
                    || result["approvalsReviewer"] != "user"
                    || result["cwd"]
                        .as_str()
                        .and_then(|p| Path::new(p).canonicalize().ok())
                        .as_deref()
                        != Some(cwd)
                    || !sandbox_confirmed(result, mode, cwd)
                {
                    return Update::Lost;
                }
                self.thread = Some(id.to_owned());
                self.stage = Stage::Turn;
                Update::Ready(id.to_owned())
            }
            Stage::Turn => self.started(&result["turn"]),
            _ => Update::Lost,
        }
    }

    fn started(&mut self, turn: &Value) -> Update {
        let Some(id) = checked_id(&turn["id"]) else {
            return Update::Lost;
        };
        if self.turn.as_deref().is_some_and(|current| current != id) {
            return Update::Lost;
        }
        if turn["status"] != "inProgress" {
            return Update::Lost;
        }
        if self.turn.is_some() {
            return Update::Ignore;
        }
        self.turn = Some(id.to_owned());
        Update::Acknowledged(id.to_owned())
    }

    fn notification(&mut self, method: &str, params: &Value) -> Update {
        if method == "configWarning" {
            return params["summary"].as_str()
                .and_then(|message| super::agent_feedback::Diagnostic::read(
                    message,
                    Some(airk_core::service_events::workbench_lifecycle::WorkbenchAgentFailureReason::Configuration),
                ))
                .map_or(Update::Ignore, Update::Diagnostic);
        }
        if self.stage != Stage::Turn || self.thread.as_deref() != checked_id(&params["threadId"]) {
            return Update::Ignore;
        }
        if method == "turn/started" {
            return self.started(&params["turn"]);
        }
        if method == "serverRequest/resolved" {
            return rpc_id(&params["requestId"])
                .map(|id| Update::PermissionCleared(id.to_string()))
                .unwrap_or(Update::Ignore);
        }
        let turn_id = if method == "turn/completed" {
            checked_id(&params["turn"]["id"])
        } else {
            checked_id(&params["turnId"])
        };
        if self.turn.is_none() || self.turn.as_deref() != turn_id {
            return Update::Ignore;
        }
        match method {
            "item/agentMessage/delta" => {
                let Some(id) = checked_id(&params["itemId"]) else {
                    return Update::Lost;
                };
                let Some(delta) = params["delta"].as_str() else {
                    return Update::Lost;
                };
                self.streamed_items.insert(id.to_owned());
                if self.streamed_items.len() > MAX_ITEMS {
                    return Update::Lost;
                }
                Update::Text(delta.to_owned())
            }
            "item/started" if params["item"]["type"] == "fileChange" => {
                let item = &params["item"];
                let Some(id) = checked_id(&item["id"]) else {
                    return Update::Lost;
                };
                if self.file_changes.len() >= MAX_ITEMS || self.file_changes.contains_key(id) {
                    return Update::Lost;
                }
                self.file_changes
                    .insert(id.to_owned(), FileChange::parse(&item["changes"]));
                Update::Ignore
            }
            "item/completed" => {
                let item = &params["item"];
                let Some(id) = checked_id(&item["id"]) else {
                    return Update::Lost;
                };
                self.file_changes.remove(id);
                if item["type"] == "agentMessage"
                    && !self.streamed_items.contains(id)
                    && let Some(text) = item["text"].as_str()
                {
                    return Update::Text(text.to_owned());
                }
                Update::Ignore
            }
            "turn/completed" => {
                use super::protocol::Terminal;
                let terminal = match params["turn"]["status"].as_str() {
                    Some("completed") => Terminal::Completed,
                    Some("failed") => Terminal::Failed,
                    Some("interrupted") => Terminal::Cancelled,
                    _ => return Update::Lost,
                };
                let diagnostic = params["turn"]["error"]["message"]
                    .as_str()
                    .and_then(|message| super::agent_feedback::Diagnostic::read(message, None));
                Update::Finished(terminal, diagnostic)
            }
            _ => Update::Ignore,
        }
    }

    fn permission(&mut self, method: &str, params: &Value, id: &Value) -> Update {
        let Some(id) = rpc_id(id) else {
            return Update::Lost;
        };
        if self.stage != Stage::Turn
            || self.thread.as_deref() != checked_id(&params["threadId"])
            || self.turn.is_none()
            || self.turn.as_deref() != checked_id(&params["turnId"])
            || self.permissions.len() >= MAX_ITEMS
            || !self.permissions.insert(id.to_string())
        {
            return Update::Lost;
        }
        let target = match method {
            "item/fileChange/requestApproval" => {
                // A file item is never authority for a broader session grant.
                if params["grantRoot"].is_null() {
                    checked_id(&params["itemId"])
                        .and_then(|item| self.file_changes.remove(item))
                        .flatten()
                } else {
                    None
                }
            }
            "item/commandExecution/requestApproval" => None,
            _ => return Update::Lost,
        };
        let edit = method == "item/fileChange/requestApproval";
        let (path, action, review, targets) = match target {
            Some(change) => (change.path, change.action, change.review, change.targets),
            None if edit => (
                None,
                "Codex did not identify a verifiable file change. Deny and ask Codex to name the files.",
                None,
                Vec::new(),
            ),
            None => (None, "Other tool", None, Vec::new()),
        };
        Update::Permission(Permission {
            id: id.clone(),
            path,
            action,
            review,
            targets,
            edit,
            reason: params["reason"]
                .as_str()
                .map(|text| super::agent_feedback::display(text, 512))
                .filter(|text| !text.trim().is_empty()),
            allow_offered: params["availableDecisions"].is_null()
                || params["availableDecisions"]
                    .as_array()
                    .is_some_and(|choices| choices.iter().any(|choice| choice == "accept")),
            decline_offered: params["availableDecisions"].is_null()
                || params["availableDecisions"]
                    .as_array()
                    .is_some_and(|choices| choices.iter().any(|choice| choice == "decline")),
        })
    }
}

struct FileChange {
    path: Option<String>,
    action: &'static str,
    review: Option<WorkbenchProposedChange>,
    targets: Vec<FileTarget>,
}

struct FileTarget {
    path: Option<String>,
    action: Option<FileAction>,
}

enum FileAction {
    Add,
    Update,
    Delete,
}

impl FileAction {
    fn parse(kind: &Value) -> Option<Self> {
        if !kind["move_path"].is_null() {
            return None;
        }
        match kind["type"].as_str()? {
            "add" => Some(Self::Add),
            "update" => Some(Self::Update),
            "delete" => Some(Self::Delete),
            _ => None,
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Add => "Create file",
            Self::Update => "Edit file",
            Self::Delete => "Delete file",
        }
    }
}

impl FileTarget {
    fn label(&self, index: usize) -> String {
        self.path.as_ref().map_or_else(
            || format!("File {}", index + 1),
            |path| super::agent_feedback::display(path, 4096),
        )
    }
}

impl FileChange {
    fn parse(changes: &Value) -> Option<Self> {
        let changes = changes.as_array()?.as_slice();
        match changes {
            [] => None,
            [change] => Some(Self {
                path: Some(checked_id(&change["path"])?.to_owned()),
                action: FileAction::parse(&change["kind"])?.label(),
                review: change["diff"].as_str().map(permission_material::patch),
                targets: Vec::new(),
            }),
            _ if changes.len() <= MAX_ITEMS => {
                let targets: Vec<_> = changes
                    .iter()
                    .map(|change| FileTarget {
                        path: checked_id(&change["path"]).map(str::to_owned),
                        action: FileAction::parse(&change["kind"]),
                    })
                    .collect();
                let path_bytes: usize = targets
                    .iter()
                    .filter_map(|target| target.path.as_ref())
                    .map(String::len)
                    .sum();
                if path_bytes > MAX_FILE_PATH_BYTES {
                    return None;
                }
                Some(Self {
                    path: None,
                    action: "File changes",
                    review: Some(permission_material::file_patches(
                        changes
                            .iter()
                            .enumerate()
                            .filter_map(|(index, change)| Some((index, change["diff"].as_str()?))),
                    )),
                    targets,
                })
            }
            _ => None,
        }
    }
}

pub(super) struct Permission {
    pub id: Value,
    pub path: Option<String>,
    pub action: &'static str,
    review: Option<WorkbenchProposedChange>,
    targets: Vec<FileTarget>,
    pub edit: bool,
    pub reason: Option<String>,
    pub allow_offered: bool,
    pub decline_offered: bool,
}

impl Permission {
    pub fn is_multi_file(&self) -> bool {
        !self.targets.is_empty()
    }

    pub fn review_at(&self, root: &Path) -> Option<WorkbenchProposedChange> {
        let mut review = self.review.clone()?;
        if self.is_multi_file() {
            review.files = Some(Box::new(WorkbenchChangeFiles {
                paths: self
                    .targets
                    .iter()
                    .enumerate()
                    .map(|(index, target)| target.label(index))
                    .collect(),
                refusal: self.file_refusal(root),
            }));
        }
        Some(review)
    }

    pub fn file_refusal(&self, root: &Path) -> Option<String> {
        self.targets.iter().enumerate().find_map(|(index, target)| {
            let label = target.label(index);
            let Some(path) = &target.path else {
                return Some(format!("{label} has no usable path."));
            };
            let Some(action) = &target.action else {
                return Some(format!("The change to {label} could not be verified."));
            };
            let path = root.join(path);
            let metadata = match action {
                FileAction::Add => path.symlink_metadata(),
                FileAction::Update | FileAction::Delete => path.metadata(),
            };
            match (action, metadata) {
                (FileAction::Add, Ok(_)) => return Some(format!("{label} already exists.")),
                (FileAction::Add, Err(error)) if error.kind() == ErrorKind::NotFound => {}
                (_, Ok(metadata)) if metadata.is_file() => {}
                (_, Err(error)) if error.kind() == ErrorKind::NotFound => {
                    return Some(format!("{label} is missing."));
                }
                _ => return Some(format!("{label} could not be verified.")),
            }
            match outside_root(&path, root) {
                Some(false) => None,
                Some(true) => Some(format!("{label} is outside the working folder.")),
                None => Some(format!("{label} could not be verified.")),
            }
        })
    }

    pub fn reply(&self, allow: bool) -> Value {
        let decision = if allow
            && self.allow_offered
            && self.edit
            && (self.path.is_some() || self.is_multi_file())
        {
            "accept"
        } else {
            "decline"
        };
        json!({"id":self.id,"result":{"decision":decision}})
    }
}

#[cfg(test)]
mod permission_tests {
    use super::*;

    fn approval(changes: &[Value]) -> Permission {
        let mut session = Session::new();
        session.stage = Stage::Turn;
        session.thread = Some("thread-a".into());
        session.turn = Some("turn-a".into());
        if !changes.is_empty() {
            let started = json!({
                "threadId":"thread-a","turnId":"turn-a",
                "item":{"id":"edit","type":"fileChange","changes":changes,"status":"inProgress"}
            });
            assert!(matches!(
                session.notification("item/started", &started),
                Update::Ignore
            ));
        }
        let params = json!({"threadId":"thread-a","turnId":"turn-a","itemId":"edit",
            "startedAtMs":null,"reason":null,"grantRoot":null});
        let Update::Permission(permission) =
            session.permission("item/fileChange/requestApproval", &params, &json!(27))
        else {
            panic!("expected an approval request");
        };
        permission
    }

    fn patch(path: &str, diff: &str) -> Value {
        json!({"path":path,"kind":{"type":"update","move_path":null},"diff":diff})
    }

    #[test]
    fn app_server_file_approval_keeps_the_single_file_and_refuses_an_unmatched_request() {
        let path = "scripts/docs_linkcheck.py";
        let matched = approval(&[patch(path, "-old\n+new\n")]);
        assert_eq!(matched.path.as_deref(), Some(path));
        assert!(matched.review.is_some());
        assert_eq!(matched.reply(true)["result"]["decision"], "accept");

        let unmatched = approval(&[]);
        assert!(unmatched.review.is_none());
        assert!(unmatched.decline_offered);
        assert_eq!(unmatched.reply(true)["result"]["decision"], "decline");
    }

    #[test]
    fn app_server_file_approval_checks_creation_parents() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("edit");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(temp.path().join("outside")).unwrap();
        std::fs::write(root.join("first.py"), "before").unwrap();

        for (path, refusal) in [
            ("tests/nested/new.py", None),
            (
                "../outside/nested/new.py",
                Some("../outside/nested/new.py is outside the working folder."),
            ),
            ("first.py", Some("first.py already exists.")),
        ] {
            let create = json!({"path":path,"kind":{"type":"add"},"diff":"+new\n"});
            let pending = approval(&[patch("first.py", "-before\n+after\n"), create]);
            let review = pending.review_at(&root).unwrap();
            let files = review.files.unwrap();
            assert_eq!(files.paths, ["first.py", path]);
            assert_eq!(files.refusal.as_deref(), refusal, "{path}");
        }
    }

    #[test]
    fn app_server_file_approval_checks_each_path_of_the_matching_item() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("edit");
        std::fs::create_dir_all(root.join("scripts")).unwrap();
        let first = "scripts/docs_linkcheck.py";
        let second = "scripts/test_docs_linkcheck.py";
        std::fs::write(root.join(first), "before").unwrap();
        std::fs::write(root.join(second), "before").unwrap();
        std::fs::write(temp.path().join("test_docs_linkcheck.py"), "outside").unwrap();

        for (path, refusal) in [
            (second, None),
            (
                "../test_docs_linkcheck.py",
                Some("../test_docs_linkcheck.py is outside the working folder."),
            ),
            ("scripts/missing.py", Some("scripts/missing.py is missing.")),
        ] {
            let first_patch = "-old link\r\n+new link\r\n";
            let second_patch = "-old test\n+new test\n";
            let permission = approval(&[patch(first, first_patch), patch(path, second_patch)]);
            let review = permission.review_at(&root).expect("matching file item");
            let files = review.files.expect("one list for the item");
            assert_eq!(files.paths, [first, path]);
            assert_eq!(files.refusal.as_deref(), refusal);
            assert_eq!(review.sections.len(), 2);
            assert_eq!(review.sections[0].file_index, Some(0));
            assert_eq!(review.sections[0].text, first_patch);
            assert_eq!(review.sections[1].file_index, Some(1));
            assert_eq!(review.sections[1].text, second_patch);
            assert_eq!(
                review.shown_bytes as usize,
                first_patch.len() + second_patch.len()
            );
            assert_eq!(review.shown_bytes, review.total_bytes);
        }

        let unresolved = approval(&[patch(first, "+link"), json!({"kind":{"type":"update"}})]);
        assert_eq!(
            unresolved.file_refusal(&root).as_deref(),
            Some("File 2 has no usable path.")
        );
    }
}
