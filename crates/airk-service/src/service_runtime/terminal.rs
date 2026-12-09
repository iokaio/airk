// SPDX-License-Identifier: Apache-2.0
//! Safe terminal details for the resident service log.
use anyhow::{Context, Result};

#[derive(Clone, Copy, Debug)]
pub(super) enum Failure {
    Startup,
    ControlBind,
    HttpStart,
    HttpMaintenance,
    HttpOwner,
    ControlAccept,
    Signal,
    Drain,
}

impl Failure {
    fn detail(self) -> (&'static str, &'static str) {
        match self {
            Self::Startup => (
                "service_runtime_start",
                "The service runtime could not initialize.",
            ),
            Self::ControlBind => (
                "service_control_bind",
                "The service could not open its local control listener.",
            ),
            Self::HttpStart => (
                "service_http_start",
                "The service HTTP endpoint could not initialize.",
            ),
            Self::HttpMaintenance => (
                "service_http_maintenance",
                "Maintenance of the service HTTP endpoint failed.",
            ),
            Self::HttpOwner => (
                "service_http_owner_exit",
                "The service HTTP endpoint ended before shutdown.",
            ),
            Self::ControlAccept => (
                "service_control_accept",
                "The service control listener could not accept a connection.",
            ),
            Self::Signal => (
                "service_signal_wait",
                "The service could not watch for the shutdown signal.",
            ),
            Self::Drain => (
                "service_shutdown_failed",
                "The service could not finish draining.",
            ),
        }
    }

    pub(super) fn join(self, result: Result<Result<()>, tokio::task::JoinError>) -> Result<()> {
        result.context(self)?.context(self)
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.detail().1)
    }
}

impl std::error::Error for Failure {}

pub(super) fn record(log: &airk_host::service_logs::Log, result: Result<()>) -> Result<()> {
    let detail = result.as_ref().err().map(|error| {
        if let Some(refusal) =
            error.downcast_ref::<airk_store::service::registry::RegistryWalRefusal>()
        {
            return (refusal.code(), refusal.to_string());
        }
        let (code, message) = error
            .downcast_ref::<Failure>()
            .copied()
            .unwrap_or(Failure::Startup)
            .detail();
        let message = match error
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::raw_os_error)
        {
            Some(number) => format!("{message} OS error {number}."),
            None => message.to_owned(),
        };
        (code, message)
    });
    if let Err(error) = log.finish_resident(
        detail
            .as_ref()
            .map(|(code, message)| (*code, message.as_str())),
    ) {
        eprintln!("service_terminal_record_unavailable: {error}");
    }
    result
}
