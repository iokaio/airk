// SPDX-License-Identifier: Apache-2.0
//! Linux I1 forwards a retained pidfd with the first byte of its bounded frame.
use super::{Input, MAX_FRAME_BYTES, Output, Witness};
use anyhow::{Result, ensure};
use serde::Serialize;
use serde_json::value::RawValue;
use std::{
    io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt, Interest};

pub(super) async fn read(input: &mut Input) -> Result<Option<(Box<RawValue>, Witness)>> {
    let mut header = [0; 4];
    let socket = input.as_ref();
    let Some(handle) = socket
        .async_io(Interest::READABLE, || {
            receive(socket.as_raw_fd(), &mut header[0])
        })
        .await?
    else {
        return Ok(None);
    };
    input.read_exact(&mut header[1..]).await?;
    let len = u32::from_be_bytes(header) as usize;
    ensure!(
        (1..=MAX_FRAME_BYTES).contains(&len),
        "invalid recording frame length"
    );
    let mut body = vec![0; len];
    input.read_exact(&mut body).await?;
    Ok(Some((serde_json::from_slice(&body)?, Witness { handle })))
}

pub(super) async fn write(
    output: &mut Output,
    value: &impl Serialize,
    handle: &OwnedFd,
) -> Result<()> {
    let mut frame = Vec::new();
    crate::frame::write_frame_limited(&mut frame, value, MAX_FRAME_BYTES)?;
    let socket = output.as_ref();
    socket
        .async_io(Interest::WRITABLE, || {
            send(socket.as_raw_fd(), frame[0], handle.as_raw_fd())
        })
        .await?;
    output.write_all(&frame[1..]).await?;
    Ok(())
}

fn send(socket: i32, mut byte: u8, handle: i32) -> io::Result<()> {
    let mut ancillary = [0usize; 8];
    let mut iov = libc::iovec {
        iov_base: (&mut byte as *mut u8).cast(),
        iov_len: 1,
    };
    // SAFETY: msghdr permits zeroed unused fields, and its buffers outlive sendmsg.
    unsafe {
        let mut message: libc::msghdr = std::mem::zeroed();
        message.msg_iov = &mut iov;
        message.msg_iovlen = 1;
        message.msg_control = ancillary.as_mut_ptr().cast();
        let width = std::mem::size_of::<i32>() as u32;
        // Ancillary field widths differ between glibc and musl. These lengths fit both.
        message.msg_controllen = libc::CMSG_SPACE(width) as _;
        let header = libc::CMSG_FIRSTHDR(&message);
        (*header).cmsg_level = libc::SOL_SOCKET;
        (*header).cmsg_type = libc::SCM_RIGHTS;
        (*header).cmsg_len = libc::CMSG_LEN(width) as _;
        libc::CMSG_DATA(header)
            .cast::<i32>()
            .write_unaligned(handle);
        match libc::sendmsg(socket, &message, libc::MSG_NOSIGNAL) {
            1 => Ok(()),
            -1 => Err(io::Error::last_os_error()),
            _ => Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "missing recording frame byte",
            )),
        }
    }
}

fn receive(socket: i32, byte: &mut u8) -> io::Result<Option<Option<OwnedFd>>> {
    let mut ancillary = [0usize; 8];
    let mut iov = libc::iovec {
        iov_base: (byte as *mut u8).cast(),
        iov_len: 1,
    };
    let mut handle = None;
    // SAFETY: the kernel writes to sized buffers, installs CLOEXEC fds and
    // constructs the control headers. Every delivered fd takes an owner.
    unsafe {
        let mut message: libc::msghdr = std::mem::zeroed();
        message.msg_iov = &mut iov;
        message.msg_iovlen = 1;
        message.msg_control = ancillary.as_mut_ptr().cast();
        message.msg_controllen = std::mem::size_of_val(&ancillary) as _;
        let count = libc::recvmsg(socket, &mut message, libc::MSG_CMSG_CLOEXEC);
        if count < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut valid = message.msg_flags & (libc::MSG_CTRUNC | libc::MSG_TRUNC) == 0;
        let mut header = libc::CMSG_FIRSTHDR(&message);
        while !header.is_null() {
            if (*header).cmsg_level == libc::SOL_SOCKET && (*header).cmsg_type == libc::SCM_RIGHTS {
                let bytes: usize = (*header).cmsg_len.saturating_sub(libc::CMSG_LEN(0) as _) as _;
                let width = std::mem::size_of::<i32>();
                valid &= bytes.is_multiple_of(width);
                for index in 0..bytes / width {
                    let fd = libc::CMSG_DATA(header)
                        .cast::<i32>()
                        .add(index)
                        .read_unaligned();
                    valid &= handle.replace(OwnedFd::from_raw_fd(fd)).is_none();
                }
            } else {
                valid = false;
            }
            header = libc::CMSG_NXTHDR(&message, header);
        }
        if !valid {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid recording ancillary data",
            ));
        }
        Ok((count == 1).then_some(handle))
    }
}
