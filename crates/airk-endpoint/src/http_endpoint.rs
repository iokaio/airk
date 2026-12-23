// SPDX-License-Identifier: Apache-2.0
//! Owner-private endpoint metadata of the loopback HTTP listener, and the
//! removal of what older installations left: the credential ledger (local
//! trust plan B) and the HTTPS identity and OS trust (local trust plan C,
//! `legacy_trust`).
use airk_core::{identity::Incarnation, service_http::PREFERRED_HTTP_PORT};
use anyhow::Result;

use std::{
    io,
    net::{Ipv4Addr, TcpListener},
    path::Path,
};

pub mod legacy_trust;
mod metadata;
pub mod retired_credentials;
pub use metadata::{load_descriptor, load_saved, publish_descriptor};

pub use airk_core::service_http_credentials::InstallationBinding;

/// The binding belongs to the current user.
pub(crate) fn validate_binding(binding: &InstallationBinding) -> Result<()> {
    binding.require_user(&crate::local_ipc::current_user()?)
}

/// Reconstruct from the verified native control root, not from untrusted JSON.
pub fn installation_binding(control: &Path, namespace: Incarnation) -> Result<InstallationBinding> {
    airk_host::install_layout::validate_control_root(control)?;
    let control = control.canonicalize()?;
    let user = crate::local_ipc::current_user()?;
    InstallationBinding::derive(&control, &user, namespace)
}

/// The URL of the saved endpoint record of the installation at `control`
/// (an older `https://` URL for a legacy record), read against its existing
/// native namespace without starting a service or creating anything. `None`
/// when no record exists.
pub fn saved_endpoint_url(control: &Path) -> Result<Option<String>> {
    let registry = airk_store::service::registry::ServiceRegistry::open_saved(control)?;
    let binding = installation_binding(control, registry.incarnation()?)?;
    Ok(load_saved(&control.join("http-1"), &binding)?.map(|value| value.url()))
}

/// The socket remains owned throughout publication and conversion to async I/O.
pub struct BoundEndpoint(TcpListener);
impl BoundEndpoint {
    pub fn bind(saved_port: Option<u16>) -> io::Result<Self> {
        bind_listener(saved_port, TcpListener::bind).map(Self)
    }
    pub fn port(&self) -> io::Result<u16> {
        Ok(self.0.local_addr()?.port())
    }
    pub fn into_tokio(self) -> io::Result<tokio::net::TcpListener> {
        self.0.set_nonblocking(true)?;
        tokio::net::TcpListener::from_std(self.0)
    }
}

fn bind_listener<T>(
    saved_port: Option<u16>,
    mut bind: impl FnMut((Ipv4Addr, u16)) -> io::Result<T>,
) -> io::Result<T> {
    let port = saved_port.unwrap_or(PREFERRED_HTTP_PORT);
    if port == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid saved HTTP port",
        ));
    }
    match bind((Ipv4Addr::LOCALHOST, port)) {
        Err(error) if unavailable_port(&error) => bind((Ipv4Addr::LOCALHOST, 0)),
        result => result,
    }
}

fn unavailable_port(error: &io::Error) -> bool {
    #[cfg(windows)]
    {
        // Winsock can refuse an excluded or exclusively bound port with WSAEACCES.
        const WSAEACCES: i32 = 10013;
        if error.raw_os_error() == Some(WSAEACCES) {
            return true;
        }
    }
    error.kind() == io::ErrorKind::AddrInUse
}

/// Moved to `airk-ipc` (U90) so `airk` keeps the same owner-private records.
pub use airk_ipc::private_record::read_private;
use airk_ipc::private_record::write_private;

#[cfg(test)]
mod tests;
