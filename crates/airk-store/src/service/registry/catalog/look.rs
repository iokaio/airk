// SPDX-License-Identifier: Apache-2.0
//! What the catalog wants to know about the registered directories, and what a
//! look at them found.
//!
//! A call into the file system can hang with its drive. A registry call that
//! needs one, and that runs while something else waits, takes the answers from a
//! [`Look`] that was made before it. It reads the registry as it is now, asks for
//! exactly what those rows need, and ends with [`LookMissing`] when the look does
//! not hold it. So a look never answers for rows that have changed since, and
//! nothing is written or read on the strength of an older registry.
use super::{
    containment::{self, Place, Relations},
    root_witness::{self, identity},
    *,
};
use airk_core::{group_rules::RootWitness, index_catalog::SourceRootId};
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
    time::Instant,
};

/// Questions about registered roots, one entry for each root. The identity of
/// the root is always one of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted(BTreeMap<PathBuf, Ask>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Ask {
    /// Directories below the root.
    below: BTreeSet<String>,
    /// Where the root is among the other directories of the system.
    place: bool,
}

impl Ask {
    fn join(&mut self, other: &Self) {
        self.below.extend(other.below.iter().cloned());
        self.place |= other.place;
    }
}

impl Wanted {
    pub(super) fn root(&mut self, root: &Path) {
        self.0.entry(root.to_path_buf()).or_default();
    }

    pub(super) fn below(&mut self, root: &Path, path: &str) {
        let ask = self.0.entry(root.to_path_buf()).or_default();
        ask.below.insert(path.to_owned());
    }

    pub(super) fn place(&mut self, root: &Path) {
        self.0.entry(root.to_path_buf()).or_default().place = true;
    }

