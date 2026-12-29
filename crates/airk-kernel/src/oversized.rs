// SPDX-License-Identifier: Apache-2.0
//! What to leave out after a scan failed because the index was over a size
//! limit (Decision 194). It runs in the failed job, so it stops for a pause, a
//! cancellation and the end of the service, and it advances the watchdog of the
//! job only while it gets on. It changes nothing. The service makes the change
//! with this result, if the index is still the measured one.
use crate::Kernel;
use airk_core::{
    Artifact,
    generated_files::{
        GeneratedFilesChoices, GeneratedFilesDefault, GeneratedFilesState, JudgedFiles,
    },
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, IndexId, MAX_ATOMS, SourceRootId},
    service_configuration::exclusions_for_size_fit,
    size_exclusions::{
        AllowedSize, ChosenFolder, FolderCount, FolderTree, IndexedSize, MAX_OVERSIZED_FOLDERS,
        OversizedFolder, Room, SizeChoice, SizeExclusion, SizeLimit, choose,
    },
    source_policy::{POLICY_SCHEMA, SourcePolicy, SourceRoot},
};
use airk_ingest::{
    ExtractionExecution, ScanLimits,
    folder_size::{self, Measured, SizeRequest, SizeRoot, measure},
    generated_files::SourceRules,
};
use anyhow::{Context, Result};
use std::{
    cell::Cell,
    collections::BTreeMap,
    path::PathBuf,
    time::{Duration, Instant},
};

/// The job itself ends a measurement that hangs or is not wanted any more.
const NO_DEADLINE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// The limit on the size of an index that a failed job names.
pub fn exceeded_limit(code: &str) -> Option<SizeLimit> {
    [
        ("extracted_byte_limit_exceeded", SizeLimit::ExtractedBytes),
        ("source_byte_limit_exceeded", SizeLimit::SourceBytes),
        ("source_file_limit_exceeded", SizeLimit::Files),
    ]
    .into_iter()
    .find_map(|(cause, limit)| code.ends_with(cause).then_some(limit))
}

/// Without these files and folders the index is within its limits again.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SizeAdjustment {
    /// Leave out generated files from now on, which was only suggested so far.
    pub generated_files: bool,
    pub folders: Vec<OversizedFolder>,
}

impl SizeAdjustment {
    pub fn is_empty(&self) -> bool {
        !self.generated_files && self.folders.is_empty()
    }
}

/// The generated files that a measurement left out.
#[derive(Default)]
struct Generated {
    files: u64,
    source_bytes: u64,
}

impl Generated {
    /// Another encoding of a text needs up to so many bytes in UTF-8 for one of
    /// its own.
    const MOST_TEXT_PER_BYTE: u64 = 3;

    fn of<'a>(judged: impl Iterator<Item = &'a JudgedFiles>) -> Self {
        judged.fold(Self::default(), |sum, judged| Self {
            files: sum.files.saturating_add(judged.files),
            source_bytes: sum.source_bytes.saturating_add(judged.source_bytes),
        })
    }

    /// The most that these files can add to an index.
    fn most(&self) -> IndexedSize {
        IndexedSize {
            source_bytes: self.source_bytes,
            files: self.files,
            extracted_bytes: Some(self.source_bytes.saturating_mul(Self::MOST_TEXT_PER_BYTE)),
        }
    }
}

