//! Embeds the Windows resources (`packaging/windows/gui.rc`: the application icon and the VERSIONINFO block) into the
//! `OpenPhotoAI` binary. It does nothing for any other target.
//!
//! It embeds no manifest: GPUI's build script already links one into every executable that links GPUI.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    // The build script is compiled for the host, so the target is read from the environment, not from `cfg!`.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        windows::embed_resources();
    }
}

// `embed-resource` is a Windows-only build-dependency: a Windows target is built on a Windows host (as the release
// does), and a cross-build from another host links no resources.
#[cfg(windows)]
mod windows {
    use std::env;

    pub fn embed_resources() {
        const RC: &str = "packaging/windows/gui.rc";
        println!("cargo:rerun-if-changed={RC}");
        println!("cargo:rerun-if-changed=packaging/icons/icon.ico");

        let var = |name: &str| env::var(name).unwrap_or_else(|_| panic!("cargo sets {name}"));
        let macros = [
            format!("OPAI_VERSION_MAJOR={}", var("CARGO_PKG_VERSION_MAJOR")),
            format!("OPAI_VERSION_MINOR={}", var("CARGO_PKG_VERSION_MINOR")),
            format!("OPAI_VERSION_PATCH={}", var("CARGO_PKG_VERSION_PATCH")),
            format!("OPAI_VERSION={}", var("CARGO_PKG_VERSION")),
        ];

        embed_resource::compile_for(RC, ["OpenPhotoAI"], &macros)
            .manifest_optional()
            .unwrap_or_else(|error| panic!("could not embed the Windows resources: {error}"));
    }
}

#[cfg(not(windows))]
mod windows {
    pub fn embed_resources() {
        println!("cargo:warning=the Windows resources (icon, VERSIONINFO) are only embedded when building on Windows");
    }
}