    pub(super) fn merge(&mut self, other: Self) {
        for (root, ask) in other.0 {
            self.0.entry(root).or_default().join(&ask);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// One question for each root, so that a root whose drive hangs holds up no
    /// other one.
    pub fn questions(self) -> impl Iterator<Item = Question> {
        self.0.into_iter().map(|(root, ask)| Question { root, ask })
    }
}

/// Everything that is asked about one root.
#[derive(Clone, Debug)]
pub struct Question {
    root: PathBuf,
    ask: Ask,
}

impl Question {
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// One question for everything that two questions about the same root ask.
    /// [`Answer::to`] gives each of them its part of the answer.
    #[must_use]
    pub fn joined(mut self, other: &Self) -> Self {
        debug_assert_eq!(self.root, other.root);
        self.ask.join(&other.ask);
        self
    }

    /// Ask the file system. Every call can hang with its drive, so this runs
    /// where nothing else waits. `None` once the caller no longer `waits`, which
    /// is asked before the first call and before each later one.
    pub fn look(self, waits: &dyn Fn() -> bool) -> Option<Answer> {
        if !waits() {
            return None;
        }
        let identity = identity(&self.root).ok().map(|root| root.canonical_bytes);
        let place = if self.ask.place {
            Some(containment::Observer::new().place_while(&self.root, waits)?)
        } else {
            None
        };
        let mut below = BTreeMap::new();
        for path in self.ask.below {
            let found = match identity {
                Some(_) => root_witness::below_while(&self.root, &path, waits)?,
                None => Below::default(),
            };
            below.insert(path, found);
        }
        Some(Answer {
            root: self.root,
            seen: Seen {
                identity,
                place,
                below,
            },
        })
    }
}

/// What was found at one path below a root.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Below {
    /// It is a directory that the scanner can reach.
    pub directory: bool,
    /// The spelling that the system gives it, with its witness.
    pub located: Option<(String, RootWitness)>,
}

/// What a look found about one root.
#[derive(Debug, PartialEq, Eq)]
pub struct Answer {
    root: PathBuf,
    seen: Seen,
}

impl Answer {
    /// The part of the answer that `question` asked for, and nothing else that
    /// the look found for another one.
    #[must_use]
    pub fn to(&self, question: &Question) -> Self {
        let Seen {
            identity,
            place,
            below,
        } = &self.seen;
        let asked = &question.ask;
        Self {
            root: self.root.clone(),
            seen: Seen {
                identity: identity.clone(),
                place: place.clone().filter(|_| asked.place),
                below: (below.iter())
                    .filter(|(path, _)| asked.below.contains(*path))
                    .map(|(path, found)| (path.clone(), found.clone()))
                    .collect(),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    /// `None` when the directory could not be identified.
    identity: Option<Vec<u8>>,
    /// `None` when nobody asked for it.
    place: Option<Place>,
    below: BTreeMap<String, Below>,
}

/// What a look found, for each root that was asked about.
#[derive(Clone, Default)]
pub struct Look(Arc<BTreeMap<PathBuf, Arc<Seen>>>);

impl std::fmt::Debug for Look {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Look({} roots)", self.0.len())
    }
}

impl Look {
    /// This look with further answers. What was found earlier about a root stays
    /// only while the root is the same directory.
    #[must_use]
    pub fn with(&self, answers: impl IntoIterator<Item = Answer>) -> Self {
        let mut roots = (*self.0).clone();
        for Answer { root, mut seen } in answers {
            if let Some(earlier) = roots.get(&root)
                && earlier.identity.is_some()
                && earlier.identity == seen.identity
            {
                for (path, found) in &earlier.below {
                    if !seen.below.contains_key(path) {
                        seen.below.insert(path.clone(), found.clone());
                    }
                }
                if seen.place.is_none() {
                    seen.place.clone_from(&earlier.place);
                }
            }
            // The spelling of the system names the same directory, and a saved
            // rule is stored in it.
            let spelled: Vec<_> = (seen.below.values())
                .filter_map(|found| Some((found.located.as_ref()?.0.clone(), found.clone())))
                .collect();
            for (path, found) in spelled {
                seen.below.entry(path).or_insert(found);
            }
            roots.insert(root, Arc::new(seen));
        }
        Self(Arc::new(roots))
    }

    /// What of `wanted` this look does not hold.
    fn missing(&self, wanted: &Wanted) -> Wanted {
        let mut missing = Wanted::default();
        for (root, ask) in &wanted.0 {
            let Some(seen) = self.0.get(root) else {
                missing.0.insert(root.clone(), ask.clone());
                continue;
            };
            let delta = Ask {
                below: ask
                    .below
                    .iter()
                    .filter(|path| !seen.below.contains_key(*path))
                    .cloned()
                    .collect(),
                place: ask.place && seen.place.is_none(),
            };
            if delta.place || !delta.below.is_empty() {
                // A new answer cannot carry forward any part of an
                // unidentified root. Ask for its whole observation together.
                let ask = if seen.identity.is_some() {
                    delta
                } else {
                    ask.clone()
                };
                missing.0.insert(root.clone(), ask);
            }
        }
        missing
    }

    /// Whether the look holds everything that is `wanted`.
    pub(super) fn require(&self, wanted: &Wanted) -> Result<()> {
        let missing = self.missing(wanted);
        ensure!(missing.is_empty(), LookMissing(missing));
        Ok(())
    }

    fn seen(&self, root: &Path, wanted: impl FnOnce(&mut Wanted)) -> Result<&Seen> {
        let mut ask = Wanted::default();
        ask.root(root);
        wanted(&mut ask);
        self.require(&ask)?;
        self.0.get(root).map(|seen| &**seen).context("no answer")
    }
}

/// A registry call met a question about a directory that its look does not
/// answer. The call has written nothing. Look, and call again.
#[derive(Clone, Debug)]
pub struct LookMissing(pub Wanted);

impl std::fmt::Display for LookMissing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a registered directory was not looked at")
    }
}
impl std::error::Error for LookMissing {}

/// Where a registry call takes its answers about directories from.
#[derive(Clone, Copy)]
pub(super) enum Disk<'a> {
    /// The file system, now, on this thread.
    Now,
    /// A look that was made before the call.
    Seen(&'a Look),
}

impl<'a> Disk<'a> {
    pub fn of(look: Option<&'a Look>) -> Self {
        look.map_or(Self::Now, Self::Seen)
    }

