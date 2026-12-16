// SPDX-License-Identifier: Apache-2.0
//! Foreground terminal adapter for the W4-owning Workbench broker.

use super::{ErrorLine, Incarnation, Outcome, Request, Scope, invalid_owner_reply, owner_error};
use crate::{contract::workbench_owner::WorkbenchOwnerKind, workbench::broker::Broker};
use std::{io::IsTerminal, time::Duration};

pub(super) struct Owner {
    broker: Broker,
    pub owner_id: Incarnation,
    renewal: Option<crate::workbench::window::LeaseRenewal>,
    #[cfg(all(test, windows))]
    pub(super) fixture_exchange: Option<Box<dyn FnMut(Request) -> Outcome + Send>>,
}

pub(super) fn greeting_error(error: ErrorLine) -> ErrorLine {
    if error.code == "workbench_terminal_owner_lost" {
        return owner_error(
            "workbench_owner_closed",
            "The local Workbench process closed before it was ready. Run airk workbench in a new terminal. If this happens again, reinstall AIRK.",
        );
    }
    error
}

impl Owner {
    #[cfg(all(windows, test))]
    pub(super) fn fixture(owner_id: Incarnation) -> Self {
        Self {
            broker: Broker::default(),
            owner_id,
            renewal: None,
            fixture_exchange: None,
        }
    }

    pub fn open(scope: &Scope) -> Result<Self, ErrorLine> {
        let mut owner = Self {
            broker: Broker::default(),
            owner_id: Incarnation::from_bytes([0; 16]),
            renewal: None,
            #[cfg(all(test, windows))]
            fixture_exchange: None,
        };
        let Outcome::Hello {
            protocol: 1,
            owner_id,
            lease_ms: 30_000,
        } = owner
            .exchange(
                scope,
                Request::Hello {
                    protocol: 1,
                    owner_kind: WorkbenchOwnerKind::TerminalConsole,
                },
            )
            .map_err(greeting_error)?
        else {
            return Err(invalid_owner_reply());
        };
        owner.owner_id = owner_id;
        let renewals = owner.broker.renewals.clone();
        let authority = scope.authority();
        let (epoch, generation) = (authority.epoch, authority.generation);
        let period = Duration::from_secs(8);
        owner.renewal = Some(crate::workbench::window::LeaseRenewal::schedule(
            "airk-workbench-owner",
            period,
            |error| {
                matches!(
                    error.code.as_str(),
                    crate::workbench::broker::BUSY | crate::workbench::broker::CAPACITY
                )
                .then_some(Duration::from_secs(1))
            },
            move || match renewals.renew(epoch, generation, || std::io::stdin().is_terminal()) {
                Outcome::OwnerRenewed { lease_ms: 30_000 } => Ok(period),
                Outcome::Refused { code, retryable } => {
                    let mut error = if code == "workbench_owner_closed" {
                        super::channel_lost()
                    } else {
                        owner_error(&code, crate::workbench::owner_refusal_message(&code))
                    };
                    error.retryable = retryable;
                    Err(error)
                }
                _ => Err(invalid_owner_reply()),
            },
        )?);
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

    pub fn check_renewal(&self) -> Result<(), ErrorLine> {
        self.renewal
            .as_ref()
            .map_or(Ok(()), crate::workbench::window::LeaseRenewal::check)
    }

    pub fn close(&mut self, scope: &Scope) {
        drop(self.renewal.take());
        let _ = self.exchange(scope, Request::CloseOwner {});
        self.broker.close();
    }
}
