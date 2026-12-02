// SPDX-License-Identifier: Apache-2.0
//! Stateless service-instance Workbench continuations authenticated against current native context.

use airk_core::workbench_records::reads::ReadRefusal;
use anyhow::{Result, anyhow};
use ring::{
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Serialize, de::DeserializeOwned};

pub(super) struct Codec(hmac::Key);

impl Codec {
    pub(super) fn new() -> Result<Self> {
        let mut key = [0; 32];
        SystemRandom::new()
            .fill(&mut key)
            .map_err(|_| anyhow!("Workbench cursor random source unavailable"))?;
        Ok(Self(hmac::Key::new(hmac::HMAC_SHA256, &key)))
    }

    pub(super) fn seal(
        &self,
        domain: &[u8],
        binding: &impl Serialize,
        position: &impl Serialize,
    ) -> Result<String> {
        let value = serde_json::to_vec(position)?;
        let mac = self.sign_input(domain, binding, &value)?;
        Ok(format!(
            "{}.{}",
            hex(&value),
            hex(hmac::sign(&self.0, &mac).as_ref())
        ))
    }

    pub(super) fn open<P: DeserializeOwned>(
        &self,
        domain: &[u8],
        binding: &impl Serialize,
        token: &str,
    ) -> Result<P, ReadRefusal> {
        let (value, mac) = token.split_once('.').ok_or(ReadRefusal::CursorExpired)?;
        let position = unhex(value).ok_or(ReadRefusal::CursorExpired)?;
        let signature = unhex(mac).ok_or(ReadRefusal::CursorExpired)?;
        let input = self
            .sign_input(domain, binding, &position)
            .map_err(|_| ReadRefusal::CursorExpired)?;
        hmac::verify(&self.0, &input, &signature).map_err(|_| ReadRefusal::CursorExpired)?;
        serde_json::from_slice(&position).map_err(|_| ReadRefusal::CursorExpired)
    }

    fn sign_input(
        &self,
        domain: &[u8],
        binding: &impl Serialize,
        position: &[u8],
    ) -> Result<Vec<u8>> {
        let context = serde_json::to_vec(binding)?;
        let mut framed = Vec::with_capacity(domain.len() + context.len() + position.len() + 16);
        framed.extend_from_slice(domain);
        framed.extend_from_slice(&(context.len() as u64).to_be_bytes());
        framed.extend_from_slice(&context);
        framed.extend_from_slice(position);
        Ok(framed)
    }
}

fn hex(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(char::from(ALPHABET[usize::from(b >> 4)]));
        out.push(char::from(ALPHABET[usize::from(b & 15)]));
    }
    out
}

fn unhex(value: &str) -> Option<Vec<u8>> {
    let (pairs, remainder) = value.as_bytes().as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    pairs
        .iter()
        .map(|pair| {
            let digit = |byte: u8| match byte {
                b'0'..=b'9' => Some(byte - b'0'),
                b'a'..=b'f' => Some(byte - b'a' + 10),
                _ => None,
            };
            Some((digit(pair[0])? << 4) | digit(pair[1])?)
        })
        .collect()
}
