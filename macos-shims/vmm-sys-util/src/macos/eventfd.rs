// Copyright 2019 Intel Corporation. All Rights Reserved.
//
// Copyright 2017 The Chromium OS Authors. All rights reserved.
//
// SPDX-License-Identifier: BSD-3-Clause

//! macOS stand-in for the Linux `eventfd` module.
//!
//! macOS has no `eventfd(2)`, so `EventFd` is backed by a pipe: `write(v)` sends
//! an 8-byte native-endian token to the write end, `read()` drains one 8-byte
//! token from the read end. This is the same primitive `vmm-sys-util`'s own
//! cross-platform `unix::event` module uses, and it is sufficient for the
//! kick/call/exit signalling the rust-vmm vhost stack performs (write to wake,
//! read to drain, and `as_raw_fd()` — the read end — is what an epoll instance
//! watches or what a peer reads as a "call" fd).
//!
//! Differences from a real `eventfd`: the pipe does not accumulate a single
//! counter (each `write` is its own token, drained one `read` at a time), and
//! `EFD_SEMAPHORE` is accepted but not emulated. Neither matters for the
//! signalling use in this crate's consumers.

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::IntoRawFd;
use std::os::unix::io::{AsRawFd, FromRawFd, RawFd};
use std::{io, result};

/// Set `EFD_CLOEXEC` on the underlying pipe fds (maps to `FD_CLOEXEC`).
pub const EFD_CLOEXEC: i32 = libc::O_CLOEXEC;
/// Set `EFD_NONBLOCK` on the underlying pipe fds (maps to `O_NONBLOCK`).
pub const EFD_NONBLOCK: i32 = libc::O_NONBLOCK;
/// Accepted for API compatibility; the pipe backend does not emulate semaphore
/// semantics.
pub const EFD_SEMAPHORE: i32 = 1;

/// A pipe-backed stand-in for a Linux
/// [`eventfd`](http://man7.org/linux/man-pages/man2/eventfd.2.html).
#[derive(Debug)]
pub struct EventFd {
    // Read end: what `as_raw_fd()` exposes and what `read()` drains.
    read: File,
    // Write end: what `write()` signals.
    write: File,
}

impl EventFd {
    /// Create a new EventFd.
    ///
    /// # Arguments
    ///
    /// * `flag`: a bitmask of `EFD_NONBLOCK` / `EFD_CLOEXEC` applied to the
    ///   underlying pipe fds.
    ///
    /// # Examples
    ///
    /// ```
    /// extern crate vmm_sys_util;
    /// use vmm_sys_util::eventfd::{EventFd, EFD_NONBLOCK};
    ///
    /// EventFd::new(EFD_NONBLOCK).unwrap();
    /// ```
    pub fn new(flag: i32) -> result::Result<EventFd, io::Error> {
        let mut fds = [0 as libc::c_int; 2];
        // SAFETY: `fds` is a valid two-element array that `pipe(2)` fills in.
        let ret = unsafe { libc::pipe(fds.as_mut_ptr()) };
        if ret < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `pipe(2)` returned success, so both fds are owned by us.
        let evt = EventFd {
            read: unsafe { File::from_raw_fd(fds[0]) },
            write: unsafe { File::from_raw_fd(fds[1]) },
        };

        if flag & EFD_NONBLOCK != 0 {
            evt.set_nonblocking()?;
        }
        if flag & EFD_CLOEXEC != 0 {
            evt.set_cloexec()?;
        }
        Ok(evt)
    }

