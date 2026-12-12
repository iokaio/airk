// SPDX-License-Identifier: Apache-2.0
//! Credential evidence for denied Linux procfs executable observations.

use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

const MAX_STATUS_BYTES: u64 = 64 * 1024;
const CAP_SYS_PTRACE: u64 = 1 << 19;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Credentials {
    uid: [u32; 4],
    gid: [u32; 4],
    permitted: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Difference {
    UserIds,
    GroupIds,
    PermittedCapabilities,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Disposition {
    Exited,
    CredentialDifference(Difference),
    DistinctComm,
    Unobserved,
}

fn ids(value: &str) -> Option<[u32; 4]> {
    let mut fields = value.split_whitespace();
    let mut ids = [0; 4];
    for id in &mut ids {
        *id = fields.next()?.parse().ok()?;
    }
    fields.next().is_none().then_some(ids)
}

fn parse(status: &str) -> Option<Credentials> {
    let (mut uid, mut gid, mut permitted) = (None, None, None);
    for line in status.lines() {
        let Some((field, value)) = line.split_once(':') else {
            continue;
        };
        match field {
            "Uid" if uid.is_none() => uid = Some(ids(value)?),
            "Gid" if gid.is_none() => gid = Some(ids(value)?),
            "CapPrm" if permitted.is_none() => {
                let value = value.trim();
                if value.len() != 16 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                    return None;
                }
                permitted = Some(u64::from_str_radix(value, 16).ok()?);
            }
            "Uid" | "Gid" | "CapPrm" => return None,
            _ => {}
        }
    }
    Some(Credentials {
        uid: uid?,
        gid: gid?,
        permitted: permitted?,
    })
}

fn read_proc_file(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_STATUS_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_STATUS_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "proc evidence exceeds its byte limit",
        ));
    }
    Ok(bytes)
}

pub(super) fn read_status(path: &Path) -> io::Result<Credentials> {
    let bytes = read_proc_file(path)?;
    std::str::from_utf8(&bytes)
        .ok()
        .and_then(parse)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid proc credentials"))
}

fn parse_comm(stat: &[u8], pid: u32) -> Option<&[u8]> {
    let open = stat.iter().position(|&byte| byte == b'(')?;
    let close = stat.iter().rposition(|&byte| byte == b')')?;
    let prefix = std::str::from_utf8(stat.get(..open)?.strip_suffix(b" ")?).ok()?;
    if prefix.parse::<u32>().ok()? != pid {
        return None;
    }
    let comm = stat.get(open + 1..close)?;
    if comm.is_empty() || comm.len() > 15 || comm.contains(&0) {
        return None;
    }
    let suffix = stat.get(close + 1..)?.strip_prefix(b" ")?;
    let [state, b' ', rest @ ..] = suffix else {
        return None;
    };
    if !b"RSDTtZXxKWPI".contains(state) {
        return None;
    }
    let parent = rest.split(|byte| byte.is_ascii_whitespace()).next()?;
    std::str::from_utf8(parent).ok()?.parse::<u32>().ok()?;
    Some(comm)
}

fn stat_excludes_comm(
    stat: Option<&[u8]>,
    pid: u32,
    possible_comm: &dyn Fn(&[u8]) -> bool,
) -> bool {
    stat.and_then(|stat| parse_comm(stat, pid))
        .is_some_and(|comm| !possible_comm(comm))
}

pub(super) fn read_distinct_comm(
    path: &Path,
    pid: u32,
    possible_comm: &dyn Fn(&[u8]) -> bool,
) -> io::Result<bool> {
    let stat = read_proc_file(path)?;
    Ok(stat_excludes_comm(Some(&stat), pid, possible_comm))
}

fn credential_difference(caller: Credentials, target: Credentials) -> Option<Difference> {
    if caller.permitted & CAP_SYS_PTRACE != 0 {
        return None;
    }
    // PTRACE_MODE_FSCREDS compares the caller's filesystem IDs with
    // the target's real, effective and saved IDs.
    if target.uid[..3].iter().any(|&id| id != caller.uid[3]) {
        return Some(Difference::UserIds);
    }
    if target.gid[..3].iter().any(|&id| id != caller.gid[3]) {
        return Some(Difference::GroupIds);
    }
    // The caller's effective mask cannot exceed its permitted mask.
    (target.permitted & !caller.permitted != 0).then_some(Difference::PermittedCapabilities)
}

