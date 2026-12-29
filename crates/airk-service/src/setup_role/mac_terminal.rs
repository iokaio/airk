// SPDX-License-Identifier: Apache-2.0
//! The exact bytes that native macOS Setup owns in a login profile.
use std::{ffi::OsStr, path::Path};

#[cfg(target_os = "macos")]
mod native;
#[cfg(all(test, target_os = "macos"))]
pub(super) use native::with_login_home;
#[cfg(target_os = "macos")]
pub(super) use native::{apply, observe, remove, reused, review};

const FIRST_WITH_TERMINAL_PATH: (u64, u64, u64) = (1, 10, 4);
const MARKER: &[u8] = b"# AIRK CLI PATH (managed macOS:";
const LAST_LINE: &[u8] = b"# END AIRK CLI PATH (managed macOS)";
const PATH_LINE: &[u8] = b"case \":${PATH-}:\" in *\":$HOME/.local/bin:\"*) ;; *) export PATH=\"$HOME/.local/bin${PATH:+:$PATH}\" ;; esac # AIRK";
const BASH_PROFILES: [&str; 3] = [".bash_profile", ".bash_login", ".profile"];

// The wrapper's guidance follows the first three sentences.
const READY: &str =
    "New Terminal windows know the airk command. If Terminal is open, open a new window.";
const ALREADY: &str = "New Terminal windows already know the airk command.";
const FOREIGN: &str =
    "Another command uses the name airk. Use the full path in Try AIRK in Terminal.";
const CHANGED: &str = "it changed during Setup";
const NOT_SAFE: &str = "it cannot be updated safely";
/// A review that offered no edit.
const NO_EDIT: &str = "skip";
/// The second name beside a startup file, as `airk mcp` uses it.
const SECOND_NAME: &str = ".airk-new";

/// A private HOME, as tests use, must never lead to the startup file of the
/// account that runs them.
fn is_account_home(account: &Path, given: Option<&OsStr>) -> bool {
    let Some(given) = given.map(Path::new) else {
        return false;
    };
    given == account
        || matches!((given.canonicalize(), account.canonicalize()), (Ok(given), Ok(account)) if given == account)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shell {
    /// zsh or bash, which have a startup file that Setup can edit.
    Profile,
    Fish,
    Other,
}

impl Shell {
    fn named(name: Option<&str>) -> Self {
        match name {
            Some("zsh" | "bash") => Self::Profile,
            Some("fish") => Self::Fish,
            _ => Self::Other,
        }
    }
}

/// What a new login shell finds under the name airk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lookup {
    Client,
    Foreign,
    /// Nothing yet, but it searches `~/.local/bin`.
    Folder,
    Missing,
    Unknown,
}

/// What stands at `~/.local/bin/airk`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Link {
    /// Nothing, Setup's link or a link that leads nowhere.
    Open,
    /// The person's own link to this installation.
    Client,
    Foreign,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Decision {
    Ready,
    Folder,
    Foreign,
    Unknown,
    /// Setup edits nothing. Guidance says what the person can add.
    Leave,
    OptedOut,
    Edit,
}

fn decide(shell: Shell, lookup: Lookup, link: Link, opted_out: bool, may_add: bool) -> Decision {
    match (shell, lookup) {
        (_, Lookup::Client) => Decision::Ready,
        (_, Lookup::Foreign) => Decision::Foreign,
        // Every later answer can lead to ~/.local/bin on the PATH, so none of
        // them may be given while another program has the name there.
        _ if link == Link::Foreign => Decision::Foreign,
        (Shell::Other, _) => Decision::Leave,
        (_, Lookup::Unknown) => Decision::Unknown,
        (_, Lookup::Folder) => Decision::Folder,
        (Shell::Fish, Lookup::Missing) => Decision::Leave,
        (Shell::Profile, Lookup::Missing) if opted_out => Decision::OptedOut,
        (Shell::Profile, Lookup::Missing) if !may_add || link == Link::Client => Decision::Leave,
        (Shell::Profile, Lookup::Missing) => Decision::Edit,
    }
}

/// Only the edit that a review named may follow it.
#[derive(Debug, PartialEq, Eq)]
enum Approval {
    Granted,
    NotOffered,
    Changed,
}

