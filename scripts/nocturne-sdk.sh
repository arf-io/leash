#!/usr/bin/env bash
set -euo pipefail

# Build, install, and verify the pinned public Nocturne SDK 2 (Release build).
# Used by local workstations and CI runners on macOS and Linux.

readonly NOCTURNE_REPO="https://github.com/arf-io/nocturne-sdk.git"
# Commit for tag Nocturne-v2.0.1 in the public repository.
readonly NOCTURNE_COMMIT="19b46eac8e1b3a0335492def1125c5978e125e37"

usage() {
    printf '%s\n' \
        'Usage: scripts/nocturne-sdk.sh commit' \
        '       scripts/nocturne-sdk.sh check <prefix>' \
        '       scripts/nocturne-sdk.sh resolve' \
        '       scripts/nocturne-sdk.sh exec <command> [arguments...]' \
        '       scripts/nocturne-sdk.sh install <prefix> [work-dir]' >&2
    exit 2
}

find_cmake_dir() {
    local prefix=$1
    if [[ -d "$prefix/lib/cmake/Nocturne" ]]; then
        printf '%s\n' "$prefix/lib/cmake/Nocturne"
        return 0
    fi
    if [[ -d "$prefix/lib64/cmake/Nocturne" ]]; then
        printf '%s\n' "$prefix/lib64/cmake/Nocturne"
        return 0
    fi
    return 1
}

is_existing_sdk_install() {
    local prefix=$1
    [[ -f "$prefix/share/nocturne/pinned-commit" ]] && return 0
    check_prefix "$prefix" 2>/dev/null && return 0
    return 1
}

dir_is_non_empty() {
    local dir=$1
    [[ -d "$dir" ]] || return 1
    [[ -n "$(ls -A "$dir")" ]]
}

check_prefix() {
    local prefix=${1:-}
    [[ -n "$prefix" ]] || usage

    if [[ ! -d "$prefix" ]]; then
        printf '%s\n' 'nocturne-sdk: install prefix directory does not exist' >&2
        return 1
    fi

    local cmake_dir
    if ! cmake_dir=$(find_cmake_dir "$prefix"); then
        printf '%s\n' 'nocturne-sdk: missing CMake package files (lib/cmake/Nocturne)' >&2
        return 1
    fi

    if [[ -f "$cmake_dir/NocturneTargets-debug.cmake" ]]; then
        printf '%s\n' 'nocturne-sdk: refused Debug SDK build; Release build is required' >&2
        return 1
    fi

    if [[ ! -f "$cmake_dir/NocturneTargets-release.cmake" ]]; then
        printf '%s\n' 'nocturne-sdk: missing NocturneTargets-release.cmake; Release build is required' >&2
        return 1
    fi

    local lib_dir
    lib_dir=$(dirname "$(dirname "$cmake_dir")")

    local lib
    for lib in \
        libnocturne.a \
        libnocturne_posix_host.a \
        libnocturne_graph.a \
        libnocturne_spatial.a \
        libnocturne_simulation.a; do
        if [[ ! -f "$lib_dir/$lib" ]]; then
            printf 'nocturne-sdk: missing required static library %s\n' "$lib" >&2
            return 1
        fi
    done

    local header
    for header in \
        nocturne/scene.h \
        nocturne/posix_host.h \
        nocturne/scene_graph.h \
        nocturne/scene_spatial.h \
        nocturne/scene_simulation.h; do
        if [[ ! -f "$prefix/include/$header" ]]; then
            printf 'nocturne-sdk: missing required header %s\n' "$header" >&2
            return 1
        fi
    done

    return 0
}

