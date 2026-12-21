//! Locates `core-ui.lib` (MSVC import library) and tells rustc how to link.
//!
//! Search order:
//!   1. `CORE_UI_LIB_DIR` environment variable
//!   2. `<workspace>/vendor/core-ui/lib`, `<workspace>/vendor/core-ui`
//!   3. `<crate>/lib`, `<crate>`
//!
//! Copy `core-ui.lib` into `vendor/core-ui/lib/` (see README) or point
//! `CORE_UI_LIB_DIR` at the build output of the core-ui repository.

use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=CORE_UI_LIB_DIR");

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let workspace_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| manifest_dir.clone());

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(dir) = std::env::var("CORE_UI_LIB_DIR") {
        if !dir.trim().is_empty() {
            candidates.push(PathBuf::from(dir));
        }
    }
    for base in [&workspace_root, &manifest_dir] {
        for rel in [
            "vendor/core-ui/lib",
            "vendor/core-ui",
            "../vendor/core-ui/lib",
            "../vendor/core-ui",
            "lib",
            ".",
        ] {
            candidates.push(base.join(rel));
        }
    }

    let found = candidates
        .iter()
        .find(|dir| dir.join("core-ui.lib").exists() || dir.join("core-ui.dll").exists());

    match found {
        Some(dir) => {
            let dir = dir.canonicalize().unwrap_or_else(|_| dir.clone());
            println!("cargo:rustc-link-search=native={}", dir.display());
            println!("cargo:warning=core-ui: linking against {}", dir.display());
        }
        None => {
            println!(
                "cargo:warning=core-ui.lib not found. Set CORE_UI_LIB_DIR or put the \
                 import library in vendor/core-ui/lib/. Linking will fail otherwise."
            );
        }
    }

    println!("cargo:rustc-link-lib=dylib=core-ui");

    // The DLL has to sit next to the executable on Windows; mirror it into the
    // cargo output directory so `cargo run` works without extra steps.
    if let Some(dir) = found {
        if let Ok(out_dir) = std::env::var("OUT_DIR") {
            if let Some(profile_dir) = Path::new(&out_dir).ancestors().nth(3) {
                let dll = dir.join("core-ui.dll");
                if dll.exists() {
                    let dest = profile_dir.join("core-ui.dll");
                    let _ = std::fs::copy(&dll, &dest);
                }
            }
        }
    }
}
