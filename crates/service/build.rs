//! Links the Visual C++ runtime into `spiderred-service.exe`.
//!
//! By default a Rust program for Windows imports `VCRUNTIME140.dll`. A PC without the Visual
//! C++ redistributable then cannot start the service, and the whole installer would look
//! broken. The desktop app already avoids this through `tauri-build`. This does the same for the
//! service: the runtime is linked statically, the Universal C Runtime (part of Windows 10 and
//! 11) stays dynamic. It is the build step of the crate `static_vcruntime`, written out here so
//! no new dependency is needed.

// A build script talks to cargo through standard output.
#![allow(
    clippy::print_stdout,
    reason = "cargo reads the link arguments from the build script's standard output"
)]

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    // Only the program itself: test programs keep the default runtime.
    for library in [
        "libvcruntimed.lib",
        "vcruntime.lib",
        "vcruntimed.lib",
        "libcmtd.lib",
        "msvcrt.lib",
        "msvcrtd.lib",
        "libucrt.lib",
        "libucrtd.lib",
    ] {
        println!("cargo:rustc-link-arg-bins=/NODEFAULTLIB:{library}");
    }
    for library in ["libcmt.lib", "libvcruntime.lib", "ucrt.lib"] {
        println!("cargo:rustc-link-arg-bins=/DEFAULTLIB:{library}");
    }
}