    fn set_nonblocking(&self) -> io::Result<()> {
        for fd in [self.read.as_raw_fd(), self.write.as_raw_fd()] {
            // SAFETY: `fd` is a valid, owned pipe fd.
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
            if flags < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: as above.
            if unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }

    fn set_cloexec(&self) -> io::Result<()> {
        for fd in [self.read.as_raw_fd(), self.write.as_raw_fd()] {
            // SAFETY: `fd` is a valid, owned pipe fd.
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
            if flags < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: as above.
            if unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }

    /// Add a value to the eventfd's counter.
    ///
    /// # Arguments
    ///
    /// * `v`: the value written as an 8-byte native-endian token.
    ///
    /// # Examples
    ///
    /// ```
    /// extern crate vmm_sys_util;
    /// use vmm_sys_util::eventfd::{EventFd, EFD_NONBLOCK};
    ///
    /// let evt = EventFd::new(EFD_NONBLOCK).unwrap();
    /// evt.write(55).unwrap();
    /// ```
    pub fn write(&self, v: u64) -> result::Result<(), io::Error> {
        (&self.write).write_all(v.to_ne_bytes().as_slice())
    }

    /// Read a value from the eventfd.
    ///
    /// If no token is queued this either blocks or, for a nonblocking EventFd,
    /// fails with `WouldBlock` (`EAGAIN`) — matching `eventfd(2)` behaviour.
    ///
    /// # Examples
    ///
    /// ```
    /// extern crate vmm_sys_util;
    /// use vmm_sys_util::eventfd::{EventFd, EFD_NONBLOCK};
    ///
    /// let evt = EventFd::new(EFD_NONBLOCK).unwrap();
    /// evt.write(55).unwrap();
    /// assert_eq!(evt.read().unwrap(), 55);
    /// ```
    pub fn read(&self) -> result::Result<u64, io::Error> {
        let mut buf = [0u8; std::mem::size_of::<u64>()];
        (&self.read).read_exact(&mut buf)?;
        Ok(u64::from_ne_bytes(buf))
    }

    /// Clone this EventFd.
    ///
    /// The clone shares the same underlying pipe, so a token written to one
    /// handle is readable from the other.
    ///
    /// # Examples
    ///
    /// ```
    /// extern crate vmm_sys_util;
    /// use vmm_sys_util::eventfd::{EventFd, EFD_NONBLOCK};
    ///
    /// let evt = EventFd::new(EFD_NONBLOCK).unwrap();
    /// let evt_clone = evt.try_clone().unwrap();
    /// evt.write(923).unwrap();
    /// assert_eq!(evt_clone.read().unwrap(), 923);
    /// ```
    pub fn try_clone(&self) -> result::Result<EventFd, io::Error> {
        Ok(EventFd {
            read: self.read.try_clone()?,
            write: self.write.try_clone()?,
        })
    }
}

impl AsRawFd for EventFd {
    fn as_raw_fd(&self) -> RawFd {
        // The read end is the one an epoll instance watches for readability and
        // the one a peer reads as a "call" fd.
        self.read.as_raw_fd()
    }
}

impl FromRawFd for EventFd {
    unsafe fn from_raw_fd(fd: RawFd) -> Self {
        // A single foreign fd (e.g. a kick fd received from the VMM). Reads drain
        // it; a best-effort independent handle backs `write()` for the rare
        // caller that signals a received fd.
        let read = File::from_raw_fd(fd);
        let write = read
            .try_clone()
            .unwrap_or_else(|_| File::from_raw_fd(libc::dup(fd)));
        EventFd { read, write }
    }
}

impl IntoRawFd for EventFd {
    fn into_raw_fd(self) -> RawFd {
        // Return the read end; the write end is closed as `self.write` drops.
        self.read.into_raw_fd()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new() {
        EventFd::new(EFD_NONBLOCK).unwrap();
        EventFd::new(0).unwrap();
    }

    #[test]
    fn test_read_write() {
        let evt = EventFd::new(EFD_NONBLOCK).unwrap();
        evt.write(55).unwrap();
        assert_eq!(evt.read().unwrap(), 55);
    }

    #[test]
    fn test_read_nothing() {
        let evt = EventFd::new(EFD_NONBLOCK).unwrap();
        let err = evt.read().unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::WouldBlock);
    }

    #[test]
    fn test_clone() {
        let evt = EventFd::new(EFD_NONBLOCK).unwrap();
        let evt_clone = evt.try_clone().unwrap();
        evt.write(923).unwrap();
        assert_eq!(evt_clone.read().unwrap(), 923);
    }
}
