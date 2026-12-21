// SPDX-License-Identifier: Apache-2.0
//! The private processes of the agent host. T03c removes them with the host.
use super::{Context, fail};
use crate::{
    contract::{ErrorLine, ExitClass},
    workbench::Command,
};

pub(super) fn enter(cx: &mut Context, command: &Command) -> u8 {
    match command {
        Command::OwnerStdio => crate::workbench::open(),
        Command::ChildMcp | Command::EvidenceMcp => fail(
            cx,
            &ErrorLine::new(
                ExitClass::UnsupportedCapability,
                "workbench_terminal_owner_unavailable",
                false,
                "Workbench agent turns have been retired. Use airk search to read an index or airk help to read the release guides.",
            ),
        ),
    }
}
