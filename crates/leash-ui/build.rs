use std::env;
use std::path::{Path, PathBuf};

fn find_cmake_dir(prefix: &Path) -> Option<PathBuf> {
    let lib = prefix.join("lib").join("cmake").join("Nocturne");
    if lib.is_dir() {
        return Some(lib);
    }
    let lib64 = prefix.join("lib64").join("cmake").join("Nocturne");
    if lib64.is_dir() {
        return Some(lib64);
    }
    None
}

fn main() {
    println!("cargo:rerun-if-env-changed=NOCTURNE_SDK_PREFIX");

    let Some(prefix_os) = env::var_os("NOCTURNE_SDK_PREFIX") else {
        panic!(
            "NOCTURNE_SDK_PREFIX is not set; install a Release Nocturne SDK with scripts/nocturne-sdk.sh"
        );
    };
    let prefix = PathBuf::from(prefix_os);
    let Some(cmake_dir) = find_cmake_dir(&prefix) else {
        panic!(
            "NOCTURNE_SDK_PREFIX does not contain lib/cmake/Nocturne; install a Release Nocturne SDK with scripts/nocturne-sdk.sh"
        );
    };

    let debug_targets = cmake_dir.join("NocturneTargets-debug.cmake");
    let release_targets = cmake_dir.join("NocturneTargets-release.cmake");
    println!("cargo:rerun-if-changed={}", debug_targets.display());
    println!("cargo:rerun-if-changed={}", release_targets.display());

    if debug_targets.is_file() {
        panic!(
            "NOCTURNE_SDK_PREFIX points to a Debug Nocturne SDK build (NocturneTargets-debug.cmake found); a Release build is required"
        );
    }
    if !release_targets.is_file() {
        panic!(
            "NOCTURNE_SDK_PREFIX is missing NocturneTargets-release.cmake; a Release Nocturne SDK build is required"
        );
    }
}
