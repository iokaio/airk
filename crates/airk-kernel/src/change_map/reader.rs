// SPDX-License-Identifier: Apache-2.0
//! One resolved selection as the map rules read it, over the answers of the
//! folders' workers.
//!
//! The rules ask for a lookup when they need it. Until every folder answered
//! it, the rules see a cut, and [`Mapping::step`] returns the lookups that are
//! still open, for the service to send in one batch per folder. The rules are
//! pure, so running them again over more evidence repeats every earlier
//! decision. The last run has every answer it asked for, or is told to ask no
//! more, and then each open lookup stays a disclosed cut.
use super::rules::{MapAnswer, Ownership, SelectionEvidence, map_change};
use airk_core::{
    agent_assist::FileRole,
    change_map::{
        ChangeMapRequest,
        member::{
            Binding, CitedFile, ComponentOwner, DefinitionSite, Definitions, Found, MAX_LOOKUPS,
            MapEvidence, MapLookup, MemberRenamedImport, PathMatch, PlacesOutside, Reference,
            UseKind, batches,
        },
    },
    evidence_report::EvidenceCitation,
    identity::RevisionToken,
    index_catalog::IndexId,
    location_selection::Location,
    scoped_reads::MemberSelection,
};
use anyhow::{Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

/// One batch of the lookups that a folder's worker has to answer next. A folder
/// has several when one request does not hold them all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub index_id: IndexId,
    pub lookups: Vec<MapLookup>,
}

/// One folder of the selection.
struct Folder {
    index_id: IndexId,
    selection: MemberSelection,
    /// Encoded questions that one request to its worker holds.
    room: usize,
    state: State,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    /// It was not asked yet.
    New,
    /// It answers from this publication.
    Reads(RevisionToken),
    /// It gave no answer, so it has no evidence in this read.
    Unread,
}

/// One map in progress.
pub struct Mapping<'a> {
    request: &'a ChangeMapRequest,
    /// In index order, which is the first key of every evidence order.
    folders: Vec<Folder>,
    /// A selected location of another folder could not be proved, so that
    /// folder is not in `folders` and nobody knows what it holds.
    unproved: bool,
    /// Each answer under its folder and its question as written.
    known: BTreeMap<(IndexId, String), MapEvidence>,
}

impl<'a> Mapping<'a> {
    /// Each folder comes with the bytes that one request to its worker has for
    /// questions beside its selection.
    pub fn new(
        request: &'a ChangeMapRequest,
        folders: impl IntoIterator<Item = (MemberSelection, usize)>,
    ) -> Self {
        let mut folders: Vec<Folder> = folders
            .into_iter()
            .map(|(selection, room)| Folder {
                index_id: selection.index_id,
                selection,
                room,
                state: State::New,
            })
            .collect();
        folders.sort_by_key(|folder| folder.index_id);
        Self {
            request,
            folders,
            unproved: false,
            known: BTreeMap::new(),
        }
    }

    /// Run the rules over what is known. `Err` holds what they need first.
    /// With `last`, nothing more can be asked and the open lookups are cuts.
    pub fn step(&self, last: bool) -> Result<std::result::Result<MapAnswer, Vec<Asked>>> {
        let mut view = View {
            mapping: self,
            open: BTreeMap::new(),
        };
        let answer = map_change(self.request, &mut view)?;
        let mut open = Vec::new();
        for (index_id, lookups) in view.open {
            let room = self.room(index_id);
            // A question without room was never opened.
            let (sent, _) = batches(lookups.into_values().collect(), MAX_LOOKUPS, room)?;
            open.extend(sent.into_iter().map(|lookups| Asked { index_id, lookups }));
        }
        Ok(if open.is_empty() || last {
            Ok(answer)
        } else {
            Err(open)
        })
    }

