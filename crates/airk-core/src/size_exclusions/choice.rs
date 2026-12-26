// SPDX-License-Identifier: Apache-2.0
//! Which folders to leave out of an index that is over a size limit.
//!
//! The choice leaves out as little as possible, in few folders that a person
//! recognizes. It compares, at every level: one folder; all folders of one name
//! below the subfolders of one folder; and the largest subfolders of one
//! folder. Only whole numbers are compared and every tie is settled, so equal
//! sizes always give the same choice.
use super::{AllowedSize, ChosenFolder, IndexedSize, SizeChoice, SizeLimit, tree::FolderTree};
use anyhow::Result;
use std::collections::HashMap;

/// The rest should fill at most this part of a limit that is exceeded, so that
/// the next few files do not exceed it again.
const ROOM_PERCENT: u128 = 95;
/// That room may cost at most this part of a limit in addition. Otherwise a
/// small choice would turn into a large one.
const ROOM_COST_PERCENT: u128 = 15;
/// Several folders without a common name count as more than they hold, in
/// percent, because a person has to look at each of them.
const UNNAMED_WEIGHT: u128 = 150;
/// A folder counts this many times if at least half of its files are source
/// code or documents, because that is most likely what the index is for.
const WORTH_WEIGHT: u128 = 3;
/// Folders of one name are one choice from this number on. Two can be chance.
const FAMILY: usize = 3;
/// More of the largest subfolders than this are not recognizable any more.
const LARGEST: usize = 16;
/// If no single choice is enough, the largest folder goes. A subfolder stands
/// for it if it holds at least this part of it.
const HEAVY_PERCENT: u128 = 90;
/// Parts of a limit are counted in these units.
const UNIT: u128 = 1 << 40;
/// How many folders are looked at between two checkpoints.
const TURN: usize = 4096;

/// What exclusions can still be stored for the index.
#[derive(Clone, Copy)]
pub struct Room<'a> {
    pub folders: usize,
    /// Whether these exclusions fit into the stored record.
    pub storable: &'a dyn Fn(&[ChosenFolder]) -> bool,
}

/// Choose the folders to leave out of the index. `checkpoint` ends the choice
/// with its error.
pub fn choose(
    tree: &FolderTree,
    allowed: &AllowedSize,
    room: Room<'_>,
    checkpoint: &dyn Fn() -> Result<()>,
) -> Result<SizeChoice> {
    let exceeded = allowed.exceeded(&tree.total);
    let Some(first) = exceeded.first().copied() else {
        return Ok(SizeChoice::Fits);
    };
    let search = Search {
        tree,
        allowed,
        exceeded,
        room,
        checkpoint,
        open: tree.open(),
        families: families(tree),
        children: children(tree),
        order: tree.order(),
        cost: vec![],
    };
    let search = Search {
        cost: (0..tree.nodes.len())
            .map(|at| search.cost_of(id(at)))
            .collect(),
        ..search
    };
    let Some(tight) = search.choice(100)? else {
        return Ok(SizeChoice::NotEnough(first));
    };
    let roomy = match search.choice(ROOM_PERCENT)? {
        Some(roomy) if search.is_worth_the_room(&roomy, &tight)? => Some(roomy),
        _ => None,
    };
    Ok(SizeChoice::LeaveOut(
        search.chosen(&roomy.unwrap_or(tight).folders()),
    ))
}

fn id(at: usize) -> u32 {
    // A walk ends long before this many folders.
    u32::try_from(at).unwrap_or(u32::MAX)
}

/// How much a choice counts, in percent.
fn weight(named: bool) -> u128 {
    if named { 100 } else { UNNAMED_WEIGHT }
}

/// Folders of one name below the subfolders of one folder, by source folder.
fn families(tree: &FolderTree) -> Vec<Vec<u32>> {
    let mut families = HashMap::<(u32, Option<u32>, &str), Vec<u32>>::new();
    for (at, node) in tree.nodes.iter().enumerate() {
        if let Some(parent) = node.parent {
            let above = tree.nodes[parent as usize].parent;
            families
                .entry((node.source, above, &node.name))
                .or_default()
                .push(id(at));
        }
    }
    families
        .into_values()
        .filter(|family| family.len() >= FAMILY)
        .collect()
}

