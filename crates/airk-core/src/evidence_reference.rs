// SPDX-License-Identifier: Apache-2.0
//! `ref_…`: one opaque, versioned token for the source that one citation
//! names (read contract, section 5, "References").
//!
//! The token holds the folder, the source root, the hash of the whole indexed
//! file, the path, the original locator and the cited cells. It does not hold
//! the publication, so it stays the same after a new index run over an
//! unchanged file. The service stores nothing about it, so it works after a
//! restart, an update or a rebuild.
//!
//! A token grants nothing and its content is untrusted input. Its check value
//! finds damage from copying; it is not a signature, and a caller can build a
//! valid token by hand. Opening one therefore gets what the same caller may
//! read by path, and access is checked before anything is looked up and again
//! at delivery.
use crate::{
    DocumentLocation,
    evidence_report::{EvidenceCitation, original_locator},
    identity::{Incarnation, Sha256Digest, framed_digest},
    index_catalog::{IndexId, SourceRootId},
    location::RegionLocation,
    location_selection::Location,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

const PREFIX: &str = "ref_";
const VERSION: u8 = 1;
/// Characters of the longest token. A longer one is refused before any of it
/// is decoded, and a citation that would need more has no reference.
pub const MAX_REFERENCE_CHARS: usize = 8_192;
const CHECK: usize = 8;
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// The text is no reference of this version in its one spelling. No file was
/// opened to find that out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidReference;

impl std::fmt::Display for InvalidReference {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("the text is no reference")
    }
}

impl std::error::Error for InvalidReference {}

/// What a reference identifies: every field of its citation except the
/// publication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceReference {
    pub at: Location,
    pub content_hash: Sha256Digest,
    pub location: DocumentLocation,
    pub cells: Option<String>,
}

impl EvidenceReference {
    pub fn of(citation: &EvidenceCitation) -> Self {
        Self {
            at: citation.at.clone(),
            content_hash: citation.content_hash,
            location: citation.location.clone(),
            cells: citation.cells.clone(),
        }
    }

    /// The one spelling of this reference, or `None` when it would be longer
    /// than [`MAX_REFERENCE_CHARS`]. Nothing is ever shortened to fit.
    pub fn token(&self) -> Option<String> {
        let mut bytes = vec![VERSION];
        bytes.extend(self.at.index_id.identity().as_bytes());
        bytes.extend(self.at.source_root_id.identity().as_bytes());
        bytes.extend(self.content_hash.as_bytes());
        text(&mut bytes, &self.at.path);
        match &self.location {
            DocumentLocation::Lines { start, end } => numbers(&mut bytes, 0, &[*start, *end]),
            DocumentLocation::Block { number } => numbers(&mut bytes, 1, &[*number]),
            DocumentLocation::Slide { number } => numbers(&mut bytes, 2, &[*number]),
            DocumentLocation::TableRow { table, row } => numbers(&mut bytes, 3, &[*table, *row]),
            DocumentLocation::WorksheetRow { sheet, row } => {
                numbers(&mut bytes, 4, &[*row]);
                text(&mut bytes, sheet);
            }
            DocumentLocation::Mapped { region } => {
                numbers(&mut bytes, 5, &[]);
                text(&mut bytes, &serde_json::to_string(region).ok()?);
            }
        }
        match &self.cells {
            None => bytes.push(0),
            Some(cells) => {
                bytes.push(1);
                text(&mut bytes, cells);
            }
        }
        bytes.extend(check(&bytes));
        let token = format!("{PREFIX}{}", encode(&bytes));
        (token.len() <= MAX_REFERENCE_CHARS).then_some(token)
    }

    /// Read one token. Length, alphabet, version, check value, form and the
    /// one spelling are all judged from the text alone.
    pub fn parse(token: &str) -> Result<Self, InvalidReference> {
        if token.len() > MAX_REFERENCE_CHARS {
            return Err(InvalidReference);
        }
        Self::decoded(token)
            .ok()
            .filter(|reference| reference.token().as_deref() == Some(token))
            .ok_or(InvalidReference)
    }