    /// Take one folder's answers to `asked`. All of its answers come from one
    /// publication; the caller refuses the read before it sends another one.
    pub fn answered(
        &mut self,
        asked: Asked,
        revision: RevisionToken,
        evidence: Vec<MapEvidence>,
    ) -> Result<()> {
        ensure!(
            evidence.len() == asked.lookups.len(),
            "a folder left a lookup unanswered"
        );
        let folder = self
            .folders
            .iter_mut()
            .find(|folder| folder.index_id == asked.index_id)
            .ok_or_else(|| anyhow::anyhow!("a folder outside the selection answered"))?;
        ensure!(
            matches!(folder.state, State::New) || folder.state == State::Reads(revision),
            "a folder answered from two publications"
        );
        folder.state = State::Reads(revision);
        for (lookup, evidence) in asked.lookups.iter().zip(evidence) {
            ensure!(agrees(lookup, &evidence), "an answer of another kind");
            self.known.insert((asked.index_id, key(lookup)?), evidence);
        }
        Ok(())
    }

    fn room(&self, index_id: IndexId) -> usize {
        (self.folders.iter())
            .find(|folder| folder.index_id == index_id)
            .map_or(0, |folder| folder.room)
    }

    /// The selection holds more than the folders of this map: a location that
    /// nobody could prove. Nothing is then unique, exact or continued.
    pub fn unproved(&mut self) {
        self.unproved = true;
    }

    /// The folder gave no answer. It is not asked again in this read.
    pub fn unread(&mut self, index_id: IndexId) {
        for folder in &mut self.folders {
            if folder.index_id == index_id {
                folder.state = State::Unread;
            }
        }
    }
}

fn key(lookup: &MapLookup) -> Result<String> {
    Ok(serde_json::to_string(lookup)?)
}

fn agrees(lookup: &MapLookup, evidence: &MapEvidence) -> bool {
    matches!(
        (lookup, evidence),
        (MapLookup::Definitions { .. }, MapEvidence::Definitions(_))
            | (MapLookup::Path { .. }, MapEvidence::Path(_))
            | (MapLookup::References { .. }, MapEvidence::References { .. })
            | (MapLookup::Calls { .. }, MapEvidence::Calls(_))
            | (MapLookup::Component { .. }, MapEvidence::Component(_))
    )
}

struct View<'a> {
    mapping: &'a Mapping<'a>,
    open: BTreeMap<IndexId, BTreeMap<String, MapLookup>>,
}

impl<'a> View<'a> {
    /// The answers of `folders` in index order. `None` stands for one that is
    /// still open. A folder that gave no evidence is left out, which
    /// [`SelectionEvidence::unread`] discloses for the whole map.
    fn ask(
        &mut self,
        folders: impl Fn(IndexId) -> bool,
        lookup: &MapLookup,
    ) -> Result<Vec<Option<&'a MapEvidence>>> {
        Ok(self
            .ask_indexed(folders, lookup)?
            .into_iter()
            .map(|(_, answer)| answer)
            .collect())
    }

    fn ask_indexed(
        &mut self,
        folders: impl Fn(IndexId) -> bool,
        lookup: &MapLookup,
    ) -> Result<Vec<(IndexId, Option<&'a MapEvidence>)>> {
        let written = key(lookup)?;
        let mapping = self.mapping;
        let mut answers = Vec::new();
        for folder in &mapping.folders {
            if !folders(folder.index_id) || folder.state == State::Unread {
                continue;
            }
            let known = mapping.known.get(&(folder.index_id, written.clone()));
            // No request holds a longer question, so it stays a cut.
            if known.is_none() && written.len() < folder.room {
                self.open
                    .entry(folder.index_id)
                    .or_default()
                    .insert(written.clone(), lookup.clone());
            }
            answers.push((folder.index_id, known));
        }
        Ok(answers)
    }

    /// Whether no definition of the selection has the name, as every folder
    /// says completely.
    fn undefined(&mut self, written: &str) -> Result<bool> {
        if self.unread() {
            return Ok(false);
        }
        let found = self.definitions(
            written,
            airk_core::change_map::member::DEFINITIONS_LOOKED_UP,
        )?;
        Ok(found.complete && found.inside.is_empty() && found.outside != PlacesOutside::One)
    }
}

/// Definitions that the index holds come before declarations that only the
/// source shows, and those in source code before those in tests or examples.
fn preferred(mut sites: Vec<DefinitionSite>) -> Vec<DefinitionSite> {
    if sites.iter().any(|site| !site.declared) {
        sites.retain(|site| !site.declared);
    } else if sites.iter().any(|site| site.file_role == FileRole::Source) {
        sites.retain(|site| site.file_role == FileRole::Source);
    }
    sites
}

