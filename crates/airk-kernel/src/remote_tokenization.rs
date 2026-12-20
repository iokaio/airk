// SPDX-License-Identifier: Apache-2.0
//! Calibration calls a supplied tokenizer session and retains no provider runtime.
#[cfg(test)]
use crate::usage::read_usage_input;
use airk_core::usage::TokenizerIdentity;
use airk_retrieval::embedding_worker::{self, RemoteSession, Request, Response};
use anyhow::{Result, bail, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{path::Path, sync::Arc};

pub(crate) struct RemoteTokenizer {
    session: Arc<dyn RemoteSession>,
    identity: TokenizerIdentity,
    description: Value,
}

impl RemoteTokenizer {
    #[cfg(test)]
    pub(crate) fn open(path: &Path) -> Result<Self> {
        Self::open_checked(path, None)
    }
    #[cfg(test)]
    fn open_checked(
        path: &Path,
        expected: Option<airk_core::identity::Sha256Digest>,
    ) -> Result<Self> {
        let bytes = read_usage_input(path, 1_048_576)?;
        Self::open_captured(path, bytes, expected)
    }

    pub(crate) fn open_captured(
        path: &Path,
        bytes: Vec<u8>,
        expected: Option<airk_core::identity::Sha256Digest>,
    ) -> Result<Self> {
        ensure!(
            expected.is_none_or(|expected| airk_core::identity::Sha256Digest::from_bytes(
                Sha256::digest(&bytes).into()
            ) == expected),
            "selected calibration definition changed before setup"
        );
        let value: Value = serde_json::from_slice(&bytes)?;
        ensure!(
            value["schema"] == 2,
            "remote tokenizer requires manifest schema 2"
        );
        // The owning Kernel authorized this spelling; protected input readers
        // and the helper must retain it instead of resolving a replacement link.
        let path = std::path::absolute(path)?;
        let session = embedding_worker::connector()?.tokenizer(&path)?;
        let response = session.request(Request::TokenizerOpen {
            protocol: embedding_worker::PROTOCOL,
            version: env!("CARGO_PKG_VERSION").into(),
            path,
        })?;
        match response {
            Response::TokenizerOpened {
                identity,
                description,
            } => {
                let mut hash = Sha256::new();
                hash.update(b"airk-local-calibration/2\0tokenizers/0.23.2\0");
                hash.update(&bytes);
                ensure!(
                    identity.definition_sha256 == format!("{:x}", hash.finalize()),
                    "calibration definition changed during helper setup"
                );
                Ok(Self {
                    session,
                    identity,
                    description,
                })
            }
            _ => bail!("invalid tokenizer worker response"),
        }
    }
    pub(crate) fn identity(&self) -> &TokenizerIdentity {
        &self.identity
    }

    pub(crate) fn count(&self, text: &str) -> Result<u64> {
        ensure!(text.len() <= 262_144, "tokenizer text exceeds bound");
        match self
            .session
            .request(Request::TokenCount { text: text.into() })?
        {
            Response::TokenCount { count } => Ok(count),
            _ => bail!("invalid tokenizer response"),
        }
    }

    pub(crate) fn description(&self) -> Value {
        self.description.clone()
    }
}