install_prefix() {
    local prefix=${1:-}
    local work_dir=${2:-}
    [[ -n "$prefix" ]] || usage

    if [[ -e "$prefix" && ! -d "$prefix" ]]; then
        printf '%s\n' 'nocturne-sdk: refused install target because it exists and is not a directory' >&2
        return 1
    fi

    local stamp="$prefix/share/nocturne/pinned-commit"
    if check_prefix "$prefix" 2>/dev/null && [[ -f "$stamp" ]] && [[ "$(cat "$stamp")" == "$NOCTURNE_COMMIT" ]]; then
        printf 'nocturne-sdk: Release SDK already installed at pinned commit %s\n' "$NOCTURNE_COMMIT"
        return 0
    fi

    if dir_is_non_empty "$prefix" && ! is_existing_sdk_install "$prefix"; then
        printf '%s\n' \
            'nocturne-sdk: refused to overwrite non-empty directory that is not a prior Nocturne SDK install' >&2
        return 1
    fi

    local cleanup_work=0
    if [[ -z "$work_dir" ]]; then
        if [[ -n "${LEASH_BUILD_ROOT:-}" ]]; then
            work_dir=$(mktemp -d "$LEASH_BUILD_ROOT/nocturne-work.XXXXXX")
        else
            work_dir=$(mktemp -d)
        fi
        cleanup_work=1
    else
        mkdir -p "$work_dir"
    fi

    local src_dir="$work_dir/src"
    local build_dir="$work_dir/build"
    local stage_dir="$work_dir/stage"

    if [[ ! -d "$src_dir/.git" ]]; then
        git init -q "$src_dir"
        git -C "$src_dir" remote add origin "$NOCTURNE_REPO"
    fi
    git -C "$src_dir" fetch --depth 1 origin "$NOCTURNE_COMMIT"
    git -C "$src_dir" checkout -q --detach FETCH_HEAD

    rm -rf "$stage_dir"
    mkdir -p "$stage_dir"

    # Build and stage completely before touching any existing install prefix.
    local cmake_cc_args=()
    if [[ -z "${CC:-}" ]]; then
        if command -v clang >/dev/null 2>&1; then
            cmake_cc_args=(-DCMAKE_C_COMPILER=clang)
        elif cc --version 2>/dev/null | grep -q 'Free Software Foundation'; then
            # Keep GCC diagnostics visible while working around warnings in the pinned SDK.
            cmake_cc_args=("-DCMAKE_C_FLAGS=${CFLAGS:+$CFLAGS }-Wno-error=format-truncation -Wno-error=maybe-uninitialized")
        fi
    fi

    cmake -S "$src_dir" -B "$build_dir" \
        "${cmake_cc_args[@]}" \
        -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_INSTALL_LIBDIR=lib \
        -DNOCTURNE_BUILD_EXAMPLES=OFF \
        -DBUILD_TESTING=OFF \
        -DNOCTURNE_BUILD_GRAPH=ON \
        -DNOCTURNE_BUILD_SPATIAL=ON \
        -DNOCTURNE_BUILD_SIMULATION=ON \
        -DNOCTURNE_BUILD_POSIX_HOST=ON \
        -DCMAKE_INSTALL_PREFIX="$stage_dir"

    cmake --build "$build_dir" --parallel
    cmake --install "$build_dir"

    mkdir -p "$stage_dir/share/nocturne"
    printf '%s\n' "$NOCTURNE_COMMIT" > "$stage_dir/share/nocturne/pinned-commit"
    check_prefix "$stage_dir"

    # Never remove the target prefix directory: overlay only staged SDK files
    # so unrelated files in a shared prefix are preserved. Remove only a stale
    # Debug CMake target file owned by a prior Nocturne SDK install.
    mkdir -p "$prefix"
    rm -f \
        "$prefix/lib/cmake/Nocturne/NocturneTargets-debug.cmake" \
        "$prefix/lib64/cmake/Nocturne/NocturneTargets-debug.cmake"
    cp -R "$stage_dir/." "$prefix/"

    if [[ "$cleanup_work" -eq 1 ]]; then
        rm -rf "$work_dir"
    fi

    check_prefix "$prefix"
    printf 'nocturne-sdk: installed Release SDK at %s\n' "$NOCTURNE_COMMIT"
}

# Publish the automatic install only once it is complete. A concurrent build may
# install the same pinned SDK first, in which case its prefix is used.
bootstrap_prefix() (
    prefix=$1
    stage=$(mktemp -d "${prefix%/*}/.nocturne-install.XXXXXXXX")
    trap 'rm -rf -- "$stage"' EXIT
    install_prefix "$stage/sdk" "$stage/work"
    python3 - "$stage/sdk" "$prefix" <<'PY'
import errno
import os
import sys

try:
    os.rename(sys.argv[1], sys.argv[2])
except OSError as error:
    if error.errno not in (errno.EEXIST, errno.ENOTEMPTY):
        raise
PY
)

