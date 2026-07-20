# macOS support for vhost-device-vsock

This directory holds the macOS support forks that let `vhost-device-vsock` build
and run on macOS (aarch64) so it can serve the modified QEMU `nitro-enclave`
machine over `vhost-user-vsock`.

`libc` declares no `epoll`/`eventfd`/vsock-loopback on darwin, and QEMU on macOS
has no `eventfd`. The port bridges that with two host libraries plus three small,
additive crate forks:

- **[epoll-shim](https://github.com/jiixyj/epoll-shim)** (`brew install epoll-shim`)
  — a kqueue-backed `epoll` implementation (real `epoll_create1/ctl/wait`
  symbols, Linux-compatible ABI).
- **vsock-emulation-layer** (`~/gilbahat/vsock-emulation-layer`) — a dyld
  interposer that backs `AF_VSOCK` socket calls with `AF_UNIX`, keyed on a
  `(cid, port)` → path convention.

## The forks (consumed via `[patch.crates-io]` in the workspace `Cargo.toml`)

Each fork adds **only** `#[cfg(target_os = "macos")]` code; on Linux they are
identical to upstream, so Linux/CI builds are unaffected. They are workspace
`exclude`d and pulled in solely through the patch table.

| Fork | What macOS adds |
| --- | --- |
| `epoll/` (epoll 4.4.0) | The `libc::epoll_*` symbols/constants `libc` lacks on darwin, declared locally and resolved to epoll-shim at link. `epoll_event` layout matches epoll-shim (packed only on x86_64). |
| `vmm-sys-util/` (0.15.0) | A `macos` module exposing `epoll` (backed by epoll-shim) and `eventfd` (`EventFd` backed by a **pipe** — 8-byte token per write, `as_raw_fd()` = read end). Used by `vhost`, `vhost-user-backend`, and the daemon. |
| `vhost/` (0.17.0) | One function: `validate_unix_stream_socket_fd` recovers the socket domain via `getsockname` instead of the Linux-only `SO_DOMAIN`. |

Linking of epoll-shim and the vsock interposer (Tier 2, `-needed_library`) is done
by `vhost-device-vsock/build.rs`, which is a no-op off macOS. Override the shim
locations with `EPOLL_SHIM_PREFIX` / `VSOCK_UNIX_DYLIB` if they are not at the
defaults (`/opt/homebrew/opt/epoll-shim`, `~/gilbahat/vsock-emulation-layer/libvsock_unix.dylib`).

## Build & run

```sh
brew install epoll-shim
( cd ~/gilbahat/vsock-emulation-layer && make )   # builds libvsock_unix.dylib
cargo build -p vhost-device-vsock

# Daemon and any host vsock peer must share VSOCK_UNIX_DIR so their (cid,port)
# paths rendezvous. forward-cid=1 forwards guest->host to host CID 1; forward-listen
# opens host->guest ports.
export VSOCK_UNIX_DIR=/tmp/vsock-unix
./target/debug/vhost-device-vsock \
  --vm guest-cid=4,forward-cid=1,forward-listen=9001+9002,socket=/tmp/vhost4.socket
```

Then the modified QEMU (`~/qemu`) attaches to `/tmp/vhost4.socket`:

```sh
qemu-system-aarch64 -M nitro-enclave,vsock=c,id=enclave \
  -kernel <image.eif> -nographic -m 4G \
  -chardev socket,id=c,path=/tmp/vhost4.socket
```

A host peer uses the same convention (the emulation layer backs its `AF_VSOCK`):
`nc`/`vsock-emu` listening on CID 1 for guest→host, or connecting to CID 1 on a
forward-listen port for host→guest.

## Host→guest / forward-listen note

`vhu_vsock_thread.rs` binds forward-listen ports on `forward_cid` on macOS (not
`VMADDR_CID_ANY` as on Linux), because the emulation convention has no wildcard
CID: a host app dials the forward-cid, so the listener must bind the same CID to
meet it on the same path.

## Verified

- `cargo build -p vhost-device-vsock` and `cargo clippy` clean on macOS.
- `cargo test -p vhost-device-vsock`: 38 pass (the 2 real-vsock-loopback tests are
  gated off macOS). The `vmm-sys-util` fork's `macos::{epoll,eventfd}` tests pass
  (epoll-shim/kqueue epoll + pipe EventFd exercised for real).
- Daemon runs: creates the vhost-user socket, the interposer creates the
  `<forward_cid>.<port>` listener paths, and the epoll-shim event loop dispatches
  a host connection accepted on a forward-listen port.

## Open integration point (with the QEMU side)

`vhost-user-backend` exchanges vring **kick/call fds** with QEMU via
`SET_VRING_KICK/CALL` (no inband notifications). macOS QEMU has no `eventfd`, so
it passes a pipe-based fd substitute; the daemon's pipe-backed `EventFd` reads/
writes 8-byte tokens with `as_raw_fd()` = read end. Confirm QEMU's read/write-end
and token convention match during a full boot (needs an `.eif` guest image). This
is the one thing not exercisable without QEMU + an enclave image.
