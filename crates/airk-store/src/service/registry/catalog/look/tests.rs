// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::{cell::Cell, fs, sync::Mutex};

fn answer(root: &Path, ask: impl FnOnce(&mut Wanted)) -> Vec<Answer> {
    let mut wanted = Wanted::default();
    wanted.root(root);
    ask(&mut wanted);
    wanted
        .questions()
        .filter_map(|question| question.look(&|| true))
        .collect()
}

/// The next poll of `future` ends it: nothing in these tests really waits.
fn now<T>(future: impl Future<Output = T>) -> T {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match future.as_mut().poll(&mut context) {
        std::task::Poll::Ready(value) => value,
        std::task::Poll::Pending => panic!("the test waits"),
    }
}

/// Each kind of question gives the answer that the file system gives.
#[test]
fn a_look_gives_the_answers_of_the_file_system() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    fs::create_dir_all(root.join("a/b"))?;
    fs::write(root.join("a/file"), "")?;
    let paths = ["", "a", "a/b", "a/file", "none"];
    let look = Look::default().with(answer(&root, |ask| {
        for path in paths {
            ask.below(&root, path);
        }
    }));
    let seen = Disk::Seen(&look);
    assert_eq!(seen.identity(&root)?, Disk::Now.identity(&root)?);
    assert!(seen.witness(&root)?.is_some());
    for path in paths {
        assert_eq!(
            (seen.directory(&root, path)?, seen.located(&root, path)?),
            (
                Disk::Now.directory(&root, path)?,
                Disk::Now.located(&root, path)?
            ),
            "{path}"
        );
    }
    // What nobody asked for is missing, and is all that is missing.
    let id = SourceRootId::from_identity(airk_core::identity::Incarnation::from_bytes([1; 16]));
    let error = seen
        .relations(&[(id, root.clone())])
        .err()
        .context("placed")?;
    let mut wanted = Wanted::default();
    wanted.place(&root);
    assert_eq!(error.downcast::<LookMissing>()?.0, wanted);
    Ok(())
}

/// One look can answer several questions about a root. Each of them gets what its
/// own look would have found, and nothing about what only another one asked.
#[test]
fn an_answer_for_several_questions_gives_each_of_them_its_own() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    fs::create_dir_all(root.join("a/b"))?;
    fs::create_dir(root.join("c"))?;
    let asked = [
        question(&root, false, &[]),
        question(&root, true, &["a"]),
        question(&root, false, &["a", "a/b", "none"]),
        question(&root, false, &["c"]),
    ];
    let first = asked[0].clone();
    let all = (asked[1..].iter())
        .fold(first, Question::joined)
        .look(&|| true)
        .context("a look")?;
    for question in &asked {
        let own = question.clone().look(&|| true).context("a look")?;
        assert_eq!(all.to(question), own, "{question:?}");
        assert_eq!(
            own.seen.below.keys().collect::<Vec<_>>(),
            question.ask.below.iter().collect::<Vec<_>>()
        );
        assert_eq!(own.seen.place.is_some(), question.ask.place);
    }
    Ok(())
}

/// Another directory at the path of a root gives none of the answers that the
/// first one gave.
#[test]
fn the_answers_about_a_root_end_with_the_directory_they_are_about() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?.join("root");
    fs::create_dir_all(root.join("a"))?;
    let first = Look::default().with(answer(&root, |ask| ask.below(&root, "a")));
    let same = first.with(answer(&root, |ask| ask.below(&root, "b")));
    assert!(Disk::Seen(&same).directory(&root, "a")?);
    fs::rename(&root, root.with_file_name("away"))?;
    fs::create_dir(&root)?;
    let other = same.with(answer(&root, |ask| ask.below(&root, "b")));
    assert!(!Disk::Seen(&other).directory(&root, "b")?);
    assert!(
        Disk::Seen(&other)
            .directory(&root, "a")
            .is_err_and(|error| error.is::<LookMissing>())
    );
    Ok(())
}

#[test]
fn an_unidentified_root_keeps_no_answers_from_an_earlier_look() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("missing");
    let first = Look::default().with(answer(&root, |ask| ask.place(&root)));
    assert!(first.0[&root].identity.is_none());
    assert!(first.0[&root].place.is_some());

    let later = first.with(answer(&root, |ask| ask.below(&root, "new")));
    assert!(later.0[&root].identity.is_none());
    assert!(later.0[&root].place.is_none());
    assert!(!Disk::Seen(&later).directory(&root, "new")?);
    Ok(())
}