resolve_prefix() {
    local prefix=${NOCTURNE_SDK_PREFIX:-} root stamp
    if [[ -z "$prefix" ]]; then
        root=${LEASH_BUILD_ROOT:-${TMPDIR:-/tmp}/leash-build-$(id -u)}
        (umask 077; mkdir -p -- "$root")
        if [[ -z ${LEASH_BUILD_ROOT:-} && ( ! -O "$root" || -L "$root" ) ]]; then
            printf '%s\n' 'nocturne-sdk: default cache must be a directory owned by the current user' >&2
            return 1
        fi
        prefix="$root/nocturne-$NOCTURNE_COMMIT-$(uname -s)-$(uname -m)"
        if [[ ! -e "$prefix" && ! -L "$prefix" ]]; then
            bootstrap_prefix "$prefix" >&2
        fi
        stamp="$prefix/share/nocturne/pinned-commit"
        if [[ ! -f "$stamp" || "$(cat "$stamp")" != "$NOCTURNE_COMMIT" ]]; then
            printf '%s\n' 'nocturne-sdk: automatic cache does not contain the pinned SDK' >&2
            return 1
        fi
    fi
    if ! check_prefix "$prefix"; then
        if [[ -n "${NOCTURNE_SDK_PREFIX:-}" ]]; then
            printf '%s\n' \
                'nocturne-sdk: NOCTURNE_SDK_PREFIX should name the root of an installed Release SDK.' \
                'To use the automatic SDK install, run env -u NOCTURNE_SDK_PREFIX scripts/build --release' >&2
        fi
        return 1
    fi
    (cd -- "$prefix" && pwd -P)
}

find_libclang() {
    local developer= brew_llvm= candidate library
    if [[ -n ${LIBCLANG_PATH:-} ]]; then
        return 0
    fi
    if [[ $(uname -s) == Darwin ]]; then
        developer=$(xcode-select -p 2>/dev/null || true)
        brew_llvm=$(brew --prefix llvm 2>/dev/null || true)
    fi
    for candidate in \
        "${developer:+$developer/usr/lib}" \
        "${developer:+$developer/Toolchains/XcodeDefault.xctoolchain/usr/lib}" \
        "${brew_llvm:+$brew_llvm/lib}" \
        /usr/lib/llvm-*/lib /usr/local/lib /usr/lib/*-linux-gnu /usr/lib64 /usr/lib; do
        [[ -n "$candidate" ]] || continue
        for library in "$candidate"/libclang.so* "$candidate"/libclang-[0-9]*.so* "$candidate"/libclang.dylib; do
            if [[ -f "$library" ]]; then
                export LIBCLANG_PATH="$candidate"
                return 0
            fi
        done
    done
    printf '%s\n' 'nocturne-sdk: install libclang or set LIBCLANG_PATH to its library directory' >&2
    return 1
}

cmd=${1:-}
[[ $# -gt 0 ]] || usage
shift

case "$cmd" in
    commit)
        [[ $# -eq 0 ]] || usage
        printf '%s\n' "$NOCTURNE_COMMIT"
        ;;
    check)
        [[ $# -eq 1 ]] || usage
        check_prefix "$1"
        printf 'nocturne-sdk: Release SDK check passed\n'
        ;;
    resolve)
        [[ $# -eq 0 ]] || usage
        resolve_prefix
        ;;
    exec)
        [[ $# -ge 1 ]] || usage
        if ! command -v cmake >/dev/null; then
            printf '%s\n' 'nocturne-sdk: building Leash requires CMake on PATH' >&2
            exit 1
        fi
        find_libclang
        NOCTURNE_SDK_PREFIX=$("$0" resolve)
        export NOCTURNE_SDK_PREFIX
        exec "$@"
        ;;
    install)
        [[ $# -ge 1 && $# -le 2 ]] || usage
        install_prefix "$@"
        ;;
    *)
        usage
        ;;
esac
