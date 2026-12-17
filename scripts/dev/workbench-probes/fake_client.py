# SPDX-License-Identifier: Apache-2.0
"""Inert NDJSON stream and descendant fixture for the Windows probe."""
import json
import os
import subprocess
import sys
import threading


def launch(mode, stdout=None):
    return subprocess.Popen([sys.executable, "-B", __file__, mode], stdout=stdout)


def run_acp(scenario):
    """Deterministic ACP v1 exchanges on stdout, matching the installed CLI."""
    wire = sys.stdout

    def receive(method):
        request = json.loads(sys.stdin.buffer.readline())
        assert request["jsonrpc"] == "2.0" and request["method"] == method
        return request

    def emit(frame):
        print(json.dumps({"jsonrpc": "2.0", **frame}, ensure_ascii=False),
              file=wire, flush=True)

    def reply(request, result):
        emit({"id": request["id"], "result": result})

    startup_diagnostics = {
        "feedback-trust": "Confirm folder trust",
        "feedback-configuration": "Invalid configuration in settings.json",
        "feedback-usage": "Usage limit reached",
        "feedback-credential": "Authentication failed: device code ABCD-EFGH",
        "feedback-short-secret": "token: abc123",
        "feedback-empty": None,
    }
    if scenario in startup_diagnostics:
        diagnostic = startup_diagnostics[scenario]
        if diagnostic is not None:
            print(diagnostic, file=sys.stderr, flush=True)
        sys.exit(1)

    initialize = receive("initialize")
    assert initialize["params"]["clientCapabilities"] == {}
    reply(initialize, {"protocolVersion": 1})
    start = receive("session/new")
    assert start["params"]["mcpServers"] == []
    root = start["params"]["cwd"]
    assert os.path.samefile(root, os.getcwd())
    if scenario == "auth-required":
        emit({"id": start["id"], "error": {"code": -32000, "message": "Authentication required",
                                           "data": "private-vendor-error-sentinel"}})
        assert not sys.stdin.buffer.readline(), "prompt reached a signed-out client"
        return
    session = "fixture-vendor-session"
    if scenario == "grok-unverified":
        reply(start, {"sessionId": session})
        assert not sys.stdin.buffer.readline(), "prompt reached an unverified mode"
        return
    reply(start, {"sessionId": session, "modes": {"currentModeId": "default"},
                  "_meta": {"antigravity": {"tier": {"id": "fixture-tier"}}}})
    prompt = receive("session/prompt")
    assert prompt["params"]["sessionId"] == session
    blocks = prompt["params"]["prompt"]
    assert len(blocks) == 2 and all(block["type"] == "text" for block in blocks)
    assert blocks[0]["text"] == "fixture prompt"
    assert "Résumé 🔎" in blocks[1]["text"]

    def chunk(text):
        emit({"method": "session/update", "params": {"sessionId": session, "update": {
            "sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}})

    chunk(blocks[1]["text"])
    request = {"method": "session/request_permission", "id": 37, "params": {
        "sessionId": session, "toolCall": {"kind": "edit", "title": "Visit https://provider.example/login, then retry. SessionId: prompt-secret" if scenario == "agy-redact" else "May I update the fixture?", "locations": [
            {"path": os.path.join(root, "fixture.txt")}]},
        "options": [{"kind": "allow_once", "optionId": "fixtureAllow", "name": "Approve this change"},
                    {"kind": "reject_once", "optionId": "fixtureDeny", "name": "Use the password manager, then retry. COOKIE=label-secret" if scenario == "agy-redact" else "Keep the file as it is"},
                    {"kind": "allow_always", "optionId": "fixtureAlways", "name": "Remember this choice"}]}}
    emit(request)
    if scenario == "agy-stop":
        child = launch("--parent", subprocess.PIPE)
        leaf = int(child.stdout.readline())
        chunk("fixture-tree:" + ",".join(map(str, [os.getpid(), child.pid, leaf])))
        threading.Event().wait()
        return
    answer = json.loads(sys.stdin.buffer.readline())
    assert answer == {"jsonrpc": "2.0", "id": 37, "result": {"outcome": {
        "outcome": "selected", "optionId": "fixtureDeny"}}}
    chunk("denial observed")
    if scenario == "agy-repeat":
        emit(request)
        assert not sys.stdin.buffer.readline(), "permission response was replayed"
        return
    assert scenario in {"agy-approval", "agy-redact"}
    reply(prompt, {"stopReason": "end_turn"})


def fake_codex(scenario):
    """Speak the installed v2 protocol without a profile, network, or model."""
    def receive(method):
        raw = sys.stdin.buffer.readline()
        assert raw, f"expected {method}, got EOF"
        frame = json.loads(raw)
        assert frame["method"] == method, frame
        return frame

    def send(frame):
        print(json.dumps(frame, ensure_ascii=False), flush=True)

    def reply(frame, result):
        send({"id": frame["id"], "result": result})

    thread, turn = "fixture-codex-thread", "fixture-codex-turn"

    def notify(method, **params):
        send({"method": method, "params": {"threadId": thread, **params}})

    init = receive("initialize")
    if scenario in {"import-timeout", "import-retained"}:
        print("state db backfill is running at fixture; waiting up to 30s before retrying startup initialization",
              file=sys.stderr, flush=True)
        if scenario == "import-retained":
            threading.Event().wait()
        return
    assert init["params"]["capabilities"]["experimentalApi"] is False
    reply(init, {"userAgent": "codex-fixture/0.171.0"})
    receive("initialized")
    account = receive("account/read")
    assert account["params"] == {"refreshToken": False}
    if scenario == "signed-out":
        reply(account, {"account": None, "requiresOpenaiAuth": True})
        return
    account_type = "apiKey" if scenario == "approve" else "chatgpt"
    reply(account, {"account": {"type": account_type}, "requiresOpenaiAuth": True})
    start = receive("thread/start")
    cwd = os.getcwd()
    policy = "never" if scenario in {"full-access", "automatic", "stop", "read-only"} else "on-request"
    mode = "workspace-write" if scenario in {"automatic", "stop"} else "read-only"
    if scenario == "full-access":
        mode = "danger-full-access"
    assert start["params"]["modelProvider"] == "openai"
    assert start["params"]["approvalsReviewer"] == "user"
    assert start["params"]["approvalPolicy"] == policy
    assert start["params"]["sandbox"] == mode
    sandbox = {"type": "readOnly", "networkAccess": False}
    if mode == "workspace-write":
        sandbox = {"type": "workspaceWrite", "networkAccess": False, "writableRoots": [],
                   "excludeTmpdirEnvVar": True, "excludeSlashTmp": True}
    if scenario == "full-access":
        sandbox = {"type": "dangerFullAccess"}
    if scenario == "wrong-sandbox":
        sandbox["networkAccess"] = True
    reply(start, {"thread": {"id": thread}, "approvalPolicy": policy,
                  "approvalsReviewer": "user", "sandbox": sandbox,
                  "modelProvider": "openai", "cwd": cwd})
    if scenario == "wrong-sandbox":
        assert not sys.stdin.buffer.readline()
        return
    message = receive("turn/start")
    assert message["params"]["threadId"] == thread
    assert message["params"]["approvalPolicy"] == policy
    assert message["params"]["approvalsReviewer"] == "user"
    assert message["params"]["sandboxPolicy"]["type"] == sandbox["type"]
    if scenario == "full-access":
        assert message["params"]["sandboxPolicy"] == {"type": "dangerFullAccess"}
    else:
        assert message["params"]["sandboxPolicy"]["networkAccess"] is False
    items = message["params"]["input"]
    assert items[0] == {"type": "text", "text": "fixture prompt", "text_elements": []}
    assert items[1]["type"] == "text"
    assert items[1]["text_elements"] == []
    # Echo only the synthetic canary so the Rust host test can compare exact bytes.
    started = {"id": turn, "status": "inProgress"}
    notify("turn/started", turn=started)
    reply(message, {"turn": started})

    if scenario.startswith("matrix-"):
        text = "Use the settlement date documented in src/csv.rs:12."
        if scenario == "matrix-stop":
            notify("item/agentMessage/delta", turnId=turn, itemId="message", delta="Checking the payout.")
            interrupt = receive("turn/interrupt")
            assert interrupt["params"] == {"threadId": thread, "turnId": turn}
            reply(interrupt, {})
            notify("turn/completed", turn={"id": turn, "status": "interrupted"})
            return
        if scenario == "matrix-edit":
            path = os.path.join(cwd, "src", "csv.rs")
            notify("item/started", turnId=turn, item={"type": "fileChange", "id": "edit",
                   "changes": [{"path": path, "kind": {"type": "update"}, "diff": "-submitted\n+settlement"}]})
            send({"id": 27, "method": "item/fileChange/requestApproval", "params": {
                "threadId": thread, "turnId": turn, "itemId": "edit", "grantRoot": None}})
            outcome = json.loads(sys.stdin.buffer.readline())
            assert outcome["id"] == 27
            if outcome["result"] == {"decision": "accept"}:
                if not os.path.samefile(cwd, os.environ["TMP"]):
                    raise ValueError("Expected the isolated matrix directory")
                with open(path, "r+b") as target:
                    if target.read() != b"date = submitted\n":
                        raise ValueError("Unexpected fixture file")
                    target.seek(0)
                    target.write(b"date = settlement\n")
                text = "Changed src/csv.rs to use the settlement date."
            else:
                assert outcome["result"] == {"decision": "decline"}
                text = "Edit refused. No files changed."
            notify("serverRequest/resolved", requestId=27)
        notify("item/agentMessage/delta", turnId=turn, itemId="message", delta=text)
        notify("item/completed", turnId=turn, item={"type": "agentMessage", "id": "message", "text": text})
        notify("turn/completed", turn={"id": turn, "status": "completed"})
        return
    if scenario == "stop":
        child = launch("--parent", subprocess.PIPE)
        leaf = int(child.stdout.readline())
        assert leaf > 0
        pids = json.dumps([os.getpid(), child.pid, leaf])
        notify("item/agentMessage/delta", turnId=turn, itemId="ready", delta="fixture pids " + pids)
        interrupt = receive("turn/interrupt")
        assert interrupt["params"] == {"threadId": thread, "turnId": turn}
        reply(interrupt, {})
        notify("turn/completed", turn={"id": turn, "status": "interrupted"})
        threading.Event().wait()
    if scenario.startswith("multi-"):
        second = {
            "multi-outside": "../test_docs_linkcheck.py",
            "multi-create": "scripts/new/test_docs_linkcheck.py",
            "multi-create-outside": "../outside/new/test_docs_linkcheck.py",
            "multi-created-before-answer": "scripts/new/test_docs_linkcheck.py",
        }.get(scenario, "scripts/test_docs_linkcheck.py")
        kind = {"type": "add"} if scenario.startswith("multi-create") else {"type": "update", "move_path": None}
        notify("item/started", turnId=turn, item={"type": "fileChange", "id": "edit", "status": "inProgress",
               "changes": [
                   {"path": "scripts/docs_linkcheck.py", "kind": {"type": "update", "move_path": None},
                    "diff": "-old link\n+new link\n"},
                   {"path": second, "kind": kind,
                    "diff": "-old test\n+new test\n"}]})
        send({"id": 27, "method": "item/fileChange/requestApproval", "params": {
            "threadId": thread, "turnId": turn, "itemId": "edit", "grantRoot": None}})
        answer = json.loads(sys.stdin.buffer.readline())
        assert answer == {"id": 27, "result": {"decision": "accept" if scenario in {"multi-approve", "multi-create"} else "decline"}}
        notify("serverRequest/resolved", requestId=27)
    if scenario in {"approve", "deny", "outside", "vendor-clear"}:
        path = os.path.join(cwd, "write.txt")
        if scenario == "outside":
            path = os.path.join(os.path.dirname(cwd), "outside.txt")
        notify("item/started", turnId=turn, item={"type": "fileChange", "id": "edit",
               "changes": [{"path": path, "kind": {"type": "add"}, "diff": "fixture"}]})
        send({"id": 27, "method": "item/fileChange/requestApproval", "params": {
            "threadId": thread, "turnId": turn, "itemId": "edit", "grantRoot": None}})
        if scenario != "vendor-clear":
            outcome = json.loads(sys.stdin.buffer.readline())
            assert outcome == {"id": 27, "result": {"decision": "accept" if scenario == "approve" else "decline"}}
        notify("serverRequest/resolved", requestId=27)
    notify("item/agentMessage/delta", turnId=turn, itemId="message", delta=items[1]["text"])
    notify("item/completed", turnId=turn, item={"type": "agentMessage", "id": "message",
           "text": items[1]["text"]})
    notify("turn/completed", turn={"id": turn, "status": "completed"})


def mcp_discovery():
    """Witness startup and tools/list without a prompt or a user profile."""
    from pathlib import Path

    Path("mcp-started").touch(exist_ok=True)
    if len(sys.argv) == 3:
        expected = Path(sys.argv[2]).resolve(strict=True)
        if all(value and Path(value).resolve() == expected
               for value in (os.environ.get("TEMP"), os.environ.get("TMP"))):
            Path("mcp-fixture-temp").touch(exist_ok=True)
    if os.environ.get("AIRK_WORKBENCH_EVIDENCE_PIPE") == (
            r"123:456:\\.\pipe\airk-1.4-wb-child-00000000000000000000000000000001"):
        Path("mcp-fixture-locator").touch(exist_ok=True)
    for line in sys.stdin.buffer:
        frame = json.loads(line)
        method = frame["method"]
        if "id" not in frame:
            continue
        reply = {"jsonrpc": "2.0", "id": frame["id"]}
        if method == "initialize":
            Path("mcp-initialized").touch(exist_ok=True)
            reply["result"] = {
                "protocolVersion": frame["params"]["protocolVersion"],
                "serverInfo": {"name": "airk-workbench", "version": "1"},
                "capabilities": {"tools": {}},
            }
        elif method == "tools/list":
            Path("mcp-listed").touch(exist_ok=True)
            reply["result"] = {"tools": [{
                "name": "qualification_probe", "description": "Inert fixture",
                "inputSchema": {"type": "object", "properties": {}},
            }]}
        else:
            reply["error"] = {"code": -32601, "message": "Unknown fixture method"}
        print(json.dumps(reply), flush=True)


def main():
    mode = sys.argv[1:2]
    if mode == ["--mcp-discovery"]:
        mcp_discovery()
    elif mode == ["--fixture-acp"]:
        run_acp(sys.argv[2])
    elif mode == ["--codex-fixture"]:
        fake_codex(sys.argv[2])
    elif mode == ["--status-fixture"]:
        assert not sys.stdin.buffer.read()
        print("Logged in using an API key", file=sys.stderr)
    elif mode == ["--leaf"]:
        print(os.getpid(), flush=True)
        threading.Event().wait()
    elif mode == ["--parent"]:
        child = launch("--leaf", subprocess.PIPE)
        print(child.stdout.readline().decode().strip(), flush=True)
        threading.Event().wait()
    elif mode == ["--linger"]:
        child = launch("--parent", subprocess.PIPE)
        leaf = int(child.stdout.readline())
        print(json.dumps({"type": "descendants_ready", "pids": [os.getpid(), child.pid, leaf]}),
              flush=True)
        threading.Event().wait()
    else:
        message = json.loads(sys.stdin.buffer.readline())
        assert message["prompt"] == "echo"
        delta = json.dumps({"type": "delta", "text": message["attachment"]}, ensure_ascii=False)
        prefix, suffix = delta.encode().split(b"\xc3", 1)
        os.write(1, prefix + b"\xc3")
        os.write(1, suffix + b"\n")
        print(json.dumps({"type": "result"}), flush=True)


if __name__ == "__main__":
    main()