// SPDX-License-Identifier: Apache-2.0
//! Foreground terminal adapter for the W4-owning Workbench broker.

use super::{ErrorLine, Incarnation, Outcome, Request, Scope, invalid_owner_reply, owner_error};
use crate::{contract::workbench_owner::WorkbenchOwnerKind, workbench::broker::Broker};
use std::{
    io::IsTerminal,
    time::{Duration, Instant},
};

pub(super) struct Owner {
    broker: Broker,
    pub owner_id: Incarnation,
    renew_at: Instant,
    #[cfg(all(test, windows))]
    pub(super) fixture_exchange: Option<Box<dyn FnMut(Request) -> Outcome + Send>>,
}

impl Owner {
    #[cfg(all(windows, test))]
    pub(super) fn fixture(owner_id: Incarnation, renew_at: Instant) -> Self {
        Self {
            broker: Broker::default(),
            owner_id,
            renew_at,
            fixture_exchange: None,
        }
    }

    pub fn open(scope: &Scope) -> Result<Self, ErrorLine> {
        let mut owner = Self {
            broker: Broker::default(),
            owner_id: Incarnation::from_bytes([0; 16]),
            renew_at: Instant::now(),
            #[cfg(all(test, windows))]
            fixture_exchange: None,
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
            return Err(invalid_owner_reply());
        };
        owner.owner_id = owner_id;
        owner.schedule_renew();
        Ok(owner)
    }

    fn request(&mut self, scope: &Scope, request: Request) -> Outcome {
        #[cfg(all(test, windows))]
        if let Some(exchange) = &mut self.fixture_exchange {
            return exchange(request);
        }
        self.broker.request(
            &scope.authority(),
            WorkbenchOwnerKind::TerminalConsole,
            request,
            || std::io::stdin().is_terminal(),
        )
    }

    pub fn exchange(&mut self, scope: &Scope, request: Request) -> Result<Outcome, ErrorLine> {
        match self.request(scope, request) {
            Outcome::Refused { code, .. } if code == "workbench_owner_closed" => {
                Err(super::channel_lost())
            }
            Outcome::Refused { code, retryable } => {
                let mut error = owner_error(&code, crate::workbench::owner_refusal_message(&code));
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
            match self.exchange(scope, Request::RenewOwner {}) {
                Ok(Outcome::OwnerRenewed { lease_ms: 30_000 }) => self.schedule_renew(),
                Ok(_) => return Err(invalid_owner_reply()),
                Err(error) => {
                    if matches!(
                        error.code.as_str(),
                        crate::workbench::broker::BUSY | crate::workbench::broker::CAPACITY
                    ) {
                        self.renew_at = Instant::now() + Duration::from_secs(1);
                    }
                    return Err(error);
                }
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
