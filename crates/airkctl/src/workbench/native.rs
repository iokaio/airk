// SPDX-License-Identifier: Apache-2.0
//! Workbench's native job and peer membership boundary.
use airk_ipc::endpoint::NativePeer;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) use airk_process::child_job::posix::{
    PosixJob as ChildJob, PosixJobChild as AtomicJobChild,
};
#[cfg(windows)]
pub(super) use airk_process::child_job::{AtomicJobChild, ChildJob};

pub(super) fn member(job: &ChildJob, peer: &NativePeer) -> bool {
    #[cfg(windows)]
    return job.contains_live_process(peer.process_handle());
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    job.contains_live_process(peer)
}