    /// Ask for everything at once, so that one more look answers all of it.
    pub fn expect(self, wanted: &Wanted) -> Result<()> {
        match self {
            Self::Now => Ok(()),
            Self::Seen(look) => look.require(wanted),
        }
    }

    /// The canonical bytes of the identity of a root, or `None` when it cannot
    /// be identified.
    pub fn identity(self, root: &Path) -> Result<Option<Vec<u8>>> {
        Ok(match self {
            Self::Now => identity(root).ok().map(|root| root.canonical_bytes),
            Self::Seen(look) => look.seen(root, |_| {})?.identity.clone(),
        })
    }

    pub fn witness(self, root: &Path) -> Result<Option<RootWitness>> {
        Ok(self.identity(root)?.map(|bytes| RootWitness::of(&bytes)))
    }

    /// Whether `path` below `root` is a directory that the scanner can reach.
    pub fn directory(self, root: &Path, path: &str) -> Result<bool> {
        Ok(match self {
            Self::Now => root_witness::directory(root, path),
            Self::Seen(look) => look.seen(root, |ask| ask.below(root, path))?.below[path].directory,
        })
    }

    /// [`root_witness::located`].
    pub fn located(self, root: &Path, path: &str) -> Result<Option<(String, RootWitness)>> {
        Ok(match self {
            Self::Now => root_witness::located(root, path),
            Self::Seen(look) => look.seen(root, |ask| ask.below(root, path))?.below[path]
                .located
                .clone(),
        })
    }

    pub fn relations(self, roots: &[(SourceRootId, PathBuf)]) -> Result<Relations> {
        let look = match self {
            Self::Now => return Ok(containment::relations(roots)),
            Self::Seen(look) => look,
        };
        let mut wanted = Wanted::default();
        for (_, path) in roots {
            wanted.place(path);
        }
        look.require(&wanted)?;
        let places: Vec<_> = roots
            .iter()
            .filter_map(|(root, path)| Some((*root, look.0.get(path)?.place.as_ref()?)))
            .collect();
        Ok(containment::relations_of(&places))
    }
}

impl ServiceRegistry {
    /// Run `work` with the answers of `look`. While it runs, a call that depends
    /// on a registered directory asks the look and never the file system; what
    /// the look does not hold ends the call with [`LookMissing`].
    pub fn with_look<T>(&mut self, look: &Look, work: impl FnOnce(&mut Self) -> T) -> T {
        struct Restore<'a>(&'a mut ServiceRegistry, Option<Look>);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                self.0.look = self.1.take();
            }
        }
        let earlier = self.look.replace(look.clone());
        let restore = Restore(self, earlier);
        work(&mut *restore.0)
    }

    /// This registry with the answers of `look` for all of its calls: see
    /// [`Self::with_look`].
    #[must_use]
    pub fn under(mut self, look: Look) -> Self {
        self.look = Some(look);
        self
    }

    /// Under a look: that it holds everything that the review or the apply of
    /// `request` asks about directories. The transaction of either checks again;
    /// this only collects its questions before it begins. An apply with a saved
    /// receipt reuses the outcome or the look of the pending change. A preview
    /// always observes the directories needed by its proposed operation.
    pub fn require_request_look(
        &self,
        request: &airk_core::catalog_management::CatalogRequest,
        reuse_saved: bool,
    ) -> Result<()> {
        let (Some(look), Some((index, exclusions))) =
            (self.look(), request.operation.enables_agents())
        else {
            return Ok(());
        };
        if reuse_saved
            && self
                .catalog_saved_observation(request.caller, &request.key)?
                .is_some()
        {
            return Ok(());
        }
        let read = self.read_transaction()?;
        operations::ready(&read)?;
        look.require(&availability::wanted_to_enable(&read, index, exclusions)?)
    }

    /// The answers that the running [`Self::with_look`] was given.
    pub fn look(&self) -> Option<&Look> {
        self.look.as_ref()
    }
}