    fn decoded(token: &str) -> Result<Self> {
        let bytes = token
            .strip_prefix(PREFIX)
            .and_then(decode)
            .context("not a reference")?;
        ensure!(bytes.first() == Some(&VERSION), "unknown version");
        let (body, found) = bytes
            .len()
            .checked_sub(CHECK)
            .map(|end| bytes.split_at(end))
            .context("a reference is cut")?;
        ensure!(found == check(body), "a reference is damaged");
        let mut left = &body[1..];
        let index_id = IndexId::from_identity(Incarnation::from_bytes(array(&mut left)?));
        let source_root_id =
            SourceRootId::from_identity(Incarnation::from_bytes(array(&mut left)?));
        let content_hash = Sha256Digest::from_bytes(array(&mut left)?);
        let path = read_text(&mut left)?;
        crate::index_catalog::relative_path(&path, false)?;
        let location = match array::<1>(&mut left)?[0] {
            0 => DocumentLocation::Lines {
                start: number(&mut left)?,
                end: number(&mut left)?,
            },
            1 => DocumentLocation::Block {
                number: number(&mut left)?,
            },
            2 => DocumentLocation::Slide {
                number: number(&mut left)?,
            },
            3 => DocumentLocation::TableRow {
                table: number(&mut left)?,
                row: number(&mut left)?,
            },
            4 => {
                let row = number(&mut left)?;
                DocumentLocation::WorksheetRow {
                    sheet: read_text(&mut left)?,
                    row,
                }
            }
            5 => DocumentLocation::Mapped {
                region: serde_json::from_str::<RegionLocation>(&read_text(&mut left)?)?,
            },
            _ => anyhow::bail!("unknown locator"),
        };
        let cells = match array::<1>(&mut left)?[0] {
            0 => None,
            1 => Some(read_text(&mut left)?),
            _ => anyhow::bail!("unknown cells"),
        };
        ensure!(left.is_empty(), "a reference holds more than one citation");
        original_locator(&location, cells.as_deref())?;
        Ok(Self {
            at: Location {
                index_id,
                source_root_id,
                path,
            },
            content_hash,
            location,
            cells,
        })
    }
}

/// The reference that a reply puts beside `citation`.
pub fn reference_to(citation: &EvidenceCitation) -> Option<String> {
    EvidenceReference::of(citation).token()
}

/// A reference in a reply belongs to the citation beside it, and is absent
/// only when that citation can have none.
pub fn belongs(reference: Option<&str>, citation: Option<&EvidenceCitation>) -> bool {
    citation.and_then(reference_to).as_deref() == reference
}

/// Whether a cited file is still what its reference names. The whole file is
/// compared, so a change outside the cited passage is `changed` as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceOutcome {
    /// The file is at its place and has the cited content.
    Matched,
    /// The file is gone, and exactly one file that the index lists with this
    /// content still has it. Files that changed since the last index run were
    /// not searched.
    Moved,
    /// The file is at its place with other content.
    Changed,
    /// The file is gone, and none or more than one of the files that the index
    /// lists with this content still has it. Files that changed since the last
    /// index run were not searched.
    Missing,
    /// Nothing says so. [`UncheckedCause`] says why.
    Unchecked,
}

/// Why a reference is `unchecked`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UncheckedCause {
    /// The index does not hold the cited place, so nothing there was read. An
    /// agent is told no more than that: the place may be new, removed, left out
    /// or invented.
    NotIndexed,
    /// The file or its folder could not be read, or its source root is not
    /// proved to be the one that was indexed.
    Unreadable,
    /// The file is gone, and the search among the files that the index lists
    /// with this content was cut, or a folder did not answer.
    SearchIncomplete,
}

/// `verify`: judge one reference against the files as they are now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VerifyInput {
    #[serde(rename = "ref")]
    pub reference: String,
}