#[test]
fn looking_reasks_every_part_of_an_unidentified_root_when_one_is_missing() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("missing");
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    let eyes: Eyes = Arc::new(move |wanted, _| {
        seen.lock().expect("questions").push(wanted.clone());
        Box::pin(async move {
            Some(
                wanted
                    .questions()
                    .filter_map(|question| question.look(&|| true))
                    .collect(),
            )
        })
    });
    let mut place = Wanted::default();
    place.place(&root);
    let mut full = place.clone();
    full.below(&root, "new");
    let round = Cell::new(0);
    let found = now(looking(
        &eyes,
        Instant::now() + std::time::Duration::from_secs(2),
        |look| {
            let want = if round.replace(round.get() + 1) == 0 {
                &place
            } else {
                &full
            };
            std::future::ready(look.require(want).map(|()| look))
        },
    ))?;
    assert_eq!(*asked.lock().unwrap(), [place, full]);
    assert!(found.0[&root].identity.is_none());
    assert!(found.0[&root].place.is_some());
    assert!(!Disk::Seen(&found).directory(&root, "new")?);
    Ok(())
}

/// The question whether anybody still waits comes before every call, so a look
/// that nobody waits for ends with the call that hangs. However often the answer
/// is still yes, the look gives everything or nothing.
#[test]
fn a_look_ends_as_soon_as_nobody_waits() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    fs::create_dir_all(root.join("a/b"))?;
    let look = |most: usize| {
        let asked = Cell::new(0);
        let mut wanted = Wanted::default();
        wanted.place(&root);
        wanted.below(&root, "a/b");
        let question = wanted.questions().next().expect("one root");
        let found = question.look(&|| {
            asked.set(asked.get() + 1);
            asked.get() <= most
        });
        (found.is_some(), asked.get())
    };
    let (found, all) = look(usize::MAX);
    assert!(found && all > 8, "{all}");
    for most in 0..all {
        let (found, asked) = look(most);
        assert!(!found, "after {most} of {all}");
        assert!(asked <= all);
    }
    Ok(())
}

/// The questions of an attempt are answered before the next attempt. An answer
/// that does not come, and a call that never has enough, end as an expired read
/// that may be tried again; any other error is passed on at once.
#[test]
fn an_attempt_is_repeated_until_its_look_holds_everything() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let rounds = Arc::new(Mutex::new(Vec::new()));
    let eyes: Eyes = {
        let rounds = Arc::clone(&rounds);
        Arc::new(move |wanted: Wanted, _| {
            rounds.lock().expect("rounds").push(wanted.clone());
            Box::pin(async move {
                Some(
                    wanted
                        .questions()
                        .filter_map(|ask| ask.look(&|| true))
                        .collect(),
                )
            })
        })
    };
    let ask = |look: &Look, paths: &[&str]| -> Result<()> {
        for path in paths {
            Disk::Seen(look).directory(&root, path)?;
        }
        Ok(())
    };
    let until = Instant::now();
    now(looking(&eyes, until, |look| {
        std::future::ready(ask(&look, &["one", "two"]))
    }))?;
    assert_eq!(rounds.lock().expect("rounds").len(), 2);

    let next = Cell::new(0);
    let error = now(looking(&eyes, until, |look| {
        next.set(next.get() + 1);
        std::future::ready(ask(&look, &[&format!("more-{}", next.get())]))
    }))
    .expect_err("the call never has enough");
    assert!(crate::service::registry::source_scope_retryable(&error));
    assert_eq!(next.get(), MOST_LOOKS + 1);

    let blind: Eyes = Arc::new(|_, _| Box::pin(async { None }));
    let error = now(looking(&blind, until, |look| {
        std::future::ready(ask(&look, &["one"]))
    }))
    .expect_err("no answer came");
    assert!(crate::service::registry::source_scope_retryable(&error));
    let error = now(looking(&eyes, until, |_| {
        std::future::ready(Err::<(), _>(anyhow::anyhow!("another reason")))
    }))
    .expect_err("another error");
    assert_eq!(error.to_string(), "another reason");
    Ok(())
}
