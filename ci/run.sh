#!/usr/bin/env bash
set -euo pipefail

ci_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
cd -- "$(git rev-parse --show-toplevel)"

publication() {
    if ! command -v gitleaks >/dev/null; then
        printf '%s\n' 'CI publication requires gitleaks on PATH.' >&2
        return 1
    fi
    python3 "$ci_dir/../scripts/public-check" "$@"
}

require_nocturne_sdk() {
    if [[ -d crates/leash-ui ]]; then
        if [[ -z "${NOCTURNE_SDK_PREFIX:-}" ]]; then
            printf '%s\n' \
                'CI requires NOCTURNE_SDK_PREFIX pointing to a Release Nocturne SDK (install with scripts/nocturne-sdk.sh install <prefix>).' >&2
            return 1
        fi
        "$ci_dir/../scripts/nocturne-sdk.sh" check "$NOCTURNE_SDK_PREFIX"
    fi
}

usage() {
    printf '%s\n' \
        'Usage: ci/run.sh quick|full|rust|fmt|lint|build|test|meta' \
        '       ci/run.sh deny [advisories|bans|licenses|sources]' \
        '       ci/run.sh publication [--range REVISION]' >&2
    exit 2
}

run_rust_stage() {
    local stage=$1
    shift
    case $stage in
        fmt) cargo fmt --all -- --check ;;
        lint)
            require_nocturne_sdk
            cargo clippy --quiet --locked --workspace --all-targets --all-features -- -D warnings
            ;;
        deny) cargo deny --locked --all-features check "$@" ;;
        build)
            require_nocturne_sdk
            cargo build --quiet --locked --workspace --all-features
            ;;
        test)
            require_nocturne_sdk
            if [[ -z ${LEASH_TEST_DATABASE_URL:-} ]]; then
                local database
                database=$("$ci_dir/../scripts/test-postgres" start)
                eval "$database"
            fi
            cargo test --quiet --locked --workspace --all-features
            ;;
    esac
}

rust_checks() {
    local stage
    for stage in fmt lint deny; do
        printf 'CI: %s\n' "$stage"
        run_rust_stage "$stage"
    done
    # The system tests compile and start the real binaries. Build them just once.
    printf '%s\n' 'CI: build and test'
    run_rust_stage test
}

mode=${1:-quick}
[[ $# -eq 0 ]] || shift
case $mode in
    publication)
        if [[ $# -ne 0 ]]; then
            [[ $# -eq 2 && $1 == --range && -n $2 && $2 != -* ]] || usage
        fi
        publication "$@"
        ;;
    quick)
        [[ $# -eq 0 ]] || usage
        publication
        rust_checks
        ;;
    full)
        [[ $# -eq 0 ]] || usage
        publication
        rust_checks
        python3 "$ci_dir/test_publication.py"
        python3 "$ci_dir/test_rust.py"
        ;;
    rust)
        [[ $# -eq 0 ]] || usage
        rust_checks
        python3 "$ci_dir/test_rust.py"
        ;;
    deny)
        [[ $# -le 1 ]] || usage
        case ${1:-} in
            ''|advisories|bans|licenses|sources) run_rust_stage deny "$@" ;;
            *) usage ;;
        esac
        ;;
    fmt|lint|build|test)
        [[ $# -eq 0 ]] || usage
        run_rust_stage "$mode"
        ;;
    meta)
        [[ $# -eq 0 ]] || usage
        python3 "$ci_dir/test_publication.py"
        ;;
    *) usage ;;
esac
