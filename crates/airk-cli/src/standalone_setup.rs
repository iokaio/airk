// SPDX-License-Identifier: Apache-2.0
//! Standalone installation and uninstall through the native owners. The
//! interim setup enrollment (scope review, reviewed grant, connection and
//! client launch) was removed with the credential (local trust plan B):
//! agents connect with `airk agents connect`, which writes the endpoint
//! URL only.
use airk_core::identity::{Sha256Digest, framed_digest};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
};

pub trait SetupPrompt {
    fn interactive(&self) -> bool;
    fn message(&mut self, text: &str) -> Result<()>;
    fn answer(&mut self, text: &str) -> Result<String>;
}

pub struct Terminal;
impl SetupPrompt for Terminal {
    fn interactive(&self) -> bool {
        io::stdin().is_terminal()
    }
    fn message(&mut self, text: &str) -> Result<()> {
        writeln!(io::stderr().lock(), "{text}")?;
        Ok(())
    }
    fn answer(&mut self, text: &str) -> Result<String> {
        ensure!(
            self.interactive(),
            "interactive setup needs a terminal; supply --yes"
        );
        let mut output = io::stderr().lock();
        write!(output, "{text} ")?;
        output.flush()?;
        drop(output);
        let mut line = String::new();
        ensure!(
            io::stdin().read_line(&mut line)? > 0,
            "setup cancelled at end of input"
        );
        ensure!(line.len() <= 16 * 1024, "setup answer exceeds bound");
        Ok(line.trim().to_owned())
    }
}

fn confirm(prompt: &mut impl SetupPrompt, yes: bool, text: &str) -> Result<()> {
    prompt.message(text)?;
    ensure!(
        yes || prompt.answer("Continue? [y/N]")?.eq_ignore_ascii_case("y"),
        "setup cancelled; no requested change was submitted"
    );
    Ok(())
}

pub fn installation(explicit: Option<&Path>) -> Result<PathBuf> {
    explicit
        .map(Path::to_path_buf)
        .map_or_else(crate::runtime_install::default_install_root, Ok)
}

/// The exact instruction for agents that referenced a replaced installation.
pub fn reconnect_instruction(client_references: &Value, installed_cli: Option<&Path>) -> String {
    let command =
        installed_cli.map_or_else(|| "airk".to_owned(), |cli| format!("\"{}\"", cli.display()));
    format!(
        "Reconnect every coding agent that used the replaced installation: an agent entry that starts one of {} or connects to {} no longer works. Run airk agents connect --client claude (or codex or vscode) from the agent's working folder, or airk agents repair to rewrite existing entries; the installed {command} needs no agent setup of its own. In VS Code, run AIRK: Reconnect Coding Agents… from the Command Palette.",
        client_references["executables"],
        client_references["http_endpoint"]
            .as_str()
            .unwrap_or("no saved HTTPS endpoint"),
    )
}

struct ReviewedReplacement<'a> {
    root: &'a Path,
    operation: String,
    required: bool,
    observation: Value,
}

impl<'a> ReviewedReplacement<'a> {
    fn new(root: &'a Path, approved: &str) -> Result<Self> {
        let operation = match crate::runtime_install::pending_replacement_operation(root, approved)?
        {
            Some(operation) => operation,
            None => framed_digest(
                b"airk/standalone-reinstall/1",
                &[airk_kernel::service_broker::new_instance_id()?.as_bytes()],
            )
            .to_string(),
        };
        let (required, observation) =
            crate::runtime_install::replacement_plan(root, approved, Some(&operation), None)?;
        Ok(Self {
            root,
            operation,
            required,
            observation,
        })
    }

    fn apply(&self, approved: &str) -> Result<Value> {
        let expected = self.observation["expected_predecessor"]
            .as_str()
            .context("replacement plan did not disclose its predecessor identity")?;
        crate::runtime_install::replacement::apply_expected(
            self.root,
            approved,
            Some(&self.operation),
            None,
            Some(expected),
        )
    }
}

