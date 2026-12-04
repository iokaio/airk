// SPDX-License-Identifier: Apache-2.0
//! Exercise the public bridge through actual process stdin and stdout.

use super::*;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

const CHILD_MODE: &str = "AIRK_TEST_MCP_PUBLIC_STDIO_CHILD";
const CHILD_TEST: &str = "remote::stdio_tests::public_stdio_child";

#[derive(Default)]
struct CountedTools(AtomicUsize);

impl RemoteTools for CountedTools {
    fn catalog(&self) -> Vec<Tool> {
        crate::open::local_catalog()
    }

    fn call(&self, tool: String, _: serde_json::Map<String, Value>) -> RemoteFuture<'_> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move { Ok(crate::unified::success(json!({"tool":tool}))) })
    }
}

#[tokio::test]
async fn public_stdio_child() -> Result<()> {
    if std::env::var_os(CHILD_MODE).as_deref() != Some(std::ffi::OsStr::new("1")) {
        return Ok(());
    }
    let backend = Arc::new(CountedTools::default());
    super::serve(backend.clone()).await?;
    assert_eq!(
        backend.0.load(Ordering::SeqCst),
        1,
        "only the public call dispatches"
    );
    Ok(())
}

struct Reap(Child);

impl Drop for Reap {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

#[test]
fn real_stdio_lists_and_dispatches_only_exact_public_names() -> Result<()> {
    let mut command = Command::new(std::env::current_exe()?);
    command
        .args(["--exact", CHILD_TEST, "--nocapture"])
        .env(CHILD_MODE, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = Reap(command.spawn()?);
    let mut input = child.0.stdin.take().context("missing fixture stdin")?;
    let output = child.0.stdout.take().context("missing fixture stdout")?;
    let (send_reply, replies) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || -> Result<()> {
        for line in BufReader::new(output.take(1024 * 1024)).lines() {
            let line = line?;
            // The test runner also writes its own non-JSON progress lines.
            if line.trim_start().starts_with('{') {
                send_reply.send(serde_json::from_str::<Value>(&line)?)?;
            }
        }
        Ok(())
    });
    let mut send = |request: Value| -> Result<()> {
        writeln!(input, "{request}")?;
        input.flush()?;
        Ok(())
    };
    let receive = |id: u64| -> Result<Value> {
        let response = replies.recv_timeout(Duration::from_secs(10))?;
        ensure!(response["id"] == id, "wrong stdio reply: {response}");
        Ok(response)
    };
    send(json!({
        "jsonrpc":"2.0","id":1,"method":"initialize",
        "params":{"protocolVersion":"2025-11-25","capabilities":{},
            "clientInfo":{"name":"public-stdio-fixture","version":"1"}}
    }))?;
    assert_eq!(receive(1)?["result"]["serverInfo"]["name"], "airk");
    send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    send(json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}))?;
    let list = receive(2)?;
    let mut names = list["result"]["tools"]
        .as_array()
        .context("missing stdio tool list")?
        .iter()
        .map(|tool| tool["name"].as_str().context("missing tool name"))
        .collect::<Result<Vec<_>>>()?;
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "airk_help",
            "find_code",
            "read_document",
            "read_work",
            "related_code",
            "trail_query"
        ]
    );

    for (offset, name) in [
        "airk_find_code",
        "airk_read_document",
        "airk_read_work",
        "airk_related_code",
        "airk_trail_query",
        "help",
        "airk_search",
        "search_passages",
        "query_scope",
    ]
    .into_iter()
    .enumerate()
    {
        let id = 3 + offset as u64;
        send(json!({
            "jsonrpc":"2.0","id":id,"method":"tools/call",
            "params":{"name":name,"arguments":{}}
        }))?;
        let reply = receive(id)?;
        assert_eq!(reply["result"]["isError"], true, "{name}: {reply}");
        assert_eq!(
            reply["result"]["structuredContent"]["error"]["code"], "UNKNOWN_TOOL",
            "{name}: {reply}"
        );
    }
    send(json!({
        "jsonrpc":"2.0","id":20,"method":"tools/call",
        "params":{"name":"find_code","arguments":{"query":"fixture"}}
    }))?;
    let reply = receive(20)?;
    assert_eq!(
        reply["result"]["structuredContent"]["tool"], "find_code",
        "{reply}"
    );
    drop(input);

    match replies.recv_timeout(Duration::from_secs(10)) {
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {}
        result => anyhow::bail!("stdio fixture did not close cleanly: {result:?}"),
    }
    reader.join().expect("read fixture stdout")?;
    ensure!(child.0.wait()?.success(), "stdio fixture child failed");
    Ok(())
}
