// SPDX-License-Identifier: Apache-2.0
//! What a stopped service saved about itself. Only the verified `airksvc`
//! reads that state: its private `saved-service-state` role opens it read-only
//! and prints one line.
use airk_process::bounded_command::capture;
use std::{path::Path, time::Instant};

/// Whether the user stopped the service at `control`. `None` when the state
/// cannot be read, also because it has another format or `until` has come. The
/// reader does not outlive this call.
pub fn explicitly_stopped(airksvc: &Path, control: &Path, until: Instant) -> Option<bool> {
    let left = until
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())?;
    let mut role = crate::record::role(airksvc, control, "saved-service-state").ok()?;
    let reply = capture(&mut role, None, left).ok()?;
    if !reply.output.success {
        return None;
    }
    let state: serde_json::Value = serde_json::from_str(&reply.stdout).ok()?;
    state["explicitly_stopped"].as_bool()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt, process::Command, time::Duration};

    /// The reader is ended and reaped, and its late answer is not used.
    #[test]
    fn a_reader_past_the_deadline_does_not_stay() {
        let folder = tempfile::tempdir().unwrap();
        let reader = folder.path().join("airksvc");
        let script = "#!/bin/sh\necho $$ > \"$4/pid\"\nexec /bin/sleep 60\n";
        fs::write(&reader, script).unwrap();
        fs::set_permissions(&reader, fs::Permissions::from_mode(0o700)).unwrap();
        let started = Instant::now();
        let until = started + Duration::from_secs(2);
        assert_eq!(explicitly_stopped(&reader, folder.path(), until), None);
        assert!(started.elapsed() < Duration::from_secs(30));
        let pid = fs::read_to_string(folder.path().join("pid")).unwrap();
        let alive = Command::new("/bin/kill")
            .args(["-0", pid.trim()])
            .output()
            .unwrap();
        assert!(!alive.status.success(), "the reader still runs");
    }
}