fn historical_installation() -> Result<PathBuf> {
    Ok(airk_host::user_paths::UserPaths::historical(
        crate::runtime_install::RuntimeChannel::Stable,
    )?
    .install)
}

/// Install the exact reviewed payload after settling any owned predecessor.
/// The predecessor's receipt remains available for agent reconnection.
pub async fn install_payload(
    install: &Path,
    default_placement: bool,
    source: &Path,
    approved: &str,
    yes: bool,
    prompt: &mut impl SetupPrompt,
) -> Result<Option<Value>> {
    approved.parse::<Sha256Digest>()?;
    ensure!(
        crate::runtime_pair::digest_file(&source.join(crate::install_files::main_name()))?
            == crate::runtime_pair::current_executable_sha256()?,
        "run setup using the reviewed payload's own AIRK executable before installing it"
    );
    let destination = ReviewedReplacement::new(install, approved)?;
    let historical_root = default_placement
        .then(historical_installation)
        .transpose()?;
    let historical = historical_root
        .as_deref()
        .filter(|root| *root != install)
        .map(|root| ReviewedReplacement::new(root, approved))
        .transpose()?
        .filter(|plan| plan.required);
    ensure!(
        historical.is_none() || !destination.required,
        "replacement_required: complete separate owned removals of both existing AIRK installations before setup"
    );
    let prior = historical
        .as_ref()
        .or(destination.required.then_some(&destination));
    let message = if let Some(prior) = prior {
        format!(
            "Install the reviewed AIRK payload at {} after removing the earlier installation and its owned local data at {}? Source files stay in place. Reconnect agents using these previous references afterwards: {}",
            install.display(),
            prior.observation["locations"],
            prior.observation["client_references"]
        )
    } else {
        format!(
            "Install the reviewed AIRK payload {approved} at {}?",
            install.display()
        )
    };
    confirm(prompt, yes, &message)?;
    let mut replaced = historical
        .as_ref()
        .map(|plan| plan.apply(approved))
        .transpose()?;
    let receipt = destination.apply(approved)?;
    if receipt["plan"]["reason"] == "installation_already_replaced" {
        return Ok(replaced);
    }
    if destination.required {
        replaced = Some(receipt);
    }
    if let Some(residue) = replaced
        .as_ref()
        .and_then(|receipt| receipt["residue"].as_array())
        .filter(|residue| !residue.is_empty())
    {
        prompt.message(&format!(
            "Replacement left residue to review: {}",
            Value::Array(residue.clone())
        ))?;
    }

    crate::runtime_install::stage(
        source,
        install,
        approved,
        crate::runtime_install::VerificationBasis::TrustedDistribution,
    )?;
    crate::runtime_install::activate_fresh(install, approved).await?;
    match crate::runtime_commands::install_login_startup(install).await {
        Ok(_) => prompt.message("AIRK starts automatically when you sign in.")?,
        Err(error) => prompt.message(&format!(
            "AIRK could not register login startup, so the service starts on demand: {error:#}"
        ))?,
    }
    Ok(replaced)
}

pub async fn uninstall(
    install: Option<&Path>,
    yes: bool,
    prompt: &mut impl SetupPrompt,
) -> Result<()> {
    let install = installation(install)?;
    confirm(
        prompt,
        yes,
        &format!(
            "Uninstall AIRK from {}? Native uninstall stops owned processes and removes owned runtime files; indexed source files and index data are preserved.",
            install.display()
        ),
    )?;
    let receipt = crate::runtime_install::uninstall_receipt(&install).await?;
    serde_json::to_writer_pretty(io::stdout().lock(), &receipt)?;
    writeln!(io::stdout().lock())?;
    require_completed_uninstall(&receipt)
}

fn require_completed_uninstall(receipt: &Value) -> Result<()> {
    ensure!(
        receipt.get("uninstalled").and_then(Value::as_bool) == Some(true),
        "native uninstall is incomplete; preserve the installer and its uninstall entry, then resume native uninstall using the complete receipt above"
    );
    Ok(())
}

#[cfg(test)]
mod tests;
