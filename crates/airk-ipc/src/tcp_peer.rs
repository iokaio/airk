// SPDX-License-Identifier: Apache-2.0
//! Native loopback TCP peer observations. The observer can check either end
//! of a connection, so a caller can verify a listener before writing secrets.
use std::{
    net::{SocketAddr, SocketAddrV4},
    num::NonZeroU64,
};
#[cfg(windows)]
mod windows;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Account {
    Same,
    Foreign,
    Unavailable,
}

/// Inspect the owning account of the socket oriented from peer to local.
pub fn account(peer: SocketAddr, local: SocketAddr) -> Account {
    match observe(peer, local) {
        Some(true) => Account::Same,
        Some(false) => Account::Foreign,
        None => Account::Unavailable,
    }
}

#[cfg(windows)]
fn observe(peer: SocketAddr, local: SocketAddr) -> Option<bool> {
    let pid = windows_owner_pid(&tcp_table()?, v4(peer)?, v4(local)?)?;
    Some(crate::endpoint::process_user(pid).ok()? == crate::endpoint::current_user().ok()?)
}

#[cfg(target_os = "linux")]
fn observe(peer: SocketAddr, local: SocketAddr) -> Option<bool> {
    let (uid, _) = linux_observe(v4(peer)?, v4(local)?)?;
    // SAFETY: scalar syscall with no pointers.
    Some(uid == unsafe { libc::geteuid() })
}

#[cfg(target_os = "macos")]
fn observe(peer: SocketAddr, local: SocketAddr) -> Option<bool> {
    let (peer, local) = (v4(peer)?, v4(local)?);
    // SAFETY: scalar syscall with no pointers.
    let uid = unsafe { libc::geteuid() };
    macos_found_among(macos::own_tcp_sockets(uid)?, peer, local)
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn observe(_: SocketAddr, _: SocketAddr) -> Option<bool> {
    None
}

/// Recheck the concrete socket after taking an initial ownership observation.
/// Both callers hold their accepted or connected TCP end across this operation.
pub fn recheck(peer: SocketAddr, local: SocketAddr) -> bool {
    if !peer.ip().is_loopback()
        || !local.ip().is_loopback()
        || peer.port() == 0
        || local.port() == 0
    {
        return false;
    }
    #[cfg(windows)]
    return windows::Process::observe(peer, local).is_some_and(|process| process.live());
    #[cfg(target_os = "linux")]
    return linux_recheck(peer, local).unwrap_or(false);
    #[cfg(target_os = "macos")]
    return macos::recheck(peer, local).unwrap_or(false);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    false
}

#[cfg(target_os = "linux")]
fn linux_observe(peer: SocketAddrV4, local: SocketAddrV4) -> Option<(u32, NonZeroU64)> {
    use std::io::Read;
    const MAX_TABLE_BYTES: usize = 64 << 20;
    let mut table = String::new();
    std::fs::File::open("/proc/net/tcp")
        .ok()?
        .take(MAX_TABLE_BYTES as u64 + 1)
        .read_to_string(&mut table)
        .ok()?;
    if table.len() > MAX_TABLE_BYTES {
        return None;
    }
    linux_tcp_owner(&table, peer, local)
}

#[cfg(target_os = "linux")]
fn linux_recheck(peer: SocketAddr, local: SocketAddr) -> Option<bool> {
    let (peer, local) = (v4(peer)?, v4(local)?);
    let (uid, inode) = linux_observe(peer, local)?;
    // SAFETY: scalar syscall with no pointers.
    Some(uid == unsafe { libc::geteuid() } && linux_observe(peer, local) == Some((uid, inode)))
}

pub fn v4(address: SocketAddr) -> Option<SocketAddrV4> {
    match address {
        SocketAddr::V4(address) => Some(address),
        SocketAddr::V6(_) => None,
    }
}

/// The owning PID of the row whose local end is `client` and remote end is
/// `server`, in a `MIB_TCPTABLE_OWNERPID` buffer: `dwNumEntries`, then rows
/// of six `u32`s (state, local address, local port, remote address, remote
/// port, PID). Addresses are network-order bytes; ports are the first two
/// bytes of their field in network order.
pub fn windows_owner_pid(table: &[u8], client: SocketAddrV4, server: SocketAddrV4) -> Option<u32> {
    let word =
        |offset: usize| -> Option<[u8; 4]> { table.get(offset..offset + 4)?.try_into().ok() };
    let entries = u32::from_ne_bytes(word(0)?) as usize;
    let mut found = None;
    for index in 0..entries {
        let row = 4 + index * 24;
        let (Some(local), Some(local_port), Some(remote), Some(remote_port), Some(pid)) = (
            word(row + 4),
            word(row + 8),
            word(row + 12),
            word(row + 16),
            word(row + 20),
        ) else {
            return None;
        };
        let port = |field: [u8; 4]| u16::from_be_bytes([field[0], field[1]]);
        if local == client.ip().octets()
            && port(local_port) == client.port()
            && remote == server.ip().octets()
            && port(remote_port) == server.port()
        {
            // Two rows for one 4-tuple cannot name one owner: fail closed.
            if found.is_some() {
                return None;
            }
            found = Some(u32::from_ne_bytes(pid));
        }
    }
    found
}

/// The `uid` of the `/proc/net/tcp` row whose local end is `client` and
/// remote end is `server`. Addresses are the host-order hex of the
/// network-order address; ports are plain hex.
pub fn linux_peer_uid(table: &str, client: SocketAddrV4, server: SocketAddrV4) -> Option<u32> {
    linux_tcp_owner(table, client, server).map(|(uid, _)| uid)
}

fn linux_tcp_owner(
    table: &str,
    client: SocketAddrV4,
    server: SocketAddrV4,
) -> Option<(u32, NonZeroU64)> {
    let end = |text: &str| -> Option<SocketAddrV4> {
        let (address, port) = text.split_once(':')?;
        let address = u32::from_str_radix(address, 16).ok()?.to_ne_bytes();
        let port = u16::from_str_radix(port, 16).ok()?;
        Some(SocketAddrV4::new(address.into(), port))
    };
    let mut found = None;
    for line in table.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let (Some(local), Some(remote), Some(uid)) = (fields.get(1), fields.get(2), fields.get(7))
        else {
            continue;
        };
        if end(local) == Some(client) && end(remote) == Some(server) {
            if found.is_some() {
                return None;
            }
            found = Some((uid.parse::<u32>().ok()?, fields.get(9)?.parse().ok()?));
        }
    }
    found
}