/// A place that a caller can paste back, with the folder that holds it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PublishedPlace {
    pub at: Location,
    /// The indexed spelling.
    pub path: String,
}

/// The answer always names the original place and passage, also when the file
/// is no longer there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VerifyOutput {
    #[serde(rename = "ref")]
    pub reference: String,
    pub outcome: ReferenceOutcome,
    /// Present exactly with `unchecked`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<UncheckedCause>,
    /// The cited file and its spelling when it was cited.
    pub cited: PublishedPlace,
    pub content_hash: Sha256Digest,
    pub location: DocumentLocation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cells: Option<String>,
    /// Where the content is now. Present only with `moved`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved_to: Option<PublishedPlace>,
    /// How many files that the index lists with the content still have it, when
    /// several do.
    /// Present only with `missing`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copies: Option<u32>,
}

impl VerifyOutput {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.cause.is_some() == (self.outcome == ReferenceOutcome::Unchecked),
            "a cause belongs to an unchecked reference"
        );
        ensure!(
            self.moved_to.is_some() == (self.outcome == ReferenceOutcome::Moved),
            "a new place belongs to a moved file"
        );
        ensure!(
            self.copies
                .is_none_or(|copies| copies > 1 && self.outcome == ReferenceOutcome::Missing),
            "a number of copies belongs to a missing file"
        );
        let named = EvidenceReference::parse(&self.reference)?;
        ensure!(
            named.at == self.cited.at
                && named.content_hash == self.content_hash
                && named.location == self.location
                && named.cells == self.cells,
            "a verification describes another reference"
        );
        Ok(())
    }
}

fn check(body: &[u8]) -> [u8; CHECK] {
    let digest = framed_digest(b"airk/evidence-reference/1", &[body]);
    let mut found = [0; CHECK];
    found.copy_from_slice(&digest.as_bytes()[..CHECK]);
    found
}

fn numbers(bytes: &mut Vec<u8>, tag: u8, values: &[usize]) {
    bytes.push(tag);
    for value in values {
        push(bytes, *value);
    }
}

fn push(bytes: &mut Vec<u8>, value: usize) {
    let mut value = value as u64;
    while value >= 0x80 {
        bytes.push((value & 0x7f) as u8 | 0x80);
        value >>= 7;
    }
    bytes.push(value as u8);
}

fn text(bytes: &mut Vec<u8>, value: &str) {
    push(bytes, value.len());
    bytes.extend(value.as_bytes());
}

fn array<const N: usize>(left: &mut &[u8]) -> Result<[u8; N]> {
    let (found, rest) = left
        .split_first_chunk::<N>()
        .context("a reference is cut")?;
    *left = rest;
    Ok(*found)
}

fn number(left: &mut &[u8]) -> Result<usize> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = array::<1>(left)?[0];
        let part = u64::from(byte & 0x7f);
        ensure!(part.leading_zeros() >= shift, "a number is too large");
        value |= part << shift;
        if byte & 0x80 == 0 {
            return Ok(usize::try_from(value)?);
        }
    }
    anyhow::bail!("a number is too long")
}

fn read_text(left: &mut &[u8]) -> Result<String> {
    let length = number(left)?;
    let (found, rest) = left
        .split_at_checked(length)
        .context("a reference is cut")?;
    *left = rest;
    Ok(std::str::from_utf8(found)?.to_owned())
}

fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let mut word = [0u8; 3];
        word[..group.len()].copy_from_slice(group);
        let bits = u32::from_be_bytes([0, word[0], word[1], word[2]]);
        for place in 0..=group.len() {
            let index = (bits >> (18 - 6 * place)) & 0x3f;
            out.push(char::from(ALPHABET[index as usize]));
        }
    }
    out
}

/// Any trailing bits that no byte uses are dropped here; the comparison with
/// the one spelling refuses a token that sets them.
fn decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3 + 2);
    let (mut bits, mut held) = (0u32, 0u32);
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
            bits &= (1 << held) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests;
