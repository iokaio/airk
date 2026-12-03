// SPDX-License-Identifier: Apache-2.0
//! Foreground terminal adapter for the W4-owning Workbench broker.

use super::{ErrorLine, Incarnation, Outcome, Request, Scope, owner_error};
use crate::{contract::workbench_owner::WorkbenchOwnerKind, workbench::broker::Broker};
use std::{
    io::IsTerminal,
    time::{Duration, Instant},
};

pub(super) struct Owner {
    broker: Broker,
    pub owner_id: Incarnation,
    renew_at: Instant,
}

impl Owner {
    #[cfg(test)]
    pub(super) fn fixture(owner_id: Incarnation, renew_at: Instant) -> Self {
        Self {
            broker: Broker::default(),
            owner_id,
            renew_at,
        }
    }

    pub fn open(scope: &Scope) -> Result<Self, ErrorLine> {
        let mut owner = Self {
            broker: Broker::default(),
            owner_id: Incarnation::from_bytes([0; 16]),
            renew_at: Instant::now(),
        };
        let Outcome::Hello {
            protocol: 1,
            owner_id,
            lease_ms: 30_000,
        } = owner.exchange(
            scope,
            Request::Hello {
                protocol: 1,
                owner_kind: WorkbenchOwnerKind::TerminalConsole,
            },
        )?
        else {
            return Err(owner_lost());
        };
        owner.owner_id = owner_id;
        owner.schedule_renew();
        Ok(owner)
    }

    pub fn exchange(&mut self, scope: &Scope, request: Request) -> Result<Outcome, ErrorLine> {
        match self.broker.request(
            &scope.authority(),
            WorkbenchOwnerKind::TerminalConsole,
            request,
            || std::io::stdin().is_terminal(),
        ) {
            Outcome::Refused { code, .. } if code == "workbench_owner_closed" => Err(owner_lost()),
            Outcome::Refused { code, retryable } => {
                let mut error = owner_error(&code, &code);
                error.retryable = retryable;
                Err(error)
            }
            outcome => Ok(outcome),
        }
    }

    pub fn take_recording_refusal(&mut self) -> Option<airk_ipc::workbench_recording::Code> {
        self.broker.take_recording_refusal()
    }

    pub fn renew(&mut self, scope: &Scope) -> Result<(), ErrorLine> {
        if Instant::now() >= self.renew_at {
            match self.exchange(scope, Request::RenewOwner {})? {
                Outcome::OwnerRenewed { lease_ms: 30_000 } => self.schedule_renew(),
                _ => return Err(owner_lost()),
            }
        }
        Ok(())
    }

    pub fn close(&mut self, scope: &Scope) {
        let _ = self.exchange(scope, Request::CloseOwner {});
        self.broker.close();
    }

    fn schedule_renew(&mut self) {
        self.renew_at = Instant::now() + Duration::from_secs(8);
    }
}

pub(super) fn owner_lost() -> ErrorLine {
    owner_error(
        "workbench_terminal_owner_lost",
        "The verified terminal owner channel closed.",
    )
}
