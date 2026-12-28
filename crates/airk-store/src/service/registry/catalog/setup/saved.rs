// SPDX-License-Identifier: Apache-2.0
//! The saved row of a setup. While the setup is unfinished, the row also says which
//! folders its exclusions named in the review (Decision 210). Those are private:
//! no receipt, reply, digest or log has them, and the finished setup keeps them
//! with its exclusions instead.
use super::super::remembered::AtPath;
use super::*;
use airk_core::{
    index_catalog::DenyId,
    remembered_folders::{FolderPlace, follows},
};

/// What the review of a setup saw at the path of each exclusion that follows its
/// folder, in the order of the policy.
pub type Reviewed = Vec<(DenyId, AtPath)>;

/// The largest one names 64 folders, see `MAX_SETUP_EXCLUSIONS`.
pub(super) const MAX_REVIEWED_BYTES: usize = 24 * 1024;
/// A quote inside a JSON string is escaped, so this can only be the member.
const MEMBER: &[u8] = b",\"reviewed_folders\":";
const MAX_ROW_BYTES: usize = MAX_RECEIPT_BYTES + MEMBER.len() + MAX_REVIEWED_BYTES;
/// One byte more than the largest row, so that a larger one is noticed.
pub(super) const READ_BYTES: i64 = MAX_ROW_BYTES as i64 + 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in super::super) struct SavedSetup {
    pub(in super::super) receipt: IndexSetupReceipt,
    /// `None` if the row does not say it: nothing is excluded that follows its
    /// folder, or an older AIRK saved the row.
    pub(in super::super) reviewed: Option<Reviewed>,
}

impl SavedSetup {
    pub(super) fn new(receipt: IndexSetupReceipt, reviewed: Option<Reviewed>) -> Result<Self> {
        let saved = Self { receipt, reviewed };
        saved.validate()?;
        Ok(saved)
    }

    fn validate(&self) -> Result<()> {
        self.receipt.validate()?;
        let Some(reviewed) = &self.reviewed else {
            return Ok(());
        };
        ensure!(
            self.receipt.stage != SetupStage::Ready && self.receipt.request.moves.is_none(),
            "a finished setup keeps no review"
        );
        let expected = followed(&self.receipt)?;
        let exact = !expected.is_empty()
            && expected.len() == reviewed.len()
            && expected.iter().zip(reviewed).all(|(rule, (of, found))| {
                rule == of
                    && match found {
                        AtPath::Folder(folder) => {
                            folder.rule_id == *rule && folder.place == FolderPlace::AtPath
                        }
                        AtPath::NoCreationTime(_) | AtPath::NotThere => true,
                    }
            });
        ensure!(exact, "the saved review belongs to other exclusions");
        Ok(())
    }

    /// Without a review, these are the bytes of the receipt alone.
    pub(super) fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let mut bytes = serde_json::to_vec(&self.receipt)?;
        if let Some(reviewed) = &self.reviewed {
            encoded_size(reviewed, MAX_REVIEWED_BYTES)?;
            ensure!(bytes.pop() == Some(b'}'), "a receipt is an object");
            bytes.extend_from_slice(MEMBER);
            serde_json::to_writer(&mut bytes, reviewed)?;
            bytes.push(b'}');
        }
        Ok(bytes)
    }

    pub(in super::super) fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() <= MAX_ROW_BYTES,
            "index setup receipt exceeds bound"
        );
        let at = bytes.windows(MEMBER.len()).position(|part| part == MEMBER);
        let (receipt, reviewed) = match at {
            None => (serde_json::from_slice(within(bytes)?)?, None),
            Some(at) => {
                let own = bytes[at + MEMBER.len()..]
                    .strip_suffix(b"}")
                    .context("the saved review is cut off")?;
                ensure!(
                    own.len() <= MAX_REVIEWED_BYTES,
                    "saved review exceeds bound"
                );
                let receipt = [&bytes[..at], b"}"].concat();
                (
                    serde_json::from_slice(within(&receipt)?)?,
                    Some(serde_json::from_slice(own)?),
                )
            }
        };
        Self::new(receipt, reviewed)
    }
}

fn within(receipt: &[u8]) -> Result<&[u8]> {
    ensure!(
        receipt.len() <= MAX_RECEIPT_BYTES,
        "index setup receipt exceeds bound"
    );
    Ok(receipt)
}

/// The exclusions of a new index that follow their folder. An index that moves
/// takes along what it remembers, so its setup has none.
fn followed(receipt: &IndexSetupReceipt) -> Result<Vec<DenyId>> {
    if receipt.request.moves.is_some() {
        return Ok(Vec::new());
    }
    Ok(receipt.policy()?.map_or_else(Vec::new, |policy| {
        let denies = policy.denies.iter().filter(|rule| follows(rule));
        denies.map(|rule| rule.rule_id).collect()
    }))
}

#[cfg(test)]
mod tests;
