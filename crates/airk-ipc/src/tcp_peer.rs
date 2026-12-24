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

/// The outcome of one lookup. Only a same-account observation carries the
/// native identity needed to recheck that exact observation.
pub enum Observation<T = SamePeer> {
    Same(T),
    Foreign,
    Unavailable,
}

#[cfg(windows)]
type NativePeer = windows::Process;
#[cfg(target_os = "linux")]
type NativePeer = LinuxPeer;
#[cfg(target_os = "macos")]
type NativePeer = macos::SocketProof;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
type NativePeer = std::convert::Infallible;

pub struct SamePeer(NativePeer);

impl SamePeer {
    /// Recheck the same peer evidence without looking for a replacement.
    pub fn recheck(self) -> bool {
        #[cfg(any(windows, target_os = "linux"))]
        return self.0.recheck();
        #[cfg(target_os = "macos")]
        return self.0.recheck().unwrap_or(false);
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        match self.0 {}
    }
}

/// Observe one IPv4 loopback peer and keep the evidence for its recheck.
pub fn observe_account(peer: SocketAddr, local: SocketAddr) -> Observation {
    let (Some(peer), Some(local)) = (v4(peer), v4(local)) else {
        return Observation::Unavailable;
    };
    if !peer.ip().is_loopback()
        || !local.ip().is_loopback()
        || peer.port() == 0
        || local.port() == 0
    {
        return Observation::Unavailable;
    }
    observed_account(peer, local)
}

#[cfg(windows)]
fn observed_account(peer: SocketAddrV4, local: SocketAddrV4) -> Observation {
    let Some(process) = windows::Process::capture(peer.into(), local.into()) else {
        return Observation::Unavailable;
    };
    match process.same_user() {
        Some(true) => Observation::Same(SamePeer(process)),
        Some(false) => Observation::Foreign,
        None => Observation::Unavailable,
    }
}

#[cfg(target_os = "linux")]
struct LinuxPeer {
    peer: SocketAddrV4,
    local: SocketAddrV4,
    owner: (u32, NonZeroU64),
}

#[cfg(target_os = "linux")]
impl LinuxPeer {
    fn recheck(self) -> bool {
        linux_observe(self.peer, self.local) == Some(self.owner)
    }
}

#[cfg(target_os = "linux")]
fn observed_account(peer: SocketAddrV4, local: SocketAddrV4) -> Observation {
    let Some(owner) = linux_observe(peer, local) else {
        return Observation::Unavailable;
    };
    // SAFETY: scalar syscall with no pointers.
    if owner.0 == unsafe { libc::geteuid() } {
        Observation::Same(SamePeer(LinuxPeer { peer, local, owner }))
    } else {
        Observation::Foreign
    }
}

#[cfg(target_os = "macos")]
fn observed_account(peer: SocketAddrV4, local: SocketAddrV4) -> Observation {
    macos::SocketProof::observe(peer, local).map_or(Observation::Unavailable, |socket| {
        Observation::Same(SamePeer(socket))
    })
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn observed_account(_: SocketAddrV4, _: SocketAddrV4) -> Observation {
    Observation::Unavailable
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_tcp_peer_addresses_are_unavailable() {
        let local = "127.0.0.1:12345".parse().unwrap();
        for address in [
            "192.0.2.1:12346",
            "[::1]:12346",
            "[::ffff:127.0.0.1]:12346",
            "127.0.0.1:0",
        ] {
            let peer = address.parse().unwrap();
            assert!(matches!(
                observe_account(peer, local),
                Observation::Unavailable
            ));
            assert!(matches!(
                observe_account(local, peer),
                Observation::Unavailable
            ));
        }
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[test]
    fn tcp_peer_rechecks_a_live_same_account_observation() {
        use std::{
            io::{Read, Write},
            net::{TcpListener, TcpStream},
            time::Duration,
        };

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut server, peer) = listener.accept().unwrap();
        server
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        client.write_all(b"ready").unwrap();
        server.read_exact(&mut [0; 5]).unwrap();

        let Observation::Same(held) = observe_account(peer, server.local_addr().unwrap()) else {
            panic!("a live loopback peer in this process should attest to the same account");
        };
        assert!(held.recheck());
    }
}
