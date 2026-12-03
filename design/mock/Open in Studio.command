#!/bin/sh
# Open a Leash mock screen in the Nocturne Studio.
#   ./"Open in Studio.command"                 choose one (macOS) or list them
#   ./"Open in Studio.command" 04              the screen whose name starts with 04
# The projects in studio/ are written by: python3 design/mock/build.py --studio
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
studio=${NOCTURNE_STUDIO:-$(command -v nocturne-studio || true)}
if [ -z "$studio" ]; then
    for place in "${NOCTURNE:-$HOME/nocturne-sdk}" "$HOME"/nocturne-sdk/*; do
        [ -x "$place/build-apps/studio/nocturne-studio" ] && studio="$place/build-apps/studio/nocturne-studio" && break
    done
fi
if [ ! -x "$studio" ]; then
    echo "Set NOCTURNE_STUDIO to your nocturne-studio executable and open this again." >&2
    exit 1
fi
if [ ! -d "$here/studio" ]; then
    echo "No projects yet. Run: python3 design/mock/build.py --studio" >&2
    exit 1
fi
project=
if [ "$#" -gt 0 ]; then
    for candidate in "$here"/studio/"$1"*.nocturne.json; do
        [ -e "$candidate" ] && project=$candidate && break
    done
    [ -n "$project" ] || { echo "No screen starts with '$1'. There are:" >&2; ls "$here/studio" >&2; exit 1; }
elif command -v osascript >/dev/null 2>&1; then
    project=$(osascript - "$here/studio" <<'APPLESCRIPT'
on run argv
    set folderPath to POSIX file (item 1 of argv) as alias
    try
        return POSIX path of (choose file with prompt "Choose a Leash mock screen to open in the Studio" default location folderPath)
    on error number -128
        return ""
    end try
end run
APPLESCRIPT
)
else
    ls "$here/studio"
    echo "Pass the start of a name, for example: 04" >&2
    exit 0
fi
[ -n "$project" ] || exit 0
exec "$studio" "$project"