/// The subfolders of every folder, by source folder.
fn children(tree: &FolderTree) -> HashMap<(u32, Option<u32>), Vec<u32>> {
    let mut children = HashMap::<_, Vec<u32>>::new();
    for (at, node) in tree.nodes.iter().enumerate() {
        children
            .entry((node.source, node.parent))
            .or_default()
            .push(id(at));
    }
    children
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// One folder, or all folders of one name.
    Named,
    /// The largest subfolders of one folder.
    Largest,
}

/// Choices that go together. All of them are needed.
struct Choice {
    parts: Vec<(Kind, Vec<u32>)>,
}

impl Choice {
    fn folders(&self) -> Vec<u32> {
        self.parts
            .iter()
            .flat_map(|(_, folders)| folders.iter().copied())
            .collect()
    }
}

/// The order in which choices are compared: the cost, then fewer folders, then
/// higher ones, then the first by source folder and path.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    cost: u128,
    folders: usize,
    depth: u32,
    places: Vec<u32>,
}

struct Search<'a> {
    tree: &'a FolderTree,
    allowed: &'a AllowedSize,
    exceeded: Vec<SizeLimit>,
    room: Room<'a>,
    checkpoint: &'a dyn Fn() -> Result<()>,
    /// Folders that may be left out.
    open: Vec<bool>,
    families: Vec<Vec<u32>>,
    children: HashMap<(u32, Option<u32>), Vec<u32>>,
    /// The position of each folder by source folder and path.
    order: Vec<u32>,
    /// How much content goes with each folder, against all limits.
    cost: Vec<u128>,
}

