// SPDX-License-Identifier: Apache-2.0
//! Native loopback TCP peer observations. The observer can check either end
//! of a connection, so a caller can verify a listener before writing secrets.
use std::{
    net::{SocketAddr, SocketAddrV4},
    num::NonZeroU64,
    time::{Duration, Instant},
};
#[cfg(windows)]
mod windows;

/// Closed local diagnostics. These are never sent to a peer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Unavailable,
    NoRow,
    Ambiguous,
    Unreadable,
    Malformed,
    Foreign,
    Changed,
}

/// One attempt on a held TCP connection. Recheck only the identity captured
/// for this attempt, even when another socket belongs to the same account.
pub fn verify(peer: SocketAddr, local: SocketAddr) -> Result<(), Refusal> {
    let (SocketAddr::V4(peer), SocketAddr::V4(local)) = (peer, local) else {
        return Err(Refusal::Unavailable);
    };
    if !peer.ip().is_loopback()
        || !local.ip().is_loopback()
        || peer.port() == 0
        || local.port() == 0
    {
        return Err(Refusal::Unavailable);
    }
    verify_account(peer, local)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListenerError {
    Foreign,
    Deadline,
}

/// Connect can return before accept. Only an opener waits for the listener
/// to become observable, on the same stream and within its original budget.
pub fn verify_listener(
    address: SocketAddr,
    local: SocketAddr,
    until: Instant,
    cancelled: impl Fn() -> bool,
) -> Result<(), ListenerError> {
    wait_for_listener(
        until,
        cancelled,
        || verify(address, local),
        std::thread::sleep,
    )
}

fn wait_for_listener(
    until: Instant,
    cancelled: impl Fn() -> bool,
    mut attempt: impl FnMut() -> Result<(), Refusal>,
    mut pause: impl FnMut(Duration),
) -> Result<(), ListenerError> {
    loop {
        if cancelled() || Instant::now() >= until {
            return Err(ListenerError::Deadline);
        }
        let result = attempt();
        if result == Err(Refusal::Foreign) {
            return Err(ListenerError::Foreign);
        }
        let remaining = until.saturating_duration_since(Instant::now());
        if cancelled() || remaining.is_zero() {
            return Err(ListenerError::Deadline);
        }
        if result.is_ok() {
            return Ok(());
        }
        pause(remaining.min(Duration::from_millis(10)));
    }
}

#[cfg(windows)]
fn verify_account(peer: SocketAddrV4, local: SocketAddrV4) -> Result<(), Refusal> {
    let process = windows::Process::capture(peer, local).ok_or(Refusal::Unavailable)?;
    if !process.same_user().ok_or(Refusal::Unavailable)? {
        return Err(Refusal::Foreign);
    }
    process.recheck()
}

#[cfg(target_os = "macos")]
fn verify_account(peer: SocketAddrV4, local: SocketAddrV4) -> Result<(), Refusal> {
    let socket = macos::SocketProof::observe(peer, local).ok_or(Refusal::Unavailable)?;
    socket.recheck()
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn verify_account(_: SocketAddrV4, _: SocketAddrV4) -> Result<(), Refusal> {
    Err(Refusal::Unavailable)
}

#[cfg(target_os = "linux")]
fn verify_account(peer: SocketAddrV4, local: SocketAddrV4) -> Result<(), Refusal> {
    // SAFETY: scalar syscall with no pointers.
    let uid = unsafe { libc::geteuid() };
    verify_linux(uid, || linux_observe(peer, local))
}

type LinuxOwner = (u32, NonZeroU64);

#[cfg(any(test, target_os = "linux"))]
fn verify_linux(
    uid: u32,
    mut observe: impl FnMut() -> Result<LinuxOwner, Refusal>,
) -> Result<(), Refusal> {
    let owner = observe()?;
    if owner.0 != uid {
        return Err(Refusal::Foreign);
    }
    if observe()? != owner {
        return Err(Refusal::Changed);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn linux_observe(peer: SocketAddrV4, local: SocketAddrV4) -> Result<LinuxOwner, Refusal> {
    use std::io::Read;
    const MAX_TABLE_BYTES: usize = 64 << 20;
    let mut table = String::new();
    std::fs::File::open("/proc/net/tcp")
        .map_err(|_| Refusal::Unreadable)?
        .take(MAX_TABLE_BYTES as u64 + 1)
        .read_to_string(&mut table)
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::InvalidData => Refusal::Malformed,
            _ => Refusal::Unreadable,
        })?;
    if table.len() > MAX_TABLE_BYTES {
        return Err(Refusal::Unreadable);
    }
    linux_tcp_owner(&table, peer, local)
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
    linux_tcp_owner(table, client, server)
        .ok()
        .map(|(uid, _)| uid)
}

fn linux_tcp_owner(
    table: &str,
    client: SocketAddrV4,
    server: SocketAddrV4,
) -> Result<LinuxOwner, Refusal> {
    let end = |text: &str| -> Option<SocketAddrV4> {
        let (address, port) = text.split_once(':')?;
        let address = u32::from_str_radix(address, 16).ok()?.to_ne_bytes();
        let port = u16::from_str_radix(port, 16).ok()?;
        Some(SocketAddrV4::new(address.into(), port))
    };
    let mut rows = table.lines();
    rows.next().ok_or(Refusal::Malformed)?;
    let mut found = None;
    for line in rows {
        let mut fields = line.split_whitespace().skip(1);
        let local = fields.next().and_then(end).ok_or(Refusal::Malformed)?;
        let remote = fields.next().and_then(end).ok_or(Refusal::Malformed)?;
        if local != client || remote != server {
            continue;
        }
        if found.is_some() {
            return Err(Refusal::Ambiguous);
        }
        let uid = fields.nth(4).ok_or(Refusal::Malformed)?;
        let inode = fields.nth(1).ok_or(Refusal::Malformed)?;
        found = Some((
            uid.parse().map_err(|_| Refusal::Malformed)?,
            inode.parse().map_err(|_| Refusal::Malformed)?,
        ));
    }
    found.ok_or(Refusal::NoRow)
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
    fn linux_requires_one_well_formed_owner_for_the_held_tuple() {
        let client = "127.0.0.1:50000".parse().unwrap();
        let server = "127.0.0.1:50001".parse().unwrap();
        let ip = u32::from_ne_bytes([127, 0, 0, 1]);
        let row = format!("0: {ip:08X}:C350 {ip:08X}:C351 01 0:0 0:0 0 42 0");
        let owner = |rows: &str| linux_tcp_owner(&format!("header\n{rows}"), client, server);
        assert_eq!(owner(""), Err(Refusal::NoRow));
        assert_eq!(owner(&row), Err(Refusal::Malformed));
        assert_eq!(owner(&format!("{row} 0")), Err(Refusal::Malformed));
        assert_eq!(owner(&format!("{row} x")), Err(Refusal::Malformed));
        assert_eq!(
            owner(&format!("{row} 7")),
            Ok((42, NonZeroU64::new(7).unwrap()))
        );
        for second in [7, 8] {
            assert_eq!(
                owner(&format!("{row} 7\n{row} {second}")),
                Err(Refusal::Ambiguous)
            );
        }
    }

    #[test]
    fn linux_rechecks_only_the_captured_uid_and_inode() {
        let owner = |uid, inode| Ok((uid, NonZeroU64::new(inode).unwrap()));
        let same = owner(42, 7);
        for (first, second, expected) in [
            (same, same, Ok(())),
            (same, owner(42, 8), Err(Refusal::Changed)),
            (same, owner(43, 7), Err(Refusal::Changed)),
            (same, Err(Refusal::NoRow), Err(Refusal::NoRow)),
            (same, Err(Refusal::Unreadable), Err(Refusal::Unreadable)),
            (same, Err(Refusal::Ambiguous), Err(Refusal::Ambiguous)),
            (same, Err(Refusal::Malformed), Err(Refusal::Malformed)),
            (owner(43, 7), same, Err(Refusal::Foreign)),
            (Err(Refusal::NoRow), same, Err(Refusal::NoRow)),
        ] {
            let mut rows = [first, second].into_iter();
            assert_eq!(verify_linux(42, || rows.next().unwrap()), expected);
            assert_eq!(rows.len(), usize::from(first != same));
        }
    }

    #[test]
    fn listener_waits_only_before_the_deadline_and_stops_on_foreign_or_cancelled() {
        use std::cell::Cell;
        let until = Instant::now() + Duration::from_secs(2);
        let stopped = Cell::new(false);
        let mut attempts = [Err(Refusal::NoRow), Ok(())].into_iter();
        let mut pauses = Vec::new();
        assert_eq!(
            wait_for_listener(
                until,
                || false,
                || attempts.next().unwrap(),
                |delay| pauses.push(delay)
            ),
            Ok(())
        );
        assert_eq!(pauses, [Duration::from_millis(10)]);
        assert_eq!(
            wait_for_listener(until, || false, || Err(Refusal::Foreign), |_| panic!()),
            Err(ListenerError::Foreign)
        );
        assert_eq!(
            wait_for_listener(
                until,
                || stopped.get(),
                || {
                    stopped.set(true);
                    Ok(())
                },
                |_| panic!()
            ),
            Err(ListenerError::Deadline)
        );
        for (deadline, cancelled) in [(until, true), (Instant::now(), false)] {
            assert_eq!(
                wait_for_listener(deadline, || cancelled, || panic!(), |_| panic!()),
                Err(ListenerError::Deadline)
            );
        }
    }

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
            assert_eq!(verify(peer, local), Err(Refusal::Unavailable));
            assert_eq!(verify(local, peer), Err(Refusal::Unavailable));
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
        let local = server.local_addr().unwrap();
        assert_eq!(verify(peer, local), Ok(()));
        let until = Instant::now() + Duration::from_secs(2);
        assert_eq!(verify_listener(local, peer, until, || false), Ok(()));

        client.write_all(b"ready").unwrap();
        server.read_exact(&mut [0; 5]).unwrap();

        assert_eq!(verify(peer, local), Ok(()));
    }
}
