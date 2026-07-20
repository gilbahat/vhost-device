// Copyright 2019 Intel Corporation. All Rights Reserved.
// SPDX-License-Identifier: BSD-3-Clause

//! Collection of modules that provides helpers and utilities used by multiple
//! [rust-vmm](https://github.com/rust-vmm/community) components.

#![deny(missing_docs, missing_debug_implementations)]
#![cfg_attr(docsrs, feature(doc_auto_cfg))]

#[cfg(any(target_os = "linux", target_os = "android"))]
mod linux;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub use crate::linux::*;

// macOS fork: `libc` declares no epoll/eventfd on darwin, so provide the two
// modules the rust-vmm vhost stack needs (`epoll` and `eventfd`) locally. The
// epoll module is backed by Homebrew's kqueue-based `epoll-shim` (the consuming
// binary links `-lepoll-shim`); `EventFd` is backed by a pipe. Every other
// module the vhost stack uses on macOS (event, sock_ctrl_msg, ...) comes from
// the portable `unix` tree below, unchanged.
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use crate::macos::*;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use crate::unix::*;

pub mod align;
pub mod errno;
pub mod fam;
pub mod metric;
pub mod rand;
pub mod syscall;
pub mod tempfile;