/// The IPv4 TCP table with owning PIDs, as raw bytes.
#[cfg(windows)]
fn tcp_table() -> Option<Vec<u8>> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, TCP_TABLE_OWNER_PID_ALL,
    };
    const AF_INET: u32 = 2;
    const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
    let mut size: u32 = 4096;
    for _ in 0..4 {
        let mut buffer = vec![0u32; (size as usize).div_ceil(4)];
        let mut length = u32::try_from(buffer.len() * 4).ok()?;
        // SAFETY: the buffer is writable, 4-byte aligned and `length` bytes
        // long; the size pointer and scalar arguments live for the call.
        let status = unsafe {
            GetExtendedTcpTable(
                buffer.as_mut_ptr().cast(),
                &mut length,
                0,
                AF_INET,
                TCP_TABLE_OWNER_PID_ALL,
                0,
            )
        };
        if status == 0 {
            return Some(buffer.iter().flat_map(|word| word.to_ne_bytes()).collect());
        }
        if status != ERROR_INSUFFICIENT_BUFFER {
            return None;
        }
        // The table can grow between calls; leave room for new rows.
        size = length.checked_add(4096)?;
    }
    None
}

#[cfg(target_os = "macos")]
mod macos;

/// The IPv4 endpoints of one TCP socket held by a process of the service's
/// own effective uid (macOS observer record).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnSocket {
    pub local: SocketAddrV4,
    pub remote: SocketAddrV4,
}

/// macOS own-socket proof: `Some(true)` when the connection's client socket
/// (local end `client`, foreign end `server`) is among the service user's
/// sockets. A missing match is `None`, not `Some(false)`: the enumeration
/// cannot see other users' sockets, may be bounded, and races with the
/// connection closing, so absence proves nothing (H1: a proof that is not
/// obtained is refused). Duplicates are fine here: every record already
/// belongs to the service's uid.
pub fn macos_found_among(
    sockets: impl IntoIterator<Item = OwnSocket>,
    client: SocketAddrV4,
    server: SocketAddrV4,
) -> Option<bool> {
    sockets
        .into_iter()
        .any(|socket| socket.local == client && socket.remote == server)
        .then_some(true)
}
