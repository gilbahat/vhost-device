// SPDX-License-Identifier: BSD-3-Clause

//! macOS-only modules that stand in for the Linux-only `epoll` and `eventfd`
//! modules. `epoll` is backed by Homebrew's kqueue-based `epoll-shim`; `eventfd`
//! (`EventFd`) is backed by a pipe. The public API of both mirrors the Linux
//! modules so downstream crates (`vhost`, `vhost-user-backend`) compile
//! unmodified.

pub mod epoll;
pub mod eventfd;