fn approval(reviewed: Option<&OsStr>, observed: &str) -> Approval {
    match reviewed {
        None => Approval::Granted,
        Some(reviewed) if reviewed == observed => Approval::Granted,
        Some(reviewed) if reviewed == NO_EDIT => Approval::NotOffered,
        Some(_) => Approval::Changed,
    }
}

/// What stands under the name of a startup file or beside it, compared with
/// the two files that Setup knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    /// Exactly the file that Setup wrote.
    Setup,
    /// Exactly the file that Setup read before its edit.
    Original,
    /// Anything else, also a link, a folder or a file that cannot be read.
    Other,
    Missing,
}

/// Why a file stays under the second name. Setup never deletes such a file
/// later, because it can hold the only copy of somebody's work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Beside {
    /// Both versions are saves that Setup did not write.
    Saved,
    /// Nothing stands under the name of the startup file.
    Missing,
    /// It was there before this edit.
    Kept,
}

impl Beside {
    fn text(self, file: &str) -> String {
        let second = format!("{file}{SECOND_NAME}");
        match self {
            Self::Saved => format!(
                "{file} was saved during Setup. Compare {file} and {second} before making any changes."
            ),
            Self::Missing => {
                format!("{file} is missing. Check {second} before restoring it.")
            }
            Self::Kept => {
                format!("Setup found {second} and left it alone. Check it before changing {file}.")
            }
        }
    }
}

impl std::fmt::Display for Beside {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("another file stands beside the startup file")
    }
}

impl std::error::Error for Beside {}

/// How the two files came to their names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Exchange {
    /// The system reported a failure. That alone does not prove that nothing
    /// was exchanged.
    Failed,
    Done,
    /// Setup returned a displaced save. It never exchanges a third time.
    Returned,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    /// Setup's edit stands. Only the exact original may be deleted.
    Stands,
    /// The person saved a newer version, which stays. Only the exact original
    /// may be deleted.
    Newer,
    /// A save was displaced and goes back to its name.
    Return,
    /// The person's version has its name. Only Setup's own file may be deleted.
    Changed,
    /// Nothing changed. Only Setup's own file may be deleted.
    Refused,
    /// Touch neither file and name them.
    Keep(Beside),
}

/// Decide from what stands under both names, never from the reported result.
fn after_exchange(exchange: Exchange, live: Found, second: Found) -> Next {
    let own_or_gone = matches!(second, Found::Setup | Found::Missing);
    let original_or_gone = matches!(second, Found::Original | Found::Missing);
    match (exchange, live) {
        (Exchange::Returned, _) if own_or_gone => Next::Changed,
        (Exchange::Failed, Found::Original) if own_or_gone => Next::Refused,
        (Exchange::Failed, Found::Other | Found::Missing) if own_or_gone => Next::Changed,
        (_, Found::Missing) if second == Found::Missing => Next::Newer,
        (_, Found::Missing) => Next::Keep(Beside::Missing),
        (Exchange::Returned, _) => Next::Keep(Beside::Saved),
        (_, Found::Setup) if original_or_gone => Next::Stands,
        (_, Found::Setup) => Next::Return,
        (_, _) if original_or_gone => Next::Newer,
        (Exchange::Failed, _) => Next::Keep(Beside::Kept),
        (Exchange::Done, _) => Next::Keep(Beside::Saved),
    }
}

/// The same for a file that Setup created and moved to the second name in
/// order to delete it. A failed move proves nothing about the file there.
fn after_move(moved: bool, live: Found, second: Found) -> Next {
    match (live, second) {
        (_, Found::Original) => Next::Stands,
        (Found::Original, Found::Missing) => Next::Refused,
        (Found::Missing, Found::Missing) => Next::Stands,
        (_, Found::Missing) if moved => Next::Stands,
        (_, Found::Missing) => Next::Changed,
        _ if moved => Next::Return,
        _ => Next::Keep(Beside::Kept),
    }
}

/// Name what stays as it is and what the person can add. A review speaks of
/// what Setup will do, a completed run of what it did.
fn left_alone(reviewed: bool, shell: Shell, file: Option<(&str, &str)>) -> String {
    let left = if reviewed { "will leave" } else { "left" };
    let first = match file {
        Some((path, reason)) => format!("Setup {left} {path} unchanged because {reason}."),
        None => format!("Setup {left} your shell settings unchanged."),
    };
    with_help(first, shell)
}