pub(super) fn disposition(
    errno: Option<i32>,
    caller: Option<Credentials>,
    target: Option<Credentials>,
) -> Disposition {
    match errno {
        Some(libc::ENOENT | libc::ESRCH) => Disposition::Exited,
        Some(libc::EACCES) => caller
            .zip(target)
            .and_then(|(caller, target)| credential_difference(caller, target))
            .map_or(Disposition::Unobserved, Disposition::CredentialDifference),
        _ => Disposition::Unobserved,
    }
}

pub(super) fn denied_disposition(
    caller: Option<Credentials>,
    target: io::Result<Credentials>,
    distinct_comm: impl FnOnce() -> io::Result<bool>,
) -> Disposition {
    let target = match target {
        Ok(target) => target,
        Err(error) => return disposition(error.raw_os_error(), None, None),
    };
    let credentials = disposition(Some(libc::EACCES), caller, Some(target));
    if credentials != Disposition::Unobserved {
        return credentials;
    }
    match distinct_comm() {
        Ok(true) => Disposition::DistinctComm,
        Ok(false) => Disposition::Unobserved,
        Err(error) => disposition(error.raw_os_error(), None, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const USER_STATUS: &str = "Name:\tfixture\nUid:\t1000\t1000\t1000\t1000\nGid:\t1000\t1000\t1000\t1000\nCapPrm:\t0000000000000000\n";

    fn denied(caller: Credentials, target: Credentials) -> Disposition {
        disposition(Some(libc::EACCES), Some(caller), Some(target))
    }

    #[test]
    fn linux_status_requires_one_complete_row_for_each_credential() {
        let caller = parse(USER_STATUS).expect("complete credentials");
        assert_eq!(caller.uid, [1000; 4]);
        assert_eq!(caller.gid, [1000; 4]);
        assert_eq!(caller.permitted, 0);
        for malformed in [
            USER_STATUS.replace("Uid:\t1000\t1000\t1000\t1000\n", ""),
            USER_STATUS.replace("Gid:\t1000\t1000\t1000\t1000\n", "Gid:\t1000\t1000\t1000\n"),
            USER_STATUS.replace("0000000000000000", "000000000000zzzz"),
            format!("{USER_STATUS}CapPrm:\t0000000000000000\n"),
        ] {
            assert_eq!(parse(&malformed), None);
            assert_eq!(
                disposition(Some(libc::EACCES), Some(caller), parse(&malformed)),
                Disposition::Unobserved
            );
        }
        assert_eq!(
            disposition(Some(libc::EACCES), None, Some(caller)),
            Disposition::Unobserved
        );
    }

    #[test]
    fn linux_exited_lookup_does_not_require_credentials() {
        for errno in [libc::ENOENT, libc::ESRCH] {
            assert_eq!(disposition(Some(errno), None, None), Disposition::Exited);
        }
    }

    #[test]
    fn linux_access_denied_checks_real_effective_and_saved_ids() {
        let caller = parse(USER_STATUS).unwrap();
        for index in 0..3 {
            let mut target = caller;
            target.uid[index] = 1001;
            assert_eq!(
                denied(caller, target),
                Disposition::CredentialDifference(Difference::UserIds)
            );
            let mut target = caller;
            target.gid[index] = 1001;
            assert_eq!(
                denied(caller, target),
                Disposition::CredentialDifference(Difference::GroupIds)
            );
        }
        let mut target = caller;
        target.uid[3] = 1001;
        target.gid[3] = 1001;
        assert_eq!(denied(caller, target), Disposition::Unobserved);
    }

    #[test]
    fn linux_access_denied_requires_a_capability_difference_or_id_mismatch() {
        let mut caller = parse(USER_STATUS).unwrap();
        let target = caller;
        assert_eq!(denied(caller, target), Disposition::Unobserved);
        let target = Credentials {
            permitted: 0x0000_0008_0000_0000,
            ..caller
        };
        assert_eq!(
            denied(caller, target),
            Disposition::CredentialDifference(Difference::PermittedCapabilities)
        );
        caller.permitted = target.permitted | 1;
        assert_eq!(denied(caller, target), Disposition::Unobserved);
        caller.permitted = CAP_SYS_PTRACE;
        assert_eq!(denied(caller, target), Disposition::Unobserved);
    }

    #[test]
    fn linux_stat_comm_keeps_spaces_parentheses_and_non_utf8_bytes() {
        assert_eq!(
            parse_comm(b"42 ((sd pam) x)) S 12 42", 42),
            Some(&b"(sd pam) x)"[..])
        );
        assert_eq!(
            parse_comm(b"42 (raw\xff) S 12 42", 42),
            Some(&b"raw\xff"[..])
        );
        assert_eq!(
            parse_comm(b"42 (abcdefghijklmno) I 12 42", 42),
            Some(&b"abcdefghijklmno"[..])
        );
    }

    #[test]
    fn linux_stat_comm_requires_a_matching_pid_and_valid_header() {
        for invalid in [
            &b"43 (airk) S 12"[..],
            &b"42 (airk S 12"[..],
            &b"42 (airk)) S "[..],
            &b"42 (airk) q 12"[..],
            &b"42 () S 12"[..],
            &b"42 (abcdefghijklmnop) S 12"[..],
        ] {
            assert_eq!(parse_comm(invalid, 42), None, "{invalid:?}");
        }
    }

    #[test]
    fn linux_comm_excludes_only_a_parsed_name_outside_the_expected_roster() {
        let possible = |comm: &[u8]| matches!(comm, b"airk" | b"airksvc");
        assert!(stat_excludes_comm(
            Some(b"42 ((sd-pam)) S 12"),
            42,
            &possible
        ));
        assert!(!stat_excludes_comm(
            Some(b"42 (airksvc) S 12"),
            42,
            &possible
        ));
        assert!(!stat_excludes_comm(Some(b"42 (airk) S 12"), 42, &possible));
        assert!(!stat_excludes_comm(Some(b"42 ((sd-pam)) S"), 42, &possible));
        assert!(!stat_excludes_comm(None, 42, &possible));
    }

    #[test]
    fn linux_follow_up_status_and_stat_exit_errors_resolve_the_observation() {
        let caller = parse(USER_STATUS).unwrap();
        for errno in [libc::ENOENT, libc::ESRCH] {
            assert_eq!(
                denied_disposition(
                    Some(caller),
                    Err(io::Error::from_raw_os_error(errno)),
                    || { panic!("status exit already resolved the observation") }
                ),
                Disposition::Exited
            );
            assert_eq!(
                denied_disposition(Some(caller), Ok(caller), || Err(
                    io::Error::from_raw_os_error(errno)
                )),
                Disposition::Exited
            );
        }
    }

    #[test]
    fn linux_follow_up_errors_other_than_an_exit_are_misses() {
        let caller = parse(USER_STATUS).unwrap();
        for errno in [libc::EACCES, libc::EIO, libc::EPERM] {
            assert_eq!(
                denied_disposition(
                    Some(caller),
                    Err(io::Error::from_raw_os_error(errno)),
                    || { panic!("unreadable status remains unobserved") }
                ),
                Disposition::Unobserved
            );
            assert_eq!(
                denied_disposition(Some(caller), Ok(caller), || Err(
                    io::Error::from_raw_os_error(errno)
                )),
                Disposition::Unobserved
            );
        }
        assert_eq!(
            denied_disposition(Some(caller), Ok(caller), || Ok(true)),
            Disposition::DistinctComm
        );
        assert_eq!(
            denied_disposition(Some(caller), Ok(caller), || Ok(false)),
            Disposition::Unobserved
        );
    }

    #[test]
    fn linux_stat_comm_does_not_parse_an_embedded_newline_as_another_record() {
        let stat = b"42 (left)\n(airk) S 12 42";
        assert_eq!(parse_comm(stat, 42), Some(&b"left)\n(airk"[..]));
        assert!(stat_excludes_comm(Some(stat), 42, &|comm| comm == b"airk"));
    }

    #[test]
    fn linux_proc_read_preserves_the_exact_size_limit() -> io::Result<()> {
        let fixture = tempfile::NamedTempFile::new()?;
        let mut bytes = vec![b'x'; MAX_STATUS_BYTES as usize];
        std::fs::write(fixture.path(), &bytes)?;
        assert_eq!(read_proc_file(fixture.path())?, bytes);
        bytes.push(b'x');
        std::fs::write(fixture.path(), &bytes)?;
        assert_eq!(
            read_proc_file(fixture.path()).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        Ok(())
    }

    #[test]
    fn linux_unknown_lookup_errno_remains_unobserved_with_a_credential_difference() {
        let caller = parse(USER_STATUS).unwrap();
        let target = Credentials {
            permitted: 1,
            ..caller
        };
        for errno in [Some(libc::EIO), Some(libc::EPERM), None] {
            assert_eq!(
                disposition(errno, Some(caller), Some(target)),
                Disposition::Unobserved
            );
        }
    }
}
