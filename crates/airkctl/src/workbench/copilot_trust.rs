// SPDX-License-Identifier: Apache-2.0
//! Display-only steps for trusting a folder in Copilot (decision 81).
//!
//! Copilot asks "Confirm folder trust" only in its own terminal interface, so
//! Workbench cannot relay that choice. It explains the exact steps instead.
//! The command built here is shown and copied, never executed by Workbench.
use super::agent_feedback;
use std::path::Path;

/// The shell whose quoting rules the displayed command follows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Shell {
    PowerShell,
    Posix,
}

impl Shell {
    pub fn host() -> Self {
        if cfg!(windows) {
            Self::PowerShell
        } else {
            Self::Posix
        }
    }
}

const MAX_FOLDER_CHARS: usize = 900;
const MAX_STEP_CHARS: usize = 1024;

pub(super) const REMEMBER_STEP: &str = "When Copilot asks \"Confirm folder trust\", choose \"Yes, and remember this folder for future sessions\". Plain \"Yes\" lasts only for that session.";
pub(super) const RETRY_STEP: &str =
    "Exit Copilot, then select Retry in Workbench, or press Send again in the console.";
pub(super) const SIGN_IN_STEP: &str = "If Copilot asks you to sign in, sign in, then retry.";

/// Quotes `folder` for `shell` and returns the command that opens Copilot
/// there. Returns `None` when the folder cannot be shown as a safe, exact
/// command: control or invisible characters, characters the display screen
/// would alter, PowerShell's typographic single quotes, a relative POSIX path
/// or an overlong path.
pub(super) fn open_command(shell: Shell, folder: &str) -> Option<String> {
    if folder.is_empty()
        || folder.chars().count() > MAX_FOLDER_CHARS
        || folder.chars().any(char::is_control)
    {
        return None;
    }
    let command = match shell {
        // Inside a PowerShell single-quoted string only a single quote is
        // special, and it is escaped by doubling. PowerShell also treats the
        // typographic quotes U+2018..U+201B as single quotes; refuse those
        // rather than rely on their doubling.
        Shell::PowerShell => {
            if folder.chars().any(|c| matches!(c, '\u{2018}'..='\u{201b}')) {
                return None;
            }
            format!(
                "Set-Location -LiteralPath '{}'; copilot",
                folder.replace('\'', "''")
            )
        }
        // Inside POSIX single quotes nothing is special; a single quote ends
        // the string, so it is written as '\''.
        Shell::Posix => {
            if !folder.starts_with('/') {
                return None;
            }
            format!("cd '{}' && copilot", folder.replace('\'', "'\\''"))
        }
    };
    // The command must survive the decision 81 display screen unchanged, or
    // a copied command would differ from what the user reads.
    (agent_feedback::display(&command, MAX_STEP_CHARS) == command).then_some(command)
}

/// Steps and the display-only command for a Copilot folder trust refusal.
pub(super) struct TrustSteps {
    pub steps: Vec<String>,
    pub command: Option<String>,
}

impl TrustSteps {
    pub fn new(shell: Shell, cwd: &Path, sign_in: bool) -> Self {
        let command = cwd.to_str().and_then(|folder| open_command(shell, folder));
        let first = match (&command, shell) {
            (Some(_), Shell::PowerShell) => "Open PowerShell and run this command:".to_owned(),
            (Some(_), Shell::Posix) => "Open a terminal and run this command:".to_owned(),
            (None, _) => format!(
                "Open a terminal, change to the folder {}, and run copilot. Workbench cannot show a ready-to-run command because the folder name contains characters it cannot quote safely.",
                agent_feedback::display(&cwd.display().to_string(), 512)
            ),
        };
        let mut steps = vec![first, REMEMBER_STEP.to_owned(), RETRY_STEP.to_owned()];
        if sign_in {
            steps.push(SIGN_IN_STEP.to_owned());
        }
        Self {
            steps: steps
                .iter()
                .map(|step| agent_feedback::display(step, MAX_STEP_CHARS))
                .collect(),
            command,
        }
    }