fn with_help(first: String, shell: Shell) -> String {
    let help = match shell {
        Shell::Profile => {
            "add this line to your login shell's startup file:\n  export PATH=\"$HOME/.local/bin:$PATH\""
        }
        Shell::Fish => "run:\n  fish_add_path \"$HOME/.local/bin\"",
        Shell::Other => "add $HOME/.local/bin to your login shell's PATH.",
    };
    format!("{first}\nTo make airk available in new Terminal windows, {help}")
}

/// Say why the edit of `path` does not stand.
fn not_edited(reviewed: bool, shell: Shell, path: &str, error: &anyhow::Error) -> String {
    match error.downcast_ref::<Beside>() {
        // The startup file is as it was, so what the person can add is known.
        Some(Beside::Kept) => with_help(Beside::Kept.text(path), shell),
        Some(beside) => beside.text(path),
        None => left_alone(reviewed, shell, Some((path, &plain_reason(error)))),
    }
}

/// Say why the lines in `path` were not taken out.
fn not_removed(path: &str, error: &anyhow::Error) -> String {
    match error.downcast_ref::<Beside>() {
        Some(Beside::Kept) => format!(
            "{}\n{}",
            lines_kept(path, Some(NOT_SAFE)),
            Beside::Kept.text(path)
        ),
        Some(beside) => beside.text(path),
        None => lines_kept(path, Some(&plain_reason(error))),
    }
}

fn lines_kept(path: &str, reason: Option<&str>) -> String {
    match reason {
        Some(reason) => format!("Setup left the AIRK command lines in {path} because {reason}."),
        None => format!("Setup left the edited AIRK command lines in {path}."),
    }
}

/// The system's own wording for a fault is not for this text.
fn plain_reason(error: &anyhow::Error) -> String {
    if error
        .chain()
        .next()
        .is_some_and(|first| first.is::<std::io::Error>())
    {
        NOT_SAFE.to_owned()
    } else {
        error.to_string()
    }
}

fn may_add(fresh_or_replace: bool, verified_previous_version: Option<&str>) -> bool {
    use airk_installer::runtime_install::state_contract::release_version;
    fresh_or_replace
        || verified_previous_version
            .and_then(|version| release_version(version).ok())
            .is_some_and(|version| version < FIRST_WITH_TERMINAL_PATH)
}

fn bash_profile(mut exists: impl FnMut(&str) -> bool) -> &'static str {
    BASH_PROFILES
        .into_iter()
        .find(|name| exists(name))
        .unwrap_or(".profile")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Created,
    Existing,
    MissingNewline,
}

