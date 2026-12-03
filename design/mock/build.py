#!/usr/bin/env python3
"""Build and render the Leash mock screens.

    python3 design/mock/build.py                 # every screen, settled (4.5 s in)
    python3 design/mock/build.py 01 04           # only screens whose name starts so
    python3 design/mock/build.py --times 0,900,4500             # several moments, stacked
    python3 design/mock/build.py --sizes 84x26,124x38,200x56    # layout check at other sizes
    python3 design/mock/build.py --animate --book               # moving pictures and design/book/index.html
    python3 design/mock/build.py --studio                       # design/mock/studio/*.nocturne.json, to open in the Studio

Writes design/mock/scenes/NAME.json (the Nocturne scene document) and
design/mock/render/NAME.png (frames at the given times, stacked top to bottom).

Needs the Nocturne SDK 2 source tree and Pillow. The scene runner is built on first use.
    NOCTURNE     the SDK source tree (default: ~/nocturne-sdk or a checkout inside it)
    SCENE_JSON   a built examples/scene-json `scene_json` to use instead of building one
"""
import importlib
import inspect
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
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
CELLS2PNG = os.path.join(NOCTURNE, "tools", "render", "cells2png.py")
SCREENS = ["s01_pack", "s02_agent", "s03_lens", "s04_file", "s05_hold", "s06_chief", "s07_launch", "s08_proof",
           "s09_wire", "s10_rules", "s11_table", "s12_hosts", "s13_models", "s14_memory", "s15_git",
           "s16_strata", "s17_motion"]


def ensure_runner():
    """Build the SDK's scene runner into design/mock/.build/scene when it is not there yet."""
    if os.path.exists(SCENE_JSON):
        return True
    if "SCENE_JSON" in os.environ:
        print("SCENE_JSON=%s does not exist" % SCENE_JSON)
        return False
    source = os.path.join(NOCTURNE, "examples", "scene-json")
    prefix = os.path.join(HERE, ".build", "sdk-install")          # the optimized SDK `play` builds, when present
    if not os.path.isdir(prefix):
        prefix = os.path.join(NOCTURNE, "install")
    if not os.path.isdir(source) or not os.path.isdir(prefix):
        print("Need the Nocturne SDK 2: set NOCTURNE to its source tree (with an install/), or SCENE_JSON to a built scene_json.")
        return False
    print("building the scene runner into design/mock/.build/scene ...")
    out = os.path.dirname(SCENE_JSON)
    for argv in (["cmake", "-S", source, "-B", out, "-DCMAKE_PREFIX_PATH=" + prefix, "-DCMAKE_BUILD_TYPE=Release"],
                 ["cmake", "--build", out, "-j"]):
        done = subprocess.run(argv, capture_output=True, text=True)
        if done.returncode:
            print((done.stderr or done.stdout)[-800:])
            return False
    return os.path.exists(SCENE_JSON)


def render(path, name, times, size, out):
    with tempfile.TemporaryDirectory() as tmp:
        dumps = []
        for t in times:
            dump = os.path.join(tmp, "%s-%05d.cells" % (name, t))
            argv = [SCENE_JSON, path, "--time", str(t), "--dump", dump]
            if size:
                argv += ["--size", size]
            done = subprocess.run(argv, capture_output=True, text=True)
            if done.returncode:
                print("  REFUSED %s @%d: %s" % (name, t, (done.stderr or done.stdout).strip()))
                return False
            dumps.append(dump)
        done = subprocess.run([sys.executable, CELLS2PNG, *dumps, out, "--cell", "9x19", "--columns", "1"],
                              capture_output=True, text=True)
        if done.returncode:
            print("  PNG FAILED %s: %s" % (name, done.stderr.strip()[-400:]))
            return False
    return True


def animate(path, name, out, step=250, last=4250, hold=2500):
    """The screen arriving, as an animated PNG: one frame every `step` ms, then a hold."""
    from PIL import Image
    frames = []
    with tempfile.TemporaryDirectory() as tmp:
        for t in range(0, last + 1, step):
            dump, png = os.path.join(tmp, "f.cells"), os.path.join(tmp, "f%05d.png" % t)
            if subprocess.run([SCENE_JSON, path, "--time", str(t), "--dump", dump], capture_output=True).returncode:
                return False
            if subprocess.run([sys.executable, CELLS2PNG, dump, png, "--cell", "9x19"], capture_output=True).returncode:
                return False
            frames.append(Image.open(png).convert("RGB").copy())
    durations = [step] * (len(frames) - 1) + [hold]
    frames[0].save(out, save_all=True, append_images=frames[1:], duration=durations, loop=0, format="PNG")
    return True


