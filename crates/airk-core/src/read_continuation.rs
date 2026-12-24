// SPDX-License-Identifier: Apache-2.0
//! The page token of every read: `p_` and 74 lower-case hexadecimal characters.
//! It binds the request, the effective scope and the publications. A token
//! grants nothing, and its position can only reach results that the same
//! request may already read.
use crate::{
    identity::{Sha256Digest, framed_digest},
    location_selection::LocationRequest,
    read_scope::{EvidenceBase, MemberPublication},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::fmt;

const VERSION: u8 = 1;
const BOUND: usize = 16;
const BYTES: usize = 1 + 2 * BOUND + 4;

/// Both limits after the service filled in its defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadLimits {
    pub time_ms: u64,
    pub max_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContinuationRefused {
    /// Damaged, an unknown version, or a position out of range.
    Invalid,
    /// The request changed since the page that issued the token.
    Mismatch,
    /// A publication, group or policy changed.
    Stale,
}

impl ContinuationRefused {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Invalid => "continuation_invalid",
            Self::Mismatch => "continuation_mismatch",
            Self::Stale => "stale_continuation",
        }
    }
}

impl fmt::Display for ContinuationRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Invalid => "the page token is damaged or out of range",
            Self::Mismatch => "the page token belongs to another request",
            Self::Stale => "the results changed. Start again without the page token",
        })
    }
}
impl std::error::Error for ContinuationRefused {}

/// `airk/read-request/1` over four JSON fields. `operation` is the tagged
/// operation with its complete input, which never contains the page token.
pub fn request_digest(
    base: &EvidenceBase,
    locations: &LocationRequest,
    operation: &impl Serialize,
    limits: &ReadLimits,
) -> Result<Sha256Digest> {
    Ok(framed_digest(
        b"airk/read-request/1",
        &[
            &serde_json::to_vec(base)?,
            &serde_json::to_vec(locations)?,
            &serde_json::to_vec(operation)?,
            &serde_json::to_vec(limits)?,
        ],
    ))
}

/// `airk/read-state/1` over the raw scope digest, the publications by folder,
/// and the sorted version names of what the operation used.
pub fn state_digest(
    scope: &Sha256Digest,
    publications: &[MemberPublication],
    versions: &[&str],
) -> Result<Sha256Digest> {
    ensure!(
        publications
            .windows(2)
            .all(|pair| pair[0].index_id < pair[1].index_id)
            && versions.windows(2).all(|pair| pair[0] < pair[1]),
        "read state lists are sorted and distinct"
    );
    Ok(framed_digest(
        b"airk/read-state/1",
        &[
            scope.as_bytes(),
            &serde_json::to_vec(publications)?,
            &serde_json::to_vec(versions)?,
        ],
    ))
}

/// The token for the page after `position` results.
pub fn issue(request: &Sha256Digest, state: &Sha256Digest, position: u32) -> Result<String> {
    ensure!(position > 0, ContinuationRefused::Invalid);
    let bytes: Vec<u8> = std::iter::once(VERSION)
        .chain(request.as_bytes()[..BOUND].iter().copied())
        .chain(state.as_bytes()[..BOUND].iter().copied())
        .chain(position.to_be_bytes())
        .collect();
    let digits: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!("p_{digits}"))
}

/// Validate only the representation, before resolving the caller's selection.
pub fn check_format(token: &str) -> Result<(), ContinuationRefused> {
    decode_current(token).map(|_| ())
}

/// The position a token claims once its version and request match, so the
/// service knows how deep each member must read. It may be out of range: a
/// changed state comes before an invalid position, so only [`resume`] judges
/// it, against the state those reads observed. The caller bounds its work.
pub fn position(token: &str, request: &Sha256Digest) -> Result<u32, ContinuationRefused> {
    let bytes = decode_current(token)?;
    if bytes[1..=BOUND] != request.as_bytes()[..BOUND] {
        return Err(ContinuationRefused::Mismatch);
    }
    Ok(claimed(&bytes))
}

fn claimed(bytes: &[u8; BYTES]) -> u32 {
    let mut position = [0; 4];
    position.copy_from_slice(&bytes[1 + 2 * BOUND..]);
    u32::from_be_bytes(position)
}

/// Check one token after the caller's access was established, in this order:
/// version, request, state, position. `maximum` is the last position that the
/// sequence and the depth limit allow.
pub fn resume(
    token: &str,
    request: &Sha256Digest,
    state: &Sha256Digest,
    maximum: u32,
) -> Result<u32, ContinuationRefused> {
    let bytes = decode_current(token)?;
    if bytes[1..=BOUND] != request.as_bytes()[..BOUND] {
        return Err(ContinuationRefused::Mismatch);
    }
    if bytes[1 + BOUND..=2 * BOUND] != state.as_bytes()[..BOUND] {
        return Err(ContinuationRefused::Stale);
    }
    match claimed(&bytes) {
        position if (1..=maximum).contains(&position) => Ok(position),
        _ => Err(ContinuationRefused::Invalid),
    }
}

/// The refusal for a token whose state can no longer be computed, because the
/// base it was issued over no longer resolves. The version and the request are
/// judged as [`resume`] judges them; the state has then changed.
pub fn unresolved(token: &str, request: &Sha256Digest) -> ContinuationRefused {
    match decode(token) {
        Some(bytes) if bytes[0] != VERSION => ContinuationRefused::Invalid,
        Some(bytes) if bytes[1..=BOUND] != request.as_bytes()[..BOUND] => {
            ContinuationRefused::Mismatch
        }
        Some(_) => ContinuationRefused::Stale,
        None => ContinuationRefused::Invalid,
    }
}

fn decode_current(token: &str) -> Result<[u8; BYTES], ContinuationRefused> {
    decode(token)
        .filter(|bytes| bytes[0] == VERSION)
        .ok_or(ContinuationRefused::Invalid)
}

fn decode(token: &str) -> Option<[u8; BYTES]> {
    let digits = token.strip_prefix("p_")?.as_bytes();
    if digits.len() != 2 * BYTES {
        return None;
    }
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    };
    let mut bytes = [0; BYTES];
    for (position, byte) in bytes.iter_mut().enumerate() {
        *byte = (digit(digits[2 * position])? << 4) | digit(digits[2 * position + 1])?;
    }
    Some(bytes)
}