impl Origin {
    fn block(self, newline: &[u8]) -> Vec<u8> {
        let origin = match self {
            Self::Created => b" created)".as_slice(),
            Self::Existing => b" existing)",
            Self::MissingNewline => b" existing without newline)",
        };
        [
            MARKER, origin, newline, PATH_LINE, newline, LAST_LINE, newline,
        ]
        .concat()
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Change {
    Keep,
    Edited,
    Write(Vec<u8>),
    Delete,
}

fn marker_count(bytes: &[u8], marker: &[u8]) -> usize {
    bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| line.starts_with(marker))
        .count()
}

fn exact_block(bytes: &[u8]) -> Option<(Origin, std::ops::Range<usize>)> {
    if marker_count(bytes, MARKER) != 1 || marker_count(bytes, LAST_LINE) != 1 {
        return None;
    }
    for origin in [Origin::Created, Origin::Existing, Origin::MissingNewline] {
        for newline in [b"\n".as_slice(), b"\r\n"] {
            let block = origin.block(newline);
            let Some(at) = bytes.windows(block.len()).position(|part| part == block) else {
                continue;
            };
            if at > 0 && bytes[at - 1] != b'\n' {
                continue;
            }
            let end = at + block.len();
            let start = match origin {
                // Later text now relies on the line break that Setup added.
                Origin::MissingNewline if end == bytes.len() => at.saturating_sub(1),
                _ => at,
            };
            return Some((origin, start..end));
        }
    }
    None
}

/// The predecessor roster still reports a legacy or edited marker. A
/// complete block owned by this Setup does not imply a legacy leftover.
#[cfg(any(target_os = "macos", test))]
pub(super) fn has_unproved_marker(bytes: &[u8]) -> bool {
    let has_marker = |bytes: &[u8]| {
        let marker = b"# AIRK CLI PATH";
        bytes.windows(marker.len()).any(|part| part == marker)
    };
    match exact_block(bytes) {
        Some((_, range)) => has_marker(&bytes[..range.start]) || has_marker(&bytes[range.end..]),
        None => has_marker(bytes),
    }
}

fn contains_marker(bytes: &[u8]) -> bool {
    marker_count(bytes, MARKER) != 0 || marker_count(bytes, LAST_LINE) != 0
}

fn append(current: Option<&[u8]>) -> Change {
    let Some(bytes) = current else {
        return Change::Write(Origin::Created.block(b"\n"));
    };
    if contains_marker(bytes) {
        return if exact_block(bytes).is_some() {
            Change::Keep
        } else {
            Change::Edited
        };
    }
    // Use the last observed line ending. Neither mixed endings nor arbitrary
    // non-UTF-8 text in the original is rewritten.
    let newline: &[u8] = match bytes.iter().rposition(|byte| *byte == b'\n') {
        Some(at) if bytes[..at].ends_with(b"\r") => b"\r\n",
        _ => b"\n",
    };
    if bytes.is_empty() || bytes.ends_with(b"\n") {
        Change::Write([bytes, &Origin::Existing.block(newline)].concat())
    } else {
        // The shell would read a carriage return here as the end of the last
        // setting, which had none. Setup's own lines end in a comment.
        Change::Write([bytes, b"\n", &Origin::MissingNewline.block(newline)].concat())
    }
}

fn subtract(bytes: &[u8]) -> Change {
    let Some((origin, range)) = exact_block(bytes) else {
        return if contains_marker(bytes) {
            Change::Edited
        } else {
            Change::Keep
        };
    };
    if origin == Origin::Created && range.len() == bytes.len() {
        Change::Delete
    } else {
        Change::Write([&bytes[..range.start], &bytes[range.end..]].concat())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_is_eligible_once_and_uses_the_verified_previous_version() {
        assert!(may_add(true, None));
        assert!(may_add(true, Some("1.10.4"))); // Replace
        assert!(may_add(false, Some("1.10.3")));
        assert!(!may_add(false, Some("1.10.4")));
        assert!(!may_add(false, Some("1.11.0")));
        assert!(!may_add(false, None));
        assert!(!may_add(false, Some("unknown")));
    }

    #[test]
    fn bash_uses_the_file_it_would_already_read() {
        let select = |present: &[&str]| bash_profile(|name| present.contains(&name));
        assert_eq!(select(&[]), ".profile");
        assert_eq!(select(&[".profile"]), ".profile");
        assert_eq!(select(&[".bash_login", ".profile"]), ".bash_login");
        assert_eq!(select(&[".bash_login", ".bash_profile"]), ".bash_profile");
    }

    #[test]
    fn editing_and_removing_the_block_preserves_every_original_byte() {
        for original in [
            b"".as_slice(),
            b"# with newline\n",
            b"# without newline",
            b"# comments\r\n# no final newline",
            b"# mixed\n# line\r\n",
            b"# arbitrary \xff octet\r\n",
        ] {
            let Change::Write(updated) = append(Some(original)) else {
                panic!("append")
            };
            assert!(updated.starts_with(original));
            assert_eq!(append(Some(&updated)), Change::Keep);
            assert_eq!(subtract(&updated), Change::Write(original.to_vec()));
        }
        let Change::Write(added) = append(Some(b"# comments\r\n")) else {
            panic!("append")
        };
        assert_eq!(added.iter().filter(|&&byte| byte == b'\r').count(), 4);
        assert!(added.windows(8).any(|bytes| bytes == b"# AIRK\r\n"));
    }

    #[test]
    fn a_windows_profile_without_a_final_newline_keeps_its_last_setting() {
        let original = b"# mine\r\nexport KEPT=value".as_slice();
        let Change::Write(updated) = append(Some(original)) else {
            panic!("append")
        };
        let expected = b"# mine\r\nexport KEPT=value\n\
            # AIRK CLI PATH (managed macOS: existing without newline)\r\n\
            case \":${PATH-}:\" in *\":$HOME/.local/bin:\"*) ;; *) export PATH=\"$HOME/.local/bin${PATH:+:$PATH}\" ;; esac # AIRK\r\n\
            # END AIRK CLI PATH (managed macOS)\r\n";
        assert_eq!(updated, expected);
        assert_eq!(subtract(&updated), Change::Write(original.to_vec()));
        // The line break stays once the person's own text follows the block.
        assert_eq!(
            subtract(&[expected.as_slice(), b"alias k=v\r\n"].concat()),
            Change::Write(b"# mine\r\nexport KEPT=value\nalias k=v\r\n".to_vec())
        );
    }

    #[test]
    fn a_foreign_command_is_never_suggested() {
        let every = [Shell::Profile, Shell::Fish, Shell::Other];
        for shell in every {
            for opted_out in [false, true] {
                for may_add in [false, true] {
                    let decide = |lookup, link| decide(shell, lookup, link, opted_out, may_add);
                    // Unless the shell already finds this installation first.
                    assert_eq!(decide(Lookup::Client, Link::Foreign), Decision::Ready);
                    for lookup in [
                        Lookup::Foreign,
                        Lookup::Folder,
                        Lookup::Missing,
                        Lookup::Unknown,
                    ] {
                        assert_eq!(decide(lookup, Link::Foreign), Decision::Foreign);
                    }
                    assert_eq!(decide(Lookup::Foreign, Link::Open), Decision::Foreign);
                }
            }
        }
    }

    #[test]
    fn setup_edits_only_where_the_edit_is_offered() {
        assert_eq!(Shell::named(Some("zsh")), Shell::Profile);
        assert_eq!(Shell::named(Some("bash")), Shell::Profile);
        assert_eq!(Shell::named(Some("fish")), Shell::Fish);
        assert_eq!(Shell::named(Some("tcsh")), Shell::Other);
        assert_eq!(Shell::named(None), Shell::Other);
        let missing = |shell, link, opted_out, may_add| {
            decide(shell, Lookup::Missing, link, opted_out, may_add)
        };
        assert_eq!(
            missing(Shell::Profile, Link::Open, false, true),
            Decision::Edit
        );
        assert_eq!(
            missing(Shell::Profile, Link::Open, true, true),
            Decision::OptedOut
        );
        assert_eq!(
            missing(Shell::Profile, Link::Open, false, false),
            Decision::Leave
        );
        assert_eq!(
            missing(Shell::Profile, Link::Client, false, true),
            Decision::Leave
        );
        assert_eq!(
            missing(Shell::Fish, Link::Open, false, true),
            Decision::Leave
        );
        assert_eq!(
            missing(Shell::Other, Link::Open, false, true),
            Decision::Leave
        );
        for (lookup, expected) in [
            (Lookup::Client, Decision::Ready),
            (Lookup::Folder, Decision::Folder),
            (Lookup::Unknown, Decision::Unknown),
        ] {
            assert_eq!(
                decide(Shell::Profile, lookup, Link::Open, false, true),
                expected
            );
        }
    }

    #[test]
    fn a_review_says_what_setup_will_leave_and_a_completed_run_what_it_left() {
        let line = "add this line to your login shell's startup file:\n  export PATH=\"$HOME/.local/bin:$PATH\"";
        let file = Some(("/Users/me/.zprofile", "it is a link to another file"));
        assert_eq!(
            left_alone(true, Shell::Profile, file),
            format!(
                "Setup will leave /Users/me/.zprofile unchanged because it is a link to another file.\n\
                 To make airk available in new Terminal windows, {line}"
            )
        );
        assert_eq!(
            left_alone(false, Shell::Profile, file),
            format!(
                "Setup left /Users/me/.zprofile unchanged because it is a link to another file.\n\
                 To make airk available in new Terminal windows, {line}"
            )
        );
        assert_eq!(
            left_alone(true, Shell::Fish, None),
            "Setup will leave your shell settings unchanged.\n\
             To make airk available in new Terminal windows, run:\n  fish_add_path \"$HOME/.local/bin\""
        );
        assert_eq!(
            left_alone(false, Shell::Other, None),
            "Setup left your shell settings unchanged.\n\
             To make airk available in new Terminal windows, add $HOME/.local/bin to your login shell's PATH."
        );
    }

    #[test]
    fn only_the_reviewed_startup_file_may_change() {
        let reviewed = |value| approval(value, "observed");
        assert_eq!(reviewed(None), Approval::Granted);
        assert_eq!(reviewed(Some(OsStr::new("observed"))), Approval::Granted);
        assert_eq!(reviewed(Some(OsStr::new("another"))), Approval::Changed);
        assert_eq!(reviewed(Some(OsStr::new("skip"))), Approval::NotOffered);
    }

    #[test]
    fn a_private_home_never_selects_the_account_profile() {
        let account = tempfile::tempdir().unwrap();
        let private = tempfile::tempdir().unwrap();
        let given = |path: &Path| is_account_home(account.path(), Some(path.as_os_str()));
        assert!(given(account.path()));
        assert!(given(&account.path().join(".")));
        assert!(!given(private.path()));
        assert!(!given(&account.path().join("missing")));
        assert!(!is_account_home(account.path(), None));
    }

    #[test]
    fn reasons_are_plain_words() {
        let system = std::io::Error::from_raw_os_error(13);
        assert_eq!(
            plain_reason(&anyhow::Error::from(system)),
            "it cannot be updated safely"
        );
        let system = anyhow::Error::from(std::io::Error::from_raw_os_error(13));
        assert_eq!(plain_reason(&system.context(CHANGED)), CHANGED);
        assert_eq!(
            lines_kept("/Users/me/.profile", None),
            "Setup left the edited AIRK command lines in /Users/me/.profile."
        );
        assert_eq!(
            lines_kept("/Users/me/.profile", Some("it is a link to another file")),
            "Setup left the AIRK command lines in /Users/me/.profile because it is a link to another file."
        );
    }

    const EVERY: [Found; 4] = [Found::Setup, Found::Original, Found::Other, Found::Missing];

    #[test]
    fn an_exchange_is_judged_by_both_files() {
        use Exchange::{Done, Failed, Returned};
        use Found::{Missing, Original, Other, Setup};
        for (exchange, live, second, expected) in [
            (Done, Setup, Original, Next::Stands),
            (Done, Setup, Other, Next::Return),
            (Done, Other, Original, Next::Newer),
            (Done, Other, Other, Next::Keep(Beside::Saved)),
            (Done, Missing, Original, Next::Keep(Beside::Missing)),
            (Done, Missing, Other, Next::Keep(Beside::Missing)),
            // The displaced save has its name again.
            (Returned, Other, Setup, Next::Changed),
            // One more save came out instead of Setup's file.
            (Returned, Other, Other, Next::Keep(Beside::Saved)),
            (Returned, Missing, Other, Next::Keep(Beside::Missing)),
            // The second exchange failed, and there is no third.
            (Returned, Setup, Other, Next::Keep(Beside::Saved)),
            // The volume cannot exchange names.
            (Failed, Original, Setup, Next::Refused),
            // Saved, or deleted, just before that.
            (Failed, Other, Setup, Next::Changed),
            (Failed, Missing, Setup, Next::Changed),
            // It happened, whatever the system reported.
            (Failed, Setup, Original, Next::Stands),
            (Failed, Setup, Other, Next::Return),
            (Failed, Original, Other, Next::Keep(Beside::Kept)),
        ] {
            assert_eq!(
                after_exchange(exchange, live, second),
                expected,
                "{exchange:?} {live:?} {second:?}"
            );
        }
    }

    #[test]
    fn no_result_allows_the_deletion_of_a_file_that_is_not_proved() {
        let allows = |next, second| match next {
            // These two delete the second file only if it is the original,
            // and these two only if it is Setup's own.
            Next::Stands | Next::Newer => matches!(second, Found::Original | Found::Missing),
            Next::Changed | Next::Refused => matches!(second, Found::Setup | Found::Missing),
            Next::Return => second != Found::Missing,
            Next::Keep(_) => second != Found::Missing,
        };
        for live in EVERY {
            for second in EVERY {
                for exchange in [Exchange::Failed, Exchange::Done, Exchange::Returned] {
                    let next = after_exchange(exchange, live, second);
                    assert!(
                        allows(next, second),
                        "{exchange:?} {live:?} {second:?} {next:?}"
                    );
                    // A login shell may only follow a proved exchange.
                    assert!(next != Next::Stands || live == Found::Setup);
                    assert!(exchange != Exchange::Returned || next != Next::Return);
                }
                // Setup writes no file of its own here.
                if second == Found::Setup {
                    continue;
                }
                for moved in [false, true] {
                    let next = after_move(moved, live, second);
                    assert!(
                        allows(next, second),
                        "moved {moved} {live:?} {second:?} {next:?}"
                    );
                    assert!(moved || next != Next::Return, "{live:?} {second:?}");
                }
            }
        }
    }

    #[test]
    fn a_created_file_is_judged_after_it_moved_aside() {
        use Found::{Missing, Original, Other};
        for (moved, live, second, expected) in [
            (true, Missing, Original, Next::Stands),
            // A new file under the old name stays.
            (true, Other, Original, Next::Stands),
            (true, Missing, Other, Next::Return),
            (true, Other, Other, Next::Return),
            (false, Original, Missing, Next::Refused),
            (false, Other, Missing, Next::Changed),
            (false, Missing, Missing, Next::Stands),
            (false, Original, Other, Next::Keep(Beside::Kept)),
        ] {
            assert_eq!(
                after_move(moved, live, second),
                expected,
                "{moved} {live:?} {second:?}"
            );
        }
    }

    #[test]
    fn a_file_beside_the_startup_file_is_named_with_what_to_do() {
        let file = "/Users/me/.zprofile";
        let saved = "/Users/me/.zprofile was saved during Setup. Compare /Users/me/.zprofile and /Users/me/.zprofile.airk-new before making any changes.";
        let missing = "/Users/me/.zprofile is missing. Check /Users/me/.zprofile.airk-new before restoring it.";
        let kept = "Setup found /Users/me/.zprofile.airk-new and left it alone. Check it before changing /Users/me/.zprofile.";
        let error = anyhow::Error::from;
        for (beside, text) in [(Beside::Saved, saved), (Beside::Missing, missing)] {
            assert_eq!(
                not_edited(false, Shell::Profile, file, &error(beside)),
                text
            );
            assert_eq!(not_removed(file, &error(beside)), text);
        }
        assert_eq!(
            not_edited(true, Shell::Profile, file, &error(Beside::Kept)),
            format!(
                "{kept}\nTo make airk available in new Terminal windows, \
                 add this line to your login shell's startup file:\n  export PATH=\"$HOME/.local/bin:$PATH\""
            )
        );
        assert_eq!(
            not_removed(file, &error(Beside::Kept)),
            format!(
                "Setup left the AIRK command lines in {file} because it cannot be updated safely.\n{kept}"
            )
        );
        let changed = anyhow::anyhow!(CHANGED);
        assert!(
            not_edited(false, Shell::Profile, file, &changed).starts_with(
                "Setup left /Users/me/.zprofile unchanged because it changed during Setup.\n"
            )
        );
        assert_eq!(
            not_removed(file, &changed),
            "Setup left the AIRK command lines in /Users/me/.zprofile because it changed during Setup."
        );
    }

    #[test]
    fn the_wrapper_knows_the_sentences_it_follows() {
        let wrapper = include_str!("../../../../installers/unix-finish.sh.in");
        for sentence in [READY, ALREADY, FOREIGN] {
            assert!(wrapper.contains(&format!("'{sentence}'")), "{sentence}");
        }
    }

    #[test]
    fn removes_only_a_created_file_with_no_other_content() {
        let Change::Write(added) = append(None) else {
            panic!("append")
        };
        assert_eq!(subtract(&added), Change::Delete);
        let with_new_text = [added.as_slice(), b"# My notes\n"].concat();
        assert_eq!(
            subtract(&with_new_text),
            Change::Write(b"# My notes\n".to_vec())
        );
        let with_old_text = [b"# My notes\n".as_slice(), &added].concat();
        assert_eq!(
            subtract(&with_old_text),
            Change::Write(b"# My notes\n".to_vec())
        );
    }

    #[test]
    fn edited_and_duplicated_blocks_stay_and_legacy_blocks_are_not_owned() {
        let Change::Write(mut edited) = append(None) else {
            panic!("append")
        };
        let at = edited.iter().position(|byte| *byte == b'$').unwrap();
        edited[at] = b'X';
        assert_eq!(append(Some(&edited)), Change::Edited);
        assert_eq!(subtract(&edited), Change::Edited);
        let exact = Origin::Created.block(b"\n");
        assert!(!has_unproved_marker(&exact));
        assert!(has_unproved_marker(&edited));
        assert!(has_unproved_marker(
            &[b"# AIRK CLI PATH\n".as_slice(), &exact].concat()
        ));
        let duplicated = exact.repeat(2);
        assert_eq!(subtract(&duplicated), Change::Edited);
        assert_eq!(
            subtract(b"# AIRK CLI PATH\nsome older bytes\n"),
            Change::Keep
        );
    }
}
