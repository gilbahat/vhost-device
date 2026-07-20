// SPDX-License-Identifier: Apache-2.0 OR BSD-3-Clause

//! Build script for the macOS port of vhost-device-vsock.
//!
//! On macOS the daemon depends on two C shims that must be linked into the final
//! binary. On every other platform this build script does nothing.
//!
//! 1. `epoll-shim` (Homebrew, kqueue-backed epoll): the forked `epoll` and
//!    `vmm-sys-util` crates declare `extern "C"` epoll functions that resolve
//!    here at final link. Install name is `@rpath/...`, so an rpath is needed.
//!
//! 2. `libvsock_unix.dylib` (the vsock-emulation-layer interposer): linked with
//!    `-needed_library` so it is kept even though the daemon references no symbol
//!    from it. dyld then honours its `__interpose` section at launch and backs
//!    the daemon's `AF_VSOCK` socket calls with Unix sockets (Tier 2). Install
//!    name is `@rpath/libvsock_unix.dylib`, so an rpath to its directory is
//!    needed at runtime.
//!
//! Both locations can be overridden with environment variables
//! (`EPOLL_SHIM_PREFIX`, `VSOCK_UNIX_DYLIB`) for non-default installs.

use std::path::Path;
use std::process::Command;

fn main() {
    // build.rs runs on the host; gate on the *target* OS so cross-compiles are
    // handled correctly.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }

    link_epoll_shim();
    link_vsock_interposer();
}

fn link_epoll_shim() {
    let prefix = std::env::var("EPOLL_SHIM_PREFIX")
        .ok()
        .filter(|p| Path::new(p).join("lib").is_dir())
        .or_else(|| {
            Command::new("brew")
                .args(["--prefix", "epoll-shim"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .filter(|p| !p.is_empty() && Path::new(p).join("lib").is_dir())
        })
        .unwrap_or_else(|| "/opt/homebrew/opt/epoll-shim".to_string());

    let libdir = format!("{prefix}/lib");
    assert!(
        Path::new(&libdir).join("libepoll-shim.dylib").exists()
            || Path::new(&libdir).join("libepoll-shim.0.dylib").exists(),
        "epoll-shim not found under {libdir}; install it with `brew install epoll-shim` \
         or set EPOLL_SHIM_PREFIX"
    );

    println!("cargo:rustc-link-search=native={libdir}");
    println!("cargo:rustc-link-lib=dylib=epoll-shim");
    // Install name is @rpath/..., so embed a run-path so dyld resolves it.
    println!("cargo:rustc-link-arg=-Wl,-rpath,{libdir}");
    println!("cargo:rerun-if-env-changed=EPOLL_SHIM_PREFIX");
}

fn link_vsock_interposer() {
    let dylib = std::env::var("VSOCK_UNIX_DYLIB").unwrap_or_else(|_| {
        "/Users/gilbahat/gilbahat/vsock-emulation-layer/libvsock_unix.dylib".to_string()
    });

    assert!(
        Path::new(&dylib).exists(),
        "vsock-emulation-layer dylib not found at {dylib}; build it (`make` in the \
         vsock-emulation-layer tree) or set VSOCK_UNIX_DYLIB"
    );

    let dir = Path::new(&dylib)
        .parent()
        .expect("VSOCK_UNIX_DYLIB has no parent directory")
        .display()
        .to_string();

    // -needed_library keeps the dylib linked even though we reference no symbol
    // from it, so dyld loads it and applies its __interpose section.
    println!("cargo:rustc-link-arg=-Wl,-needed_library,{dylib}");
    // Its install name is @rpath/libvsock_unix.dylib; embed the run-path.
    println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
    println!("cargo:rerun-if-env-changed=VSOCK_UNIX_DYLIB");
    println!("cargo:rerun-if-changed={dylib}");
}
