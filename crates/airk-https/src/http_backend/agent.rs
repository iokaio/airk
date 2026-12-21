// SPDX-License-Identifier: Apache-2.0
//! The HTTP backend of the built-in local agent session. It lists the tools of
//! `airk_core::agent_tools` and hands each call to the service unchanged, with
//! the selection that the transport put on the call's context. `airk-https`
//! cannot depend on `airk-service`, so the service injects the [`AgentReader`].
use airk_core::usage::ClientFamily;
use airk_mcp::{
    read_attempt::ReadAttemptContext,
    remote::{RemoteFuture, RemoteTools, Tool, http::AuthenticatedBackendFactory},
};
use serde_json::{Map, Value};
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
};

/// One tool call of an agent. Its selection is on the context.
pub struct AgentRead {
    pub tool: String,
    pub arguments: Map<String, Value>,
    pub client: ClientFamily,
    pub context: ReadAttemptContext,
}

/// The service's entry for agent calls, which answers the whole tool result.
pub type AgentReader = Arc<
    dyn Fn(AgentRead) -> Pin<Box<dyn Future<Output = anyhow::Result<Value>> + Send>> + Send + Sync,
>;

/// The session factory of the local agent session.
pub fn agent_factory(reader: AgentReader) -> AuthenticatedBackendFactory {
    Arc::new(move || {
        Ok(Arc::new(AgentBackend {
            reader: reader.clone(),
            client: Mutex::new(ClientFamily::Unknown),
        }) as Arc<dyn RemoteTools>)
    })
}

struct AgentBackend {
    reader: AgentReader,
    client: Mutex<ClientFamily>,
}

impl RemoteTools for AgentBackend {
    fn catalog(&self) -> Vec<Tool> {
        airk_mcp::agent::tools()
    }
    fn guidance(&self) -> &'static str {
        airk_mcp::agent::INSTRUCTIONS
    }
    /// The service answers Help too, so every transport gets the same answer.
    fn local_help(&self) -> bool {
        false
    }
    /// An agent's reply has one form.
    fn uses_response_mode(&self, _tool: &str) -> bool {
        false
    }
    fn client(&self, client: ClientFamily) {
        *self
            .client
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = client;
    }
    fn call(&self, tool: String, arguments: Map<String, Value>) -> RemoteFuture<'_> {
        let context = ReadAttemptContext::for_tool(&tool, Default::default());
        self.call_with_read_context(tool, arguments, self.query_concurrency(), context)
    }
    fn call_with_read_context(
        &self,
        tool: String,
        arguments: Map<String, Value>,
        _limit: usize,
        context: ReadAttemptContext,
    ) -> RemoteFuture<'_> {
        let client = *self
            .client
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        (self.reader)(AgentRead {
            tool,
            arguments,
            client,
            context,
        })
    }
}

#[cfg(test)]
mod tests;
