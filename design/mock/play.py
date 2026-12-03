#!/usr/bin/env python3
"""Play the Leash mock screens in this terminal, in colour, with their motion.

    python3 design/mock/play.py            # start at the first screen
    python3 design/mock/play.py 16         # start at the screen whose name starts with 16

    n / tab / right   next screen         p / left   previous screen
    1..9, 0           jump to that place  r / space  play the screen's arrival again
    q                 quit

Every frame is drawn by the Nocturne SDK 2 scene runner from the same scene
document the Studio opens; this script only turns the runner's cell dump into
terminal colour. The screen is laid out at the size of this terminal (at least
80 x 25), and reactive screens are told that size the way the real host will
tell them: by writing /view/columns and /view/rows.

This is the zero-build fallback: it runs the scene from zero for each frame, so
expect about five frames a second. `design/mock/play` is the real player: one
live scene, in process, at 30 to 60 frames a second.

    SCENE_JSON   path of the built examples/scene-json `scene_json`
    NOCTURNE     path of the Nocturne SDK source tree (default: ~/nocturne-sdk or a checkout inside it)
"""
import glob
import json
import os
import select
import shutil
import subprocess
import sys
import tempfile
import termios
import time
import tty

HERE = os.path.dirname(os.path.abspath(__file__))
def find_sdk():
    """The Nocturne SDK source tree: $NOCTURNE, else ~/nocturne-sdk, else a checkout inside it."""
    import glob
    named = os.environ.get("NOCTURNE")
    places = [named] if named else [os.path.expanduser("~/nocturne-sdk")] + sorted(glob.glob(os.path.expanduser("~/nocturne-sdk/*")))
    for place in places:
        if place and os.path.exists(os.path.join(place, "apps", "kit", "nk_app.c")):
            return place
    return named or os.path.expanduser("~/nocturne-sdk")


NOCTURNE = find_sdk()
SCENE_JSON = os.environ.get("SCENE_JSON", os.path.join(HERE, ".build", "scene", "scene_json"))
LOOP_SECONDS = 24.0


def scenes():
    return sorted(p for p in glob.glob(os.path.join(HERE, "scenes", "*.json")) if "@" not in p and not p.endswith(".feed.json"))


def frame(document, columns, rows, millis, tmp):
    """One frame of a scene document at a size and time, as a string of terminal colour."""
    doc = dict(document)
    doc["size"] = [columns, rows]
    steps = []
    for step in document["steps"]:
        if step.get("op") == "define" and step.get("path") in ("/view/columns", "/view/rows"):
            step = dict(step, value=columns if step["path"].endswith("columns") else rows)
        steps.append(step)
    doc["steps"] = steps
    source, dump = os.path.join(tmp, "scene.json"), os.path.join(tmp, "frame.cells")
    with open(source, "w") as handle:
        json.dump(doc, handle, ensure_ascii=False)
    done = subprocess.run([SCENE_JSON, source, "--time", str(millis), "--dump", dump], capture_output=True, text=True)
    if done.returncode:
        return "\x1b[H\x1b[0m" + (done.stderr or done.stdout).strip() + "\x1b[K"
    grid = [[(" ", 0, 0)] * columns for _ in range(rows)]
    with open(dump, encoding="utf-8") as handle:
        for line in handle:
            parts = line.split()
            if len(parts) < 5:
                continue
            x, y, scalar, fg, bg = (int(v) for v in parts[:5])
            if 0 <= x < columns and 0 <= y < rows:
                grid[y][x] = (chr(scalar) if scalar >= 32 else " ", fg, bg)
    out, last = ["\x1b[H"], (None, None)
    for y, row in enumerate(grid):
        if y:
            out.append("\r\n")
        for glyph, fg, bg in row:
            if (fg, bg) != last:
                out.append("\x1b[38;2;%d;%d;%dm\x1b[48;2;%d;%d;%dm" % (fg >> 16 & 255, fg >> 8 & 255, fg & 255,
                                                                      bg >> 16 & 255, bg >> 8 & 255, bg & 255))
                last = (fg, bg)
            out.append(glyph)
    out.append("\x1b[0m")
    return "".join(out)


def main(argv):
    paths = scenes()
    if not paths:
        print("No scenes. Run: python3 design/mock/build.py")
        return 1
    if not os.path.exists(SCENE_JSON):
        print("Set SCENE_JSON to the Nocturne scene runner (examples/scene-json, built). Looked for %s" % SCENE_JSON)
        return 1
    index = 0
    if argv and not argv[0].startswith("-"):
        index = next((i for i, p in enumerate(paths) if os.path.basename(p).startswith(argv[0])), 0)
    if "--once" in argv:                                   # one frame to stdout, for checks and pipes
        size = shutil.get_terminal_size((160, 48))
        with tempfile.TemporaryDirectory() as tmp, open(paths[index]) as handle:
            sys.stdout.write(frame(json.load(handle), max(80, size.columns), max(25, size.lines), 3000, tmp) + "\n")
        return 0
    if not sys.stdin.isatty() or not sys.stdout.isatty():
        print("play.py needs a terminal. Use --once for a single frame.")
        return 1
    keys = sys.stdin.fileno()
    saved = termios.tcgetattr(keys)
    with tempfile.TemporaryDirectory() as tmp:
        try:
            tty.setcbreak(keys)
            sys.stdout.write("\x1b[?1049h\x1b[?25l\x1b[2J")
            document, began = None, time.monotonic()
            while True:
                if document is None:
                    with open(paths[index]) as handle:
                        document = json.load(handle)
                    began = time.monotonic()
                size = shutil.get_terminal_size((160, 48))
                elapsed = (time.monotonic() - began) % LOOP_SECONDS
                sys.stdout.write(frame(document, max(80, size.columns), max(25, size.lines), int(elapsed * 1000), tmp))
                sys.stdout.flush()
                if not select.select([keys], [], [], 0.02)[0]:
                    continue
                key = os.read(keys, 8).decode(errors="replace")
                if key in ("q", "\x03"):
                    break
                if key in ("n", "\t", "\x1b[C"):
                    index, document = (index + 1) % len(paths), None
                elif key in ("p", "\x1b[D"):
                    index, document = (index - 1) % len(paths), None
                elif key in ("r", " "):
                    began = time.monotonic()
                elif key.isdigit():
                    want = "%02d" % (10 if key == "0" else int(key))
                    hit = next((i for i, p in enumerate(paths) if os.path.basename(p).startswith(want)), None)
                    if hit is not None:
                        index, document = hit, None
        finally:
            termios.tcsetattr(keys, termios.TCSADRAIN, saved)
            sys.stdout.write("\x1b[0m\x1b[?25h\x1b[?1049l")
            sys.stdout.flush()
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