fn merged<T: Clone>(answers: Vec<Option<&Found<T>>>, max: usize) -> Found<T> {
    let mut found = Found {
        items: Vec::new(),
        complete: true,
    };
    for answer in answers {
        match answer {
            Some(part) => {
                found.complete &= part.complete;
                found.items.extend(part.items.iter().cloned());
            }
            None => found.complete = false,
        }
    }
    if found.items.len() > max {
        found.items.truncate(max);
        found.complete = false;
    }
    found
}

impl SelectionEvidence for View<'_> {
    fn admits(&self, citation: &EvidenceCitation) -> bool {
        self.mapping.folders.iter().any(|folder| {
            folder.index_id == citation.at.index_id
                && folder.state == State::Reads(citation.revision)
                && folder.selection.covers(&citation.at)
        })
    }

    fn admits_location(&self, at: &Location) -> bool {
        self.mapping.folders.iter().any(|folder| {
            folder.index_id == at.index_id
                && matches!(folder.state, State::Reads(_))
                && folder.selection.covers(at)
        })
    }

    fn definitions(&mut self, written: &str, max: usize) -> Result<Definitions> {
        let lookup = MapLookup::Definitions {
            written: written.to_owned(),
            max: u32::try_from(max)?,
        };
        // Definitions of the name itself come before those whose modules only a
        // path agrees with.
        let (mut inside, mut below) = (Vec::new(), Vec::new());
        let (mut complete, mut outside) = (true, PlacesOutside::None);
        for answer in self.ask(|_| true, &lookup)? {
            match answer {
                Some(MapEvidence::Definitions(part)) => {
                    complete &= part.complete;
                    outside = outside.and(part.outside);
                    if part.proven { &mut inside } else { &mut below }
                        .extend(part.inside.iter().cloned());
                }
                _ => complete = false,
            }
        }
        let proven = !inside.is_empty() || below.is_empty();
        let mut inside = preferred(if proven { inside } else { below });
        if inside.len() > max {
            // One more than any use needs already proves that there are too many.
            inside.truncate(max);
        }
        Ok(Definitions {
            // A folder that did not say everything may hold another place.
            outside: if complete && inside.is_empty() {
                outside
            } else {
                PlacesOutside::Unproven
            },
            inside,
            proven,
            complete,
        })
    }

    fn path(&mut self, path: &str, line: Option<usize>, max: usize) -> Result<PathMatch> {
        enum OnePath {
            Found(Found<DefinitionSite>),
            LineOutOfRange { path: String, total_lines: u64 },
        }
        let lookup = MapLookup::Path {
            path: path.to_owned(),
            line,
            max: u32::try_from(max)?,
        };
        let mut matched: Option<OnePath> = None;
        let (mut cut, mut outside) = (false, 0);
        for answer in self.ask(|_| true, &lookup)? {
            match answer {
                Some(MapEvidence::Path(PathMatch::Absent)) => {}
                Some(MapEvidence::Path(PathMatch::Outside)) => outside += 1,
                Some(MapEvidence::Path(PathMatch::OutsideTwice)) => outside += 2,
                Some(MapEvidence::Path(PathMatch::Copies)) => return Ok(PathMatch::Copies),
                Some(MapEvidence::Path(PathMatch::Found(part))) => {
                    if matched.replace(OnePath::Found(part.clone())).is_some() {
                        return Ok(PathMatch::Copies);
                    }
                }
                Some(MapEvidence::Path(PathMatch::LineOutOfRange { path, total_lines })) => {
                    if matched
                        .replace(OnePath::LineOutOfRange {
                            path: path.clone(),
                            total_lines: *total_lines,
                        })
                        .is_some()
                    {
                        return Ok(PathMatch::Copies);
                    }
                }
                // Still open, or cut: this folder may hold a copy.
                _ => cut = true,
            }
        }
        Ok(match matched {
            _ if cut => PathMatch::Cut,
            Some(OnePath::Found(found)) => PathMatch::Found(found),
            Some(OnePath::LineOutOfRange { path, total_lines }) => {
                PathMatch::LineOutOfRange { path, total_lines }
            }
            None if outside == 1 => PathMatch::Outside,
            None => PathMatch::Absent,
        })
    }

    fn references_to(
        &mut self,
        target: &DefinitionSite,
        max: usize,
    ) -> Result<super::rules::FoundReferences> {
        let lookup = MapLookup::References {
            target: Box::new(target.clone()),
            max: u32::try_from(max)?,
        };
        let answers = self.ask_indexed(|_| true, &lookup)?;
        // The cells that the target's comment names bind only when one file
        // of the whole selection has the written path.
        let mut cited: BTreeSet<&CitedFile> = BTreeSet::new();
        let mut parts = Vec::new();
        let mut renamed_import_indexes = BTreeSet::new();
        let mut renamed_import_in_test = false;
        let mut renamed_import_site: Option<MemberRenamedImport> = None;
        for (index_id, answer) in answers {
            match answer {
                Some(MapEvidence::References {
                    found,
                    cited: files,
                    renamed_import,
                    renamed_import_in_test: in_test,
                    renamed_import_site: site,
                }) => {
                    cited.extend(files);
                    parts.push(Some(found));
                    if *renamed_import {
                        renamed_import_indexes.insert(index_id);
                    }
                    renamed_import_in_test |= *in_test;
                    if let Some(candidate) = site {
                        MemberRenamedImport::keep_earlier(
                            &mut renamed_import_site,
                            candidate.clone(),
                        );
                    }
                }
                _ => parts.push(None),
            }
        }
        let mut found = merged(parts, max);
        for reference in &mut found.items {
            if let Binding::CitedCells { file } = &reference.binding {
                let copies = cited.iter().filter(|cited| cited.file == *file).count();
                reference.binding = if copies == 1 && found.complete && !self.unread() {
                    Binding::Bound(Box::new(target.clone()))
                } else {
                    reference.link = None;
                    Binding::Unproven
                };
            }
        }
        Ok(super::rules::FoundReferences {
            found,
            renamed_import_indexes,
            renamed_import_in_test,
            renamed_import_site,
        })
    }

    fn calls_in(&mut self, definition: &DefinitionSite, max: usize) -> Result<Found<Reference>> {
        let lookup = MapLookup::Calls {
            definition: Box::new(definition.clone()),
            max: u32::try_from(max)?,
        };
        let owner = definition.citation.at.index_id;
        let parts = self
            .ask(|index_id| index_id == owner, &lookup)?
            .into_iter()
            .map(|answer| match answer {
                Some(MapEvidence::Calls(found)) => Some(found),
                _ => None,
            })
            .collect();
        let mut found = merged(parts, max);
        // A member of a value of unknown type is a call that nothing settles.
        // It stays one when no definition of the whole selection has its name,
        // so that no rule looks for candidates.
        for call in &mut found.items {
            if call.kind == UseKind::Call
                && matches!(call.binding, Binding::Member)
                && !self.undefined(&call.written)?
            {
                call.binding = Binding::Unproven;
            }
        }
        Ok(found)
    }

    fn same_component(&mut self, left: &Location, right: &Location) -> Result<Ownership> {
        let mut owners = [&ComponentOwner::Cut; 2];
        for (owner, at) in owners.iter_mut().zip([left, right]) {
            let lookup = MapLookup::Component { at: at.clone() };
            let answers = self.ask(|index_id| index_id == at.index_id, &lookup)?;
            if let Some(Some(MapEvidence::Component(found))) = answers.first() {
                *owner = found;
            }
        }
        Ok(match owners {
            [ComponentOwner::Cut, _] | [_, ComponentOwner::Cut] => Ownership::Cut,
            [
                ComponentOwner::Component(left),
                ComponentOwner::Component(right),
            ] => {
                if left == right {
                    Ownership::Same
                } else {
                    Ownership::Apart
                }
            }
            _ => Ownership::Unproven,
        })
    }

    fn unread(&self) -> bool {
        self.mapping.unproved
            || (self.mapping.folders.iter()).any(|folder| folder.state == State::Unread)
    }
}

#[cfg(test)]
mod tests;
