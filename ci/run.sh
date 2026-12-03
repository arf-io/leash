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

usage() {
    printf '%s\n' 'Usage: ci/run.sh quick|full|meta|publication [--range REVISION]' >&2
    exit 2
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
        ;;
    full)
        [[ $# -eq 0 ]] || usage
        publication
        python3 "$ci_dir/test_publication.py"
        ;;
    meta)
        [[ $# -eq 0 ]] || usage
        python3 "$ci_dir/test_publication.py"
        ;;
    *) usage ;;
esac