/// Looks at everything that is wanted, until the given time at the latest. `None`
/// when a drive did not answer by then. A look whose future is dropped begins no
/// further call.
pub type Eyes = Arc<dyn Fn(Wanted, Instant) -> Seeing + Send + Sync>;
pub type Seeing = Pin<Box<dyn Future<Output = Option<Vec<Answer>>> + Send>>;

/// The most times that one call may ask for more. The rows name other
/// directories only when they change between two attempts, or when an answer
/// itself leads to the next question.
const MOST_LOOKS: usize = 4;

/// Run `attempt` with what the eyes have seen so far, and look again for as long
/// as it asks for more. No transaction is open while the eyes look.
///
/// A drive that does not answer in time gives [`super::super::SavedScopeExpired`],
/// which may be tried again.
pub async fn looking<T, F: Future<Output = Result<T>>>(
    eyes: &Eyes,
    deadline: Instant,
    mut attempt: impl FnMut(Look) -> F,
) -> Result<T> {
    let mut look = Look::default();
    for _ in 0..MOST_LOOKS {
        let missing = match attempt(look.clone()).await {
            Err(error) => match error.downcast_ref::<LookMissing>() {
                Some(LookMissing(missing)) => missing.clone(),
                None => return Err(error),
            },
            done => return done,
        };
        look = look.with(
            eyes(missing, deadline)
                .await
                .ok_or(super::super::SavedScopeExpired)?,
        );
    }
    attempt(look).await.map_err(|error| {
        if error.is::<LookMissing>() {
            super::super::SavedScopeExpired.into()
        } else {
            error
        }
    })
}

/// [`looking`] for a test, with the file system on this thread.
#[cfg(any(test, feature = "test-support"))]
pub fn look_now<T>(mut attempt: impl FnMut(&Look) -> Result<T>) -> Result<T> {
    let mut look = Look::default();
    loop {
        match attempt(&look) {
            Err(error) => match error.downcast::<LookMissing>() {
                Ok(LookMissing(missing)) => look = look.with(answers(missing)),
                Err(error) => return Err(error),
            },
            done => return done,
        }
    }
}

/// [`look_now`] for calls of one registry.
#[cfg(any(test, feature = "test-support"))]
pub fn look_here<T>(
    registry: &mut ServiceRegistry,
    mut work: impl FnMut(&mut ServiceRegistry) -> Result<T>,
) -> Result<T> {
    look_now(|look| registry.with_look(look, &mut work))
}

/// The question of a test about `root`: where it is, and what is at `below`.
#[cfg(any(test, feature = "test-support"))]
pub fn question(root: &Path, place: bool, below: &[&str]) -> Question {
    Question {
        root: root.to_path_buf(),
        ask: Ask {
            below: below.iter().map(|path| (*path).to_owned()).collect(),
            place,
        },
    }
}

#[cfg(any(test, feature = "test-support"))]
impl FromIterator<Question> for Wanted {
    fn from_iter<T: IntoIterator<Item = Question>>(questions: T) -> Self {
        let mut wanted = Self::default();
        for Question { root, ask } in questions {
            wanted.0.entry(root).or_default().join(&ask);
        }
        wanted
    }
}

/// Eyes for a test, with the file system on this thread.
#[cfg(any(test, feature = "test-support"))]
pub fn eyes_here() -> Eyes {
    Arc::new(|wanted, _| {
        let answers = answers(wanted);
        Box::pin(async move { Some(answers) })
    })
}

#[cfg(any(test, feature = "test-support"))]
fn answers(wanted: Wanted) -> Vec<Answer> {
    (wanted.questions())
        .filter_map(|ask| ask.look(&|| true))
        .collect()
}

#[cfg(test)]
mod tests;