impl Kernel {
    /// What to leave out after a scan failed because of `exceeded`: generated
    /// files, if this index only suggested that, and the folders that are still
    /// needed then. Empty if the folder fits by now as it is, if it could not be measured
    /// completely, or if leaving folders out does not help.
    pub fn folders_over_size_limits(&self, exceeded: SizeLimit) -> Result<SizeAdjustment> {
        let limits = self.scan_limits()?;
        let allowed = AllowedSize {
            source_bytes: limits.corpus_bytes as u64,
            // Later work refuses more files than this, whatever the limit is.
            files: limits.files.min(airk_ingest::MAX_FILES) as u64,
            extracted_bytes: limits.extracted_bytes as u64,
        };
        let present = self.source_policy_for_work()?;
        let mut rules = self.source_rules(present.as_deref())?;
        let suggested = rules.setting().state == GeneratedFilesState::Suggested;
        if suggested {
            rules.generated_files = Some(GeneratedFilesDefault::ON);
        }
        let measured = if exceeded == SizeLimit::ExtractedBytes {
            Some(self.extracted_sizes(limits, rules)?)
        } else {
            self.source_sizes(limits, allowed, rules)?
        };
        let Some((tree, judged)) = measured else {
            return Ok(SizeAdjustment::default());
        };
        let generated_files = suggested && judged.files > 0;
        let total = tree.total();
        // The folder can have shrunk since the scan failed. The index then keeps
        // everything that it still suggests to leave out.
        if generated_files && allowed.exceeded(&total.plus(judged.most())).is_empty() {
            return Ok(SizeAdjustment::default());
        }
        let folders = |chosen: &[ChosenFolder]| {
            let folder = |chosen: &ChosenFolder| OversizedFolder {
                source: chosen.folder.source.clone(),
                path: chosen.folder.path.clone(),
                size: SizeExclusion::of(chosen, &total, &allowed),
            };
            chosen.iter().map(folder).collect::<Vec<_>>()
        };
        let policy = match present {
            Some(policy) => policy.as_ref().clone(),
            None => self.policy_without_exclusions()?,
        };
        let choices = generated_files.then(GeneratedFilesChoices::turned_on);
        let storable = |chosen: &[ChosenFolder]| {
            exclusions_for_size_fit(&policy, &folders(chosen), choices.as_ref()).is_ok()
        };
        let room = Room {
            folders: MAX_OVERSIZED_FOLDERS.min(MAX_ATOMS - policy.denies.len()),
            storable: &storable,
        };
        let folders = match choose(&tree, &allowed, room, &crate::service_execution::checkpoint)? {
            SizeChoice::LeaveOut(chosen) => folders(&chosen),
            SizeChoice::Fits if !generated_files || storable(&[]) => vec![],
            SizeChoice::Fits | SizeChoice::NotEnough(_) => return Ok(SizeAdjustment::default()),
        };
        Ok(SizeAdjustment {
            generated_files,
            folders,
        })
    }

    /// Source bytes and files per folder without the generated files, and these.
    /// `None` if not everything was seen.
    fn source_sizes(
        &self,
        limits: ScanLimits,
        allowed: AllowedSize,
        source_rules: SourceRules<'_>,
    ) -> Result<Option<(FolderTree, Generated)>> {
        let mut roots = vec![SizeRoot {
            path: self.root.clone(),
            alias: None,
        }];
        for (alias, path) in self.configured_roots()? {
            roots.push(SizeRoot {
                path: PathBuf::from(path),
                alias: Some(alias),
            });
        }
        let seen = Cell::new(0);
        let sizes = measure(
            &SizeRequest {
                roots: &roots,
                data_dir: &self.data_root,
                source_rules,
                file_bytes: limits.file_bytes as u64,
                allowed,
                entries: limits.discovery_entries,
                deadline: Instant::now() + NO_DEADLINE,
            },
            &|now| {
                if seen.replace(now) != now {
                    crate::service_execution::progress_went_on();
                }
                crate::service_execution::checkpoint()
            },
        )?;
        let judged = Generated::of(sizes.generated_files.iter().flatten());
        Ok((sizes.measured == Measured::Decided).then_some((sizes.folders, judged)))
    }

