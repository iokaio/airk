// SPDX-License-Identifier: Apache-2.0
//! Stateless service-instance Workbench continuations authenticated against current native context.

use airk_core::workbench_records::reads::ReadRefusal;
use anyhow::{Result, anyhow};
use ring::{
    aead, hmac,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Serialize, de::DeserializeOwned};

pub(super) struct Codec {
    signing: hmac::Key,
    sealing: aead::LessSafeKey,
}

impl Codec {
    pub(super) fn new() -> Result<Self> {
        let mut keys = [0; 64];
        SystemRandom::new()
            .fill(&mut keys)
            .map_err(|_| anyhow!("Workbench cursor random source unavailable"))?;
        let (signing, sealing) = keys.split_at(32);
        let sealing = aead::UnboundKey::new(&aead::AES_256_GCM, sealing)
            .map_err(|_| anyhow!("Workbench cursor sealing key unavailable"))?;
        Ok(Self {
            signing: hmac::Key::new(hmac::HMAC_SHA256, signing),
            sealing: aead::LessSafeKey::new(sealing),
        })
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
            hex(hmac::sign(&self.signing, &mac).as_ref())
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
        hmac::verify(&self.signing, &input, &signature).map_err(|_| ReadRefusal::CursorExpired)?;
        serde_json::from_slice(&position).map_err(|_| ReadRefusal::CursorExpired)
    }

    /// Project list positions can name withheld rows. Authenticate the live
    /// binding as associated data and encrypt the position itself.
    pub(super) fn seal_private(
        &self,
        domain: &[u8],
        binding: &impl Serialize,
        position: &impl Serialize,
    ) -> Result<String> {
        let mut value = serde_json::to_vec(position)?;
        let mut nonce = [0; aead::NONCE_LEN];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| anyhow!("Workbench cursor nonce unavailable"))?;
        let context = self.sign_input(domain, binding, &[])?;
        self.sealing
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::from(context),
                &mut value,
            )
            .map_err(|_| anyhow!("Workbench cursor could not be sealed"))?;
        Ok(format!("{}.{}", hex(&nonce), hex(&value)))
    }

    pub(super) fn open_private<P: DeserializeOwned>(
        &self,
        domain: &[u8],
        binding: &impl Serialize,
        token: &str,
    ) -> Result<P, ReadRefusal> {
        let expired = ReadRefusal::CursorExpired;
        let (nonce, value) = token.split_once('.').ok_or(expired)?;
        let nonce = unhex(nonce).ok_or(expired)?;
        let nonce = aead::Nonce::try_assume_unique_for_key(&nonce).map_err(|_| expired)?;
        let mut value = unhex(value).ok_or(expired)?;
        let context = self.sign_input(domain, binding, &[]).map_err(|_| expired)?;
        let position = self
            .sealing
            .open_in_place(nonce, aead::Aad::from(context), &mut value)
            .map_err(|_| expired)?;
        serde_json::from_slice(position).map_err(|_| expired)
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