def studio(path, name):
    """design/mock/studio/NAME.nocturne.json: the screen as a Nocturne Studio project.

    The Studio imports a program that holds scene commands, so the document is wrapped in a
    one-line Python program first. A Studio project has no place for scene values or style
    rules, so the reactive size rules are left out there (design/NOCTURNE-CONTRIBUTIONS.md, C9);
    the project shows the screen at its design size."""
    import shutil
    exe = os.environ.get("NOCTURNE_STUDIO", os.path.join(NOCTURNE, "build-apps", "studio", "nocturne-studio"))
    if not os.path.exists(exe):
        print("  no Studio at %s (set NOCTURNE_STUDIO)" % exe)
        return False
    out_dir = os.path.join(HERE, "studio")
    os.makedirs(out_dir, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        program = os.path.join(tmp, "leash_%s.py" % name.replace("-", "_"))
        with open(path) as handle, open(program, "w") as out:
            out.write("# A Leash mock screen as a program the Nocturne Studio imports.\nSCENE = r\'\'\'%s\'\'\'\n" % handle.read().strip())
        done = subprocess.run([exe, "--import", program, "--export", os.path.join(tmp, "out")], capture_output=True, text=True)
        project = os.path.join(tmp, "out", "project.json")
        if done.returncode or not os.path.exists(project):
            print("  STUDIO REFUSED %s: %s" % (name, (done.stderr or done.stdout).strip()[-300:]))
            return False
        shutil.copyfile(project, os.path.join(out_dir, name + ".nocturne.json"))
    return True


def book(scenes):
    """design/book/index.html: every screen, moving and settled, with what it is for."""
    import html
    parts = []
    for scene, doc in scenes:
        text = html.escape(doc.strip())
        head, _, body = text.partition("\n")
        body = "".join("<p>%s</p>" % para.replace("\n", " ") for para in body.strip().split("\n\n") if para.strip())
        moving = "../mock/render/%s.apng" % scene.name
        still = "../mock/render/%s.png" % scene.name
        # The moving picture is not kept in Git (build.py --animate makes it); fall back to the still.
        parts.append('<section id="%s"><h2>%s</h2>%s<a href="%s"><img src="%s" alt="%s" loading="lazy" onerror="this.onerror=null;this.src=\'%s\'"></a>'
                     '<p class="files">scene <code>design/mock/scenes/%s.json</code> · Studio <code>design/mock/studio/%s.nocturne.json</code>'
                     ' · still <a href="%s">png</a></p></section>'
                     % (scene.name, head, body, still, moving, html.escape(scene.heading), still, scene.name, scene.name, still))
    nav = " ".join('<a href="#%s">%s</a>' % (scene.name, scene.name) for scene, _ in scenes)
    page = """<!doctype html><meta charset="utf-8"><title>Leash · screens</title>
<style>
 body{background:#0a0d14;color:#b4bfd6;font:15px/1.55 ui-monospace,SFMono-Regular,Menlo,monospace;margin:0;padding:32px 40px 80px}
 h1{color:#eef2fb;letter-spacing:.5em;font-size:20px;font-weight:500} h2{color:#eef2fb;font-size:16px;font-weight:600;margin:56px 0 6px}
 p{max-width:92ch;margin:6px 0;color:#8f9bb5} a{color:#7fe0c0;text-decoration:none} nav{margin:14px 0 8px;display:flex;flex-wrap:wrap;gap:6px 16px}
 img{display:block;max-width:100%%;border:1px solid #252c3d;border-radius:6px;margin:14px 0 4px} code{color:#b9a3f5} .files{font-size:12px;color:#68748f}
 .lead{color:#b4bfd6;max-width:92ch}
</style>
<h1>L E A S H</h1>
<p class="lead">Mock screens for the Leash experience specification. Every frame is drawn by the Nocturne SDK 2 from a scene document of stock
components; all names, hashes and costs are invented. Each picture plays the screen's arrival, then holds.
Play them live in a terminal with <code>python3 design/mock/play.py</code>.</p>
<nav>%s</nav>
%s
""" % (nav, "\n".join(parts))
    os.makedirs(os.path.join(HERE, "..", "book"), exist_ok=True)
    out = os.path.normpath(os.path.join(HERE, "..", "book", "index.html"))
    with open(out, "w") as handle:
        handle.write(page)
    return out


def main(argv):
    sizes, times, picks = [None], [4500], []
    moving = make_book = to_studio = False
    i = 0
    while i < len(argv):
        if argv[i] == "--studio":
            to_studio = True
            i += 1
            continue
        if argv[i] == "--animate":
            moving = True
            i += 1
            continue
        if argv[i] == "--book":
            make_book = True
            i += 1
            continue
        if argv[i] == "--sizes":
            sizes = argv[i + 1].split(",")
            i += 2
        elif argv[i] == "--times":
            times = [int(t) for t in argv[i + 1].split(",")]
            i += 2
        else:
            picks.append(argv[i])
            i += 1
    if not ensure_runner():
        return 1
    os.makedirs(os.path.join(HERE, "scenes"), exist_ok=True)
    os.makedirs(os.path.join(HERE, "render"), exist_ok=True)
    ok = True
    built = []
    for module in SCREENS:
        loaded = importlib.import_module(module)
        builder = loaded.build
        scene = builder()
        built.append((scene, loaded.__doc__ or scene.heading))
        if picks and not any(scene.name.startswith(p) for p in picks):
            continue
        path = scene.write(os.path.join(HERE, "scenes"))
        if to_studio:
            good = studio(path, scene.name)
            ok = ok and good
            print("%s %-22s studio project" % ("ok  " if good else "FAIL", scene.name))
        if moving:
            good = animate(path, scene.name, os.path.join(HERE, "render", scene.name + ".apng"))
            ok = ok and good
            print("%s %-22s moving" % ("ok  " if good else "FAIL", scene.name))
        for size in sizes:
            suffix = "" if size is None else "@" + size
            out = os.path.join(HERE, "render", scene.name + suffix + ".png")
            shown = path
            if size is not None:
                # A reactive screen is rebuilt at the asked size, so its /view values match the
                # window as they would after a resize; other screens are only re-laid-out.
                if "size" in inspect.signature(builder).parameters:
                    sized = builder(size=tuple(int(n) for n in size.split("x")))
                    sized.name = scene.name + "@" + size
                    shown = sized.write(os.path.join(HERE, "scenes"))
            good = render(shown, scene.name, times, size, out)
            ok = ok and good
            print("%s %-22s %4d steps  %s" % ("ok  " if good else "FAIL", scene.name + suffix, len(scene.steps), out if good else ""))
    if make_book:
        print("book", book(built))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
