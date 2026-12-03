// SPDX-License-Identifier: Apache-2.0
//! Recording opt-outs for the same directory used to admit a hook receipt.

use crate::{service_runtime::agent_hooks, workbench_records::binding::RecordingReceipt};
use airk_core::agent_assist::{
    locate,
    settings::{self, AssistSettings},
};
use std::{future::Future, path::Path, sync::Arc};

pub(super) fn enabled(control: &Path, receipt: &RecordingReceipt<'_>) -> bool {
    let Some(store) = settings::store() else {
        return false;
    };
    enabled_with(control, receipt, |profile, cwd| {
        store.resolve(profile, Some(cwd)).settings
    })
}

fn enabled_with(
    control: &Path,
    receipt: &RecordingReceipt<'_>,
    resolve: impl Fn(Option<&str>, &str) -> Arc<AssistSettings>,
) -> bool {
    let Some(cwd) = receipt.cwd().to_str() else {
        return false;
    };
    // Remove Windows verbatim prefixes before repository matching, including UNC paths.
    let canonical = locate::normalize(cwd, cfg!(windows));
    let event = receipt.event();
    let silent = agent_hooks::silent_folders(control);
    [canonical.as_str(), event.cwd.as_str()]
        .into_iter()
        .all(|path| {
            !locate::silenced(&silent, path, cfg!(windows))
                && agent_hooks::event_enabled(
                    &resolve(event.profile.as_deref(), path),
                    &event.event,
                )
        })
}

pub(super) async fn check_membership(
    permitted: impl Fn() -> bool,
    membership: impl Future<Output = bool>,
) -> bool {
    permitted() && membership.await && permitted()
}

#[cfg(all(test, windows))]
mod tests;