    /// The same steps as one screened line, for readers without `steps`.
    pub fn recovery(&self) -> String {
        let text = self
            .steps
            .iter()
            .enumerate()
            .map(|(index, step)| match (index, &self.command) {
                (0, Some(command)) => format!("{}. {step} {command}", index + 1),
                _ => format!("{}. {step}", index + 1),
            })
            .collect::<Vec<_>>()
            .join(" ");
        agent_feedback::display(&text, 4096)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_paths_produce_the_exact_commands() {
        assert_eq!(
            open_command(Shell::PowerShell, r"C:\Projects\demo").as_deref(),
            Some(r"Set-Location -LiteralPath 'C:\Projects\demo'; copilot")
        );
        assert_eq!(
            open_command(Shell::Posix, "/home/user/demo").as_deref(),
            Some("cd '/home/user/demo' && copilot")
        );
    }

    #[test]
    fn special_characters_stay_inside_the_quotes() {
        let cases = [
            (
                r"C:\My Projects\demo",
                r"Set-Location -LiteralPath 'C:\My Projects\demo'; copilot",
                "/Users/me/My Projects/demo",
                "cd '/Users/me/My Projects/demo' && copilot",
            ),
            (
                r"C:\Users\o'neil\demo",
                r"Set-Location -LiteralPath 'C:\Users\o''neil\demo'; copilot",
                "/home/o'neil/demo",
                r"cd '/home/o'\''neil/demo' && copilot",
            ),
            (
                r"C:\work\$HOME\demo",
                r"Set-Location -LiteralPath 'C:\work\$HOME\demo'; copilot",
                "/work/$HOME/demo",
                "cd '/work/$HOME/demo' && copilot",
            ),
            (
                r"C:\work\a`b\demo",
                r"Set-Location -LiteralPath 'C:\work\a`b\demo'; copilot",
                "/work/a`b/demo",
                "cd '/work/a`b/demo' && copilot",
            ),
            (
                r"C:\x\'; Remove-Item -Recurse C:\ ;'",
                r"Set-Location -LiteralPath 'C:\x\''; Remove-Item -Recurse C:\ ;'''; copilot",
                "/x/'; rm -rf / ;'",
                r"cd '/x/'\''; rm -rf / ;'\''' && copilot",
            ),
        ];
        for (windows, windows_command, posix, posix_command) in cases {
            assert_eq!(
                open_command(Shell::PowerShell, windows).as_deref(),
                Some(windows_command)
            );
            assert_eq!(
                open_command(Shell::Posix, posix).as_deref(),
                Some(posix_command)
            );
        }
    }

    #[test]
    fn unsafe_folders_refuse_to_render_a_command() {
        for folder in [
            "",
            "C:\\work\nRemove-Item C:\\",
            "C:\\work\r\\demo",
            "C:\\work\u{1b}[2J",
            "C:\\work\u{202e}cod",
            "C:\\work\\o\u{2019}neil",
            "C:\\work\\o\u{2018}neil",
        ] {
            assert_eq!(open_command(Shell::PowerShell, folder), None, "{folder:?}");
        }
        for folder in [
            "",
            "relative/demo",
            "/work\n rm -rf /",
            "/work\u{0}demo",
            "/work/\u{200b}demo",
        ] {
            assert_eq!(open_command(Shell::Posix, folder), None, "{folder:?}");
        }
        let long = format!("/{}", "a".repeat(MAX_FOLDER_CHARS));
        assert_eq!(open_command(Shell::Posix, &long), None);
    }

    #[test]
    fn refusal_falls_back_to_a_plain_instruction() {
        let steps = TrustSteps::new(Shell::Posix, Path::new("/work\nrm -rf /"), false);
        assert_eq!(steps.command, None);
        assert_eq!(
            steps.steps,
            [
                "Open a terminal, change to the folder /workrm -rf /, and run copilot. Workbench cannot show a ready-to-run command because the folder name contains characters it cannot quote safely.",
                "When Copilot asks \"Confirm folder trust\", choose \"Yes, and remember this folder for future sessions\". Plain \"Yes\" lasts only for that session.",
                "Exit Copilot, then select Retry in Workbench, or press Send again in the console.",
            ]
        );
    }

    #[test]
    fn folder_trust_and_neutral_steps_are_fixed() {
        let trust = TrustSteps::new(Shell::PowerShell, Path::new(r"C:\Projects\demo"), false);
        assert_eq!(
            trust.command.as_deref(),
            Some(r"Set-Location -LiteralPath 'C:\Projects\demo'; copilot")
        );
        assert_eq!(
            trust.recovery(),
            r#"1. Open PowerShell and run this command: Set-Location -LiteralPath 'C:\Projects\demo'; copilot 2. When Copilot asks "Confirm folder trust", choose "Yes, and remember this folder for future sessions". Plain "Yes" lasts only for that session. 3. Exit Copilot, then select Retry in Workbench, or press Send again in the console."#
        );
        let neutral = TrustSteps::new(Shell::Posix, Path::new("/home/user/demo"), true);
        assert_eq!(
            neutral.steps,
            [
                "Open a terminal and run this command:",
                "When Copilot asks \"Confirm folder trust\", choose \"Yes, and remember this folder for future sessions\". Plain \"Yes\" lasts only for that session.",
                "Exit Copilot, then select Retry in Workbench, or press Send again in the console.",
                "If Copilot asks you to sign in, sign in, then retry.",
            ]
        );
        assert_eq!(
            neutral.command.as_deref(),
            Some("cd '/home/user/demo' && copilot")
        );
    }
}