    /// All three sizes per folder. The text of a file is known only once it is
    /// extracted, so this is a scan of the same files with the largest limits
    /// that there are. It extracts one file after the other and keeps only the
    /// sizes. For a file in use, the scan counts what the index still holds of
    /// it, and so does this.
    fn extracted_sizes(
        &self,
        limits: ScanLimits,
        source_rules: SourceRules<'_>,
    ) -> Result<(FolderTree, Generated)> {
        let roots = self.configured_roots()?;
        let owner = self.root_id();
        let aliases = std::iter::once("primary").chain(roots.keys().map(String::as_str));
        let sources = std::iter::once(&owner).chain(roots.values()).cloned();
        let positions = aliases.zip(0..).collect::<BTreeMap<_, _>>();
        let mut count = FolderCount::new(sources.collect(), true);
        let mut add = |artifact: &Artifact| -> Result<()> {
            let at = airk_store::roots::source_location(&owner, &roots, &artifact.path)?;
            let source = positions
                .get(at.alias.as_str())
                .context("file of an unknown source folder")?;
            let above = at.relative_path.split('/');
            let depth = above.clone().count() - 1;
            let folder = count.folder(*source, above.take(depth));
            let size = IndexedSize {
                source_bytes: artifact.bytes as u64,
                files: 1,
                extracted_bytes: Some(artifact.extracted_bytes() as u64),
            };
            count.add(folder, size, airk_ingest::kind_of_file(&at.relative_path));
            Ok(())
        };
        let (_, _, seen) = airk_ingest::with_discovery_progress(
            |_| crate::service_execution::progress_went_on(),
            || {
                airk_ingest::scan_payloads_with_execution_source_policy(
                    &self.root,
                    &self.data_root,
                    &self.empty_snapshot(),
                    &roots,
                    ScanLimits {
                        file_bytes: limits.file_bytes,
                        discovery_entries: limits.discovery_entries,
                        ..ScanLimits::maximum()
                    },
                    &self.rebuild_extraction_policy()?.policy,
                    true,
                    ExtractionExecution::default(),
                    None,
                    source_rules.clone(),
                    |_| Ok(None),
                    |_, artifact, _, _| {
                        crate::service_execution::progress_went_on();
                        crate::service_execution::checkpoint()?;
                        add(artifact)?;
                        Ok(Artifact {
                            chunks: vec![],
                            facts: vec![],
                            path: artifact.path.clone(),
                            content_hash: artifact.content_hash.clone(),
                            language: String::new(),
                            extraction_method: String::new(),
                            parse_status: String::new(),
                            bytes: artifact.bytes,
                            retained: None,
                        })
                    },
                )
            },
        )?;
        if seen.has_in_use() {
            let index = self.stored_scan_projection()?;
            for path in seen.in_use_paths.keys() {
                let folder = |owner, roots| -> Result<String> {
                    Ok(airk_store::roots::source_location(owner, roots, path)?.root)
                };
                if let Some(held) = index.artifacts.get(path)
                    && folder(&index.root, &index.roots)? == folder(&owner, &roots)?
                {
                    add(held)?;
                }
            }
        }
        let examined = seen.examined.values();
        let judged = Generated::of(examined.filter_map(|source| source.generated_files.as_ref()));
        Ok((folder_size::finish(count, &source_rules), judged))
    }

    /// The policy of an index that excludes nothing, to see how many exclusions
    /// it can take. Its identities only have the length of the real ones.
    fn policy_without_exclusions(&self) -> Result<SourcePolicy> {
        let identity = |position: usize| {
            let mut id = [255; 16];
            id[..8].copy_from_slice(&(position as u64).to_be_bytes());
            Incarnation::from_bytes(id)
        };
        let mut roots = vec![SourceRoot {
            id: SourceRootId::from_identity(identity(0)),
            canonical_path: self.root_id(),
            owner: true,
            aliases: vec![],
        }];
        for (alias, path) in self.configured_roots()? {
            match roots.iter_mut().find(|root| root.canonical_path == path) {
                Some(root) => root.aliases.push(alias),
                None => roots.push(SourceRoot {
                    id: SourceRootId::from_identity(identity(roots.len())),
                    canonical_path: path,
                    owner: false,
                    aliases: vec![alias],
                }),
            }
        }
        Ok(SourcePolicy {
            schema: POLICY_SCHEMA.into(),
            index_id: IndexId::from_identity(identity(0)),
            owner_binding: Sha256Digest::from_bytes([255; 32]),
            namespace: "collections-1.4".into(),
            collection: self.collection.clone(),
            epoch: CatalogRevision::INITIAL,
            roots,
            positive_includes: None,
            denies: vec![],
            generated_files: None,
        })
    }
}

#[cfg(test)]
mod tests;