impl Search<'_> {
    /// `size` as parts of `limits`, in units.
    fn parts(&self, size: &IndexedSize, limits: &[SizeLimit]) -> u128 {
        limits
            .iter()
            .filter_map(|limit| Some((size.of(*limit)?, self.allowed.of(*limit).max(1))))
            .map(|(size, allowed)| u128::from(size) * UNIT / u128::from(allowed))
            .sum()
    }

    fn size(&self, folder: u32) -> &IndexedSize {
        &self.tree.nodes[folder as usize].size
    }

    /// At least half of the files are source code or documents.
    fn is_worthy(&self, folder: u32) -> bool {
        let node = &self.tree.nodes[folder as usize];
        node.worth > 0 && node.worth.saturating_mul(2) >= node.size.files
    }

    fn cost_of(&self, folder: u32) -> u128 {
        let weight = if self.is_worthy(folder) {
            WORTH_WEIGHT
        } else {
            1
        };
        self.parts(self.size(folder), &SizeLimit::ALL) * weight
    }

    fn cost(&self, folders: &[u32]) -> u128 {
        folders
            .iter()
            .map(|folder| self.cost[*folder as usize])
            .sum()
    }

    fn rank(&self, cost: u128, folders: &[u32]) -> Rank {
        let mut places: Vec<_> = folders.iter().map(|at| self.order[*at as usize]).collect();
        places.sort_unstable();
        Rank {
            cost,
            folders: folders.len(),
            depth: folders
                .iter()
                .map(|at| self.tree.nodes[*at as usize].depth)
                .max()
                .unwrap_or(0),
            places,
        }
    }

    /// Whether as many of the largest free folders as may still go could be
    /// enough. If not, no choice is.
    fn is_possible(&self, gone: &Gone, percent: u128) -> bool {
        let rest = self.tree.total.minus(gone.size);
        let room = (self.room.folders - gone.folders.len()) as u128;
        self.still(gone, percent).into_iter().all(|limit| {
            let of = |size: &IndexedSize| u128::from(size.of(limit).unwrap_or(0));
            let most = self
                .tree
                .nodes
                .iter()
                .enumerate()
                .filter(|(at, _)| self.open[*at] && !gone.blocked[*at])
                .map(|(_, node)| of(&node.size))
                .max()
                .unwrap_or(0);
            let allowed = u128::from(self.allowed.of(limit)) * percent / 100;
            most * room >= of(&rest).saturating_sub(allowed)
        })
    }

    /// The limits that are still exceeded without what is gone.
    fn still(&self, gone: &Gone, percent: u128) -> Vec<SizeLimit> {
        let rest = self.tree.total.minus(gone.size);
        let mut still = self.exceeded.clone();
        still.retain(|limit| !self.within(&rest, *limit, percent));
        still
    }

    fn within(&self, rest: &IndexedSize, limit: SizeLimit, percent: u128) -> bool {
        // A limit that is not exceeded needs no room.
        let percent = if self.exceeded.contains(&limit) {
            percent
        } else {
            100
        };
        rest.of(limit).is_none_or(|rest| {
            u128::from(rest) * 100 <= u128::from(self.allowed.of(limit)) * percent
        })
    }

    /// What is left, and how much of its source code goes.
    fn rest(&self, gone: &Gone, folders: &[u32]) -> (IndexedSize, u64) {
        let (size, code) = folders
            .iter()
            .fold((gone.size, gone.code), |(size, code), at| {
                let node = &self.tree.nodes[*at as usize];
                (size.plus(node.size), code + node.code)
            });
        (self.tree.total.minus(size), code)
    }

    /// Whether the index still holds something, and source code if it has some.
    /// A choice without this is never compared with the others.
    fn keeps_enough(&self, gone: &Gone, folders: &[u32]) -> bool {
        let (rest, code) = self.rest(gone, folders);
        rest.files > 0 && (self.tree.code == 0 || code < self.tree.code)
    }

    fn enough(&self, gone: &Gone, folders: &[u32], percent: u128) -> bool {
        let (rest, _) = self.rest(gone, folders);
        SizeLimit::ALL
            .into_iter()
            .all(|limit| self.within(&rest, limit, percent))
            && self.keeps_enough(gone, folders)
    }

    /// The folders with the limit that each was chosen for: the exceeded one of
    /// which it fills the largest part.
    fn chosen(&self, folders: &[u32]) -> Vec<ChosenFolder> {
        folders
            .iter()
            .map(|folder| ChosenFolder {
                limit: self
                    .exceeded
                    .iter()
                    .copied()
                    .rev()
                    .max_by_key(|limit| self.parts(self.size(*folder), &[*limit]))
                    .unwrap_or(self.exceeded[0]),
                folder: self.tree.named(*folder),
            })
            .collect()
    }

    /// The cheapest choice. Whole folders help most, so they are the last try.
    fn choice(&self, percent: u128) -> Result<Option<Choice>> {
        match self.repeated(percent, true)? {
            Some(choice) => Ok(Some(choice)),
            None => self.repeated(percent, false),
        }
    }

    /// Compare a single choice that is enough with one, two or more large
    /// folders and a single choice for the rest. What is not needed is taken
    /// back.
    fn repeated(&self, percent: u128, down: bool) -> Result<Option<Choice>> {
        let mut gone = Gone::new(self.tree);
        let mut best: Option<(Rank, Choice)> = None;
        while gone.folders.len() < self.room.folders && self.is_possible(&gone, percent) {
            if let Some(choice) = self.completed(&gone, percent)? {
                let named = matches!(&choice.parts[..], [(Kind::Named, _)]);
                let folders = choice.folders();
                let rank = self.rank(self.cost(&folders) * weight(named), &folders);
                if best.as_ref().is_none_or(|(least, _)| rank < *least) {
                    best = Some((rank, choice));
                }
            }
            let Some(large) = self.large(&gone, percent, down)? else {
                break;
            };
            gone.take(self.tree, large);
            let spent = self.cost(&gone.folders) * weight(false);
            if best.as_ref().is_some_and(|(least, _)| spent >= least.cost) {
                break;
            }
        }
        Ok(best.map(|(_, choice)| choice))
    }

    /// What is gone, with the single choice that is enough for the rest. Each
    /// folder without which this is still enough stays, the most costly first.
    fn completed(&self, gone: &Gone, percent: u128) -> Result<Option<Choice>> {
        let Some((mut kind, mut last)) = self.single(gone, percent, None)? else {
            return Ok(None);
        };
        let mut needed = gone.folders.clone();
        let mut order = gone.folders.clone();
        order.sort_by_key(|folder| std::cmp::Reverse(self.cost(&[*folder])));
        for folder in order {
            let mut fewer = needed.clone();
            fewer.retain(|other| *other != folder);
            let all = [&fewer[..], &last[..]].concat();
            if self.enough(&Gone::new(self.tree), &all, percent) {
                needed = fewer;
            }
        }
        if needed.len() < gone.folders.len() {
            // A folder that stays can belong to the single choice.
            let mut fewer = Gone::new(self.tree);
            for folder in &needed {
                fewer.take(self.tree, *folder);
            }
            let Some(again) = self.single(&fewer, percent, None)? else {
                return Ok(None);
            };
            (kind, last) = again;
        }
        let mut parts = needed
            .into_iter()
            .map(|folder| (Kind::Named, vec![folder]))
            .collect::<Vec<_>>();
        parts.push((kind, last));
        Ok(Some(Choice { parts }))
    }

    /// The folder that helps most with the limits that are still exceeded. Going
    /// down, a subfolder stands for it if it holds nearly all of it.
    fn large(&self, gone: &Gone, percent: u128, down: bool) -> Result<Option<u32>> {
        let still = self.still(gone, percent);
        let mut free = Vec::with_capacity(self.tree.nodes.len());
        let mut top: Option<u32> = None;
        for (at, node) in self.tree.nodes.iter().enumerate() {
            self.turn(at)?;
            let folder = id(at);
            let own = self.open[at] && !gone.blocked[at] && self.keeps_enough(gone, &[folder]);
            free.push(own);
            // The highest folder that may go. What holds it may not.
            if own
                && node.parent.is_none_or(|parent| !free[parent as usize])
                && self.parts(&node.size, &still) > 0
                && top.is_none_or(|top| self.first(folder, top, &still).is_lt())
            {
                top = Some(folder);
            }
        }
        while down
            && let Some(large) = top
            && let Some(folders) = self
                .children
                .get(&(self.tree.nodes[large as usize].source, Some(large)))
            && let Some(child) = folders
                .iter()
                .copied()
                .filter(|child| free[*child as usize])
                .min_by(|a, b| self.first(*a, *b, &still))
            && self.parts(self.size(child), &still) * 100
                >= self.parts(self.size(large), &still) * HEAVY_PERCENT
        {
            top = Some(child);
        }
        // Of folders that hold the same files, the highest one goes.
        while let Some(large) = top
            && let Some(above) = self.tree.nodes[large as usize].parent
            && free[above as usize]
            && self.size(above) == self.size(large)
        {
            top = Some(above);
        }
        Ok(top)
    }

    /// The order in which folders go: those that are mostly source code or
    /// documents last, then the largest first, then by place.
    fn first(&self, a: u32, b: u32, still: &[SizeLimit]) -> std::cmp::Ordering {
        let size = |folder| self.parts(self.size(folder), still);
        self.is_worthy(a)
            .cmp(&self.is_worthy(b))
            .then_with(|| size(b).cmp(&size(a)))
            .then_with(|| self.order[a as usize].cmp(&self.order[b as usize]))
    }

    fn turn(&self, at: usize) -> Result<()> {
        if at.is_multiple_of(TURN) {
            (self.checkpoint)()?;
        }
        Ok(())
    }

    /// The cheapest single choice that is enough together with what is gone,
    /// from inside of the folder `within` if there is one.
    fn single(
        &self,
        gone: &Gone,
        percent: u128,
        within: Option<&[bool]>,
    ) -> Result<Option<(Kind, Vec<u32>)>> {
        let still = self.still(gone, percent);
        let free = |folder: &u32| {
            let at = *folder as usize;
            self.open[at] && !gone.blocked[at] && within.is_none_or(|within| within[at])
        };
        let helps = |folder: &u32| self.parts(self.size(*folder), &still) > 0;
        let room = self.room.folders - gone.folders.len();
        let mut best: Option<(Rank, Kind, Vec<u32>)> = None;
        let mut offer = |kind: Kind, folders: Vec<u32>| {
            let cost = self.cost(&folders) * weight(kind == Kind::Named);
            if best.as_ref().is_some_and(|(least, ..)| least.cost < cost) {
                return;
            }
            let rank = self.rank(cost, &folders);
            let all = [&gone.folders[..], &folders[..]].concat();
            if best.as_ref().is_none_or(|(least, ..)| rank < *least)
                && (self.room.storable)(&self.chosen(&all))
            {
                best = Some((rank, kind, folders));
            }
        };
        if room == 0 {
            return Ok(None);
        }
        for at in 0..self.tree.nodes.len() {
            self.turn(at)?;
            let folder = id(at);
            if free(&folder) && self.enough(gone, &[folder], percent) {
                offer(Kind::Named, vec![folder]);
            }
        }
        for (at, family) in self.families.iter().enumerate() {
            self.turn(at)?;
            let mut family = family
                .iter()
                .copied()
                .filter(|folder| free(folder) && helps(folder))
                .collect::<Vec<_>>();
            if (FAMILY..=room).contains(&family.len()) && self.enough(gone, &family, percent) {
                family.sort_by_key(|folder| self.order[*folder as usize]);
                offer(Kind::Named, family);
            }
        }
        for (at, folders) in self.children.values().enumerate() {
            self.turn(at)?;
            let mut largest = folders
                .iter()
                .copied()
                .filter(|folder| free(folder) && helps(folder))
                .collect::<Vec<_>>();
            let most = room.min(LARGEST);
            if largest.len() > most {
                largest.select_nth_unstable_by(most, |a, b| self.first(*a, *b, &still));
                largest.truncate(most);
            }
            largest.sort_by(|a, b| self.first(*a, *b, &still));
            let count =
                (2..=largest.len()).find(|count| self.enough(gone, &largest[..*count], percent));
            let Some(count) = count else { continue };
            largest.truncate(count);
            let mut order = largest.clone();
            order.sort_by_key(|folder| std::cmp::Reverse(self.cost(&[*folder])));
            for folder in order {
                let mut fewer = largest.clone();
                fewer.retain(|other| *other != folder);
                if !fewer.is_empty() && self.enough(gone, &fewer, percent) {
                    largest = fewer;
                }
            }
            offer(Kind::Largest, largest);
        }
        Ok(best.map(|(_, kind, folders)| (kind, folders)))
    }

    /// Whether to leave out `roomy` instead of `tight` to have room for new
    /// files. It may not cost much more, and it may hide neither source code nor
    /// documents that `tight` keeps. No folder in it may hold a deeper choice
    /// that is enough. More of the same largest subfolders are fine.
    fn is_worth_the_room(&self, roomy: &Choice, tight: &Choice) -> Result<bool> {
        let (folders, others) = (roomy.folders(), tight.folders());
        if self.cost(&folders) > self.cost(&others) + UNIT * ROOM_COST_PERCENT / 100
            || folders
                .iter()
                .any(|folder| self.is_worthy(*folder) && !others.contains(folder))
        {
            return Ok(false);
        }
        if let ([(Kind::Largest, roomy)], [(_, tight)]) = (&roomy.parts[..], &tight.parts[..]) {
            let parent = |folder: u32| {
                let node = &self.tree.nodes[folder as usize];
                (node.source, node.parent)
            };
            if tight.iter().all(|folder| roomy.contains(folder))
                && roomy
                    .iter()
                    .all(|folder| parent(*folder) == parent(tight[0]))
            {
                return Ok(true);
            }
        }
        for folder in &folders {
            let mut gone = Gone::new(self.tree);
            for other in folders.iter().filter(|other| *other != folder) {
                gone.take(self.tree, *other);
            }
            let mut inside = inside(self.tree, *folder);
            inside[*folder as usize] = false;
            if self.enough(&gone, &[], 100) || self.single(&gone, 100, Some(&inside))?.is_some() {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// The folder and everything in it.
fn inside(tree: &FolderTree, folder: u32) -> Vec<bool> {
    let mut inside = vec![false; tree.nodes.len()];
    inside[folder as usize] = true;
    for at in folder as usize + 1..tree.nodes.len() {
        inside[at] = tree.nodes[at]
            .parent
            .is_some_and(|parent| inside[parent as usize]);
    }
    inside
}

/// The folders that a repeated choice has left out so far.
struct Gone {
    folders: Vec<u32>,
    size: IndexedSize,
    code: u64,
    /// Those folders, what lies in them and what holds them.
    blocked: Vec<bool>,
}

impl Gone {
    fn new(tree: &FolderTree) -> Self {
        Self {
            folders: vec![],
            size: IndexedSize {
                extracted_bytes: tree.total.extracted_bytes.map(|_| 0),
                ..IndexedSize::default()
            },
            code: 0,
            blocked: vec![false; tree.nodes.len()],
        }
    }

    fn take(&mut self, tree: &FolderTree, folder: u32) {
        let node = &tree.nodes[folder as usize];
        self.folders.push(folder);
        self.size = self.size.plus(node.size);
        self.code += node.code;
        for (blocked, inside) in self.blocked.iter_mut().zip(inside(tree, folder)) {
            *blocked |= inside;
        }
        let mut above = node.parent;
        while let Some(at) = above {
            self.blocked[at as usize] = true;
            above = tree.nodes[at as usize].parent;
        }
    }
}

#[cfg(test)]
mod tests;
