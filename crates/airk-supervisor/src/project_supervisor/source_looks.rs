// SPDX-License-Identifier: Apache-2.0
//! Whether the folders of a job that waits for its source are there again. The
//! drive of such a folder may be the one that does not answer, and the
//! supervisor owns every worker, so it never looks on its own thread.
use airk_core::{identity::Sha256Digest, service::ProjectBinding};
use std::{collections::BTreeMap, path::Path, sync::mpsc};

/// The most looks at once. A look on a drive that hangs keeps its thread until
/// the system gives up. The other jobs are asked about again later.
const MOST: usize = 8;

/// One look at most for each project.
#[derive(Default)]
pub(super) struct SourceLooks(BTreeMap<ProjectBinding, (Sha256Digest, mpsc::Receiver<bool>)>);

impl SourceLooks {
    /// The jobs whose folders were all there, each named once.
    pub(super) fn found(&mut self) -> Vec<Sha256Digest> {
        let mut found = Vec::new();
        self.0.retain(|_, (job, answer)| match answer.try_recv() {
            Err(mpsc::TryRecvError::Empty) => true,
            answer => {
                if answer == Ok(true) {
                    found.push(*job);
                }
                false
            }
        });
        found
    }

    pub(super) fn begin(&mut self, project: ProjectBinding, job: Sha256Digest, roots: Vec<String>) {
        self.begin_with(project, job, move || roots.iter().all(|root| present(root)));
    }

    fn begin_with(
        &mut self,
        project: ProjectBinding,
        job: Sha256Digest,
        look: impl FnOnce() -> bool + Send + 'static,
    ) {
        if self.0.len() >= MOST || self.0.contains_key(&project) {
            return;
        }
        let (answers, answer) = mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("airk-source-look".into())
            .spawn(move || {
                let _ = answers.send(look());
            });
        if thread.is_ok() {
            self.0.insert(project, (job, answer));
        }
    }
}

fn present(root: &str) -> bool {
    std::fs::symlink_metadata(root).is_ok_and(|at| at.is_dir() && !at.file_type().is_symlink())
        && std::fs::canonicalize(root).is_ok_and(|at| at == Path::new(root))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drive that hangs holds up neither the caller nor the look at another
    /// folder, and its own folder gets no second look meanwhile.
    #[test]
    fn a_folder_that_does_not_answer_holds_up_nobody() -> anyhow::Result<()> {
        let folder = |n: u8| ProjectBinding::from_bytes([n; 32]);
        let job = |n: u8| Sha256Digest::from_bytes([n; 32]);
        let there = tempfile::tempdir()?;
        let there = there.path().canonicalize()?;
        let mut looks = SourceLooks::default();
        let (answers, drive) = mpsc::channel::<()>();
        looks.begin_with(folder(1), job(1), move || drive.recv().is_ok());
        looks.begin_with(folder(1), job(1), || panic!("a second look at one folder"));
        looks.begin(
            folder(2),
            job(2),
            vec![there.to_str().expect("path").to_owned()],
        );
        looks.begin(
            folder(3),
            job(3),
            vec![there.join("gone").to_str().expect("path").to_owned()],
        );
        let settle = |looks: &mut SourceLooks, left: usize| {
            let mut found = Vec::new();
            while looks.0.len() > left {
                found.extend(looks.found());
                std::thread::yield_now();
            }
            found
        };
        assert_eq!(settle(&mut looks, 1), [job(2)]);
        assert!(looks.found().is_empty());
        answers.send(())?;
        assert_eq!(settle(&mut looks, 0), [job(1)]);

        // Folders that hang take a fixed number of places.
        let mut hung = Vec::new();
        for n in 0..12 {
            let (answers, drive) = mpsc::channel::<()>();
            looks.begin_with(folder(n), job(n), move || drive.recv().is_ok());
            hung.push(answers);
        }
        assert_eq!(looks.0.len(), MOST);
        Ok(())
    }
}
