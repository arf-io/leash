"""16 · STRATA: all of it, in depth.

The same records as every other screen, drawn in three dimensions that each
mean one thing. Left to right is time, ending at the wall of now. Front to back
is who: one lane per agent, in its hue. Top to bottom is how far a record is
from intent: five planes, INTENT, MIND, HANDS, WORLD, PROOF. A cause always
sits above its effect, so a causal chain is a thread that falls through the
planes. Flatten any one plane and it is a feed on the 2D desk.

Built from one stock `model-view`: plane outlines and lanes are its lines,
records are its points, the wall of now is its mesh. Labels are laid over it
by projecting their anchors with the same camera.
"""
import math
import random
from leashkit import Scene, P, MARK, GRADE, rows, cols, GROW, fit, mix
from chrome import frame
from world import AGENTS, A

PLANES = [("INTENT", 9.0, "told · asked · delegated", MARK["prompt"]), ("MIND", 4.5, "exchanges · thinking · prose", MARK["wire"]),
          ("HANDS", 0.0, "tool calls · commands", MARK["tool"]), ("WORLD", -4.5, "files · processes · network", MARK["edit"]),
          ("PROOF", -9.0, "ledger records · receipts", MARK["record"])]
X0, X1, ZH = -11.0, 11.0, 4.2
CAM, TARGET = (-15.0, 9.5, 30.0), (-2.0, 0.0, 0.0)
HALF_W, HALF_H = 16.2, 12.4
VIEW_C, VIEW_R = 100, 39


def _sub(a, b): return tuple(x - y for x, y in zip(a, b))
def _dot(a, b): return sum(x * y for x, y in zip(a, b))
def _cross(a, b): return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def _norm(a):
    n = math.sqrt(_dot(a, a))
    return tuple(x / n for x in a)


def project(point):
    """World point -> (column, row) in the view, with the camera the scene uses."""
    forward = _norm(_sub(TARGET, CAM))
    right = _norm(_cross(forward, (0.0, 1.0, 0.0)))
    up = _cross(right, forward)
    rel = _sub(point, TARGET)
    return (round((_dot(rel, right) / HALF_W + 1) / 2 * VIEW_C), round((1 - _dot(rel, up) / HALF_H) / 2 * VIEW_R))


def build():
    s = Scene("16-strata", "Strata")
    stage = frame(s, "strata", ["pack", "strata"],
                  [("←/→", "time"), ("↑/↓", "plane"), ("j/k", "lane"), ("[ ]", "spread the planes"), ("- =", "zoom time"), ("o", "orbit"),
                   ("f", "lanes by file"), ("2", "flatten to the desk"), ("space", "lens")], composer=False)
    pack = [a for a in AGENTS if a["name"] != "marlowe"]
    lanes = [-ZH + 0.7 + i * (2 * ZH - 1.4) / (len(pack) - 1) for i in range(len(pack))]
    s.box("main", stage, "row", gap=1, items=[cols(VIEW_C + 2), GROW])

    lines, points = [], {}
    for name, y, _, _ in PLANES:
        lines.append({"points": [[X0, y, -ZH], [X1, y, -ZH], [X1, y, ZH], [X0, y, ZH], [X0, y, -ZH]], "strip": True, "color": P["faint"]})
        for i, agent in enumerate(pack):
            lines.append({"points": [[X0, y, lanes[i]], [X1, y, lanes[i]]], "strip": True, "color": mix(agent["dim"], P["ink"], 0.55)})
        for tick in range(1, 5):
            x = X0 + tick * (X1 - X0) / 5
            lines.append({"points": [[x, y, -ZH], [x, y, -ZH + 0.5]], "strip": True, "color": P["faint"]})
    rng = random.Random(11)
    weight = {"rook": 16, "vesper": 13, "kepler": 9, "juno": 7, "moss": 3, "wren": 9}
    for i, agent in enumerate(pack):
        for _ in range(weight[agent["name"]]):
            x = X0 + 0.6 + (X1 - X0 - 1.2) * (rng.random() ** 0.8)
            if agent["name"] == "moss":
                x = X0 + 0.6 + rng.random() * 5
            plane = rng.choice([0, 1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4])
            points.setdefault(agent["hue"], []).append([x, PLANES[plane][1], lanes[i]])
    # quiet causal threads: a few short falls per agent
    for i, agent in enumerate(pack[:4]):
        for _ in range(3):
            x = X0 + 2 + rng.random() * (X1 - X0 - 5)
            top = rng.choice([0, 1])
            fall = [[x + k * 0.35, PLANES[p][1], lanes[i]] for k, p in enumerate(range(top, 5))]
            lines.append({"points": fall, "strip": True, "color": mix(agent["dim"], P["ink"], 0.25)})
            points.setdefault(agent["hue"], []).extend(fall)
    # the selected chain: rook, turn 12
    chain = [[2.0, PLANES[0][1], lanes[0]], [3.4, PLANES[1][1], lanes[0]], [4.6, PLANES[2][1], lanes[0]], [4.9, PLANES[3][1], lanes[0]],
             [5.2, PLANES[4][1], lanes[0]]]
    lines.append({"points": chain, "strip": True, "color": P["bright"], "depthBias": 0.6})
    # the hold: vesper, at the wall of now, stopped between MIND and HANDS
    hold = [[9.6, PLANES[1][1], lanes[1]], [10.0, PLANES[2][1] + 1.6, lanes[1]]]
    lines.append({"points": hold, "strip": True, "color": P["rose"], "depthBias": 0.6})
    plist = [{"points": pts, "color": hue, "worldRadius": 0.2} for hue, pts in points.items()]
    breathe = {"expression": {"wave": {"shape": "sine", "periodUs": 2400000, "min": 0.3, "max": 0.46}}}
    plist.append({"points": chain, "color": P["bright"], "worldRadius": breathe, "depthBias": 0.6})
    plist.append({"points": [hold[1]], "color": P["rose"],
                  "worldRadius": {"expression": {"wave": {"shape": "sine", "periodUs": 1300000, "min": 0.3, "max": 0.6}}}, "depthBias": 0.6})

    s.add("mesh", "now-wall", vertices=[{"position": p} for p in [[X1, -10.2, -ZH], [X1, 10.2, -ZH], [X1, 10.2, ZH], [X1, -10.2, ZH]]],
          faces=[{"indices": [0, 1, 2]}, {"indices": [0, 2, 3]}], faceColors=["#0d2620", "#0d2620"])
    s.panel("view", "main", title="STRATA · 6 lanes · 5 planes · last 4 minutes · planes spread 4.5", padding=(0, 0, 0, 0), title_ink=P["text"])
    s.box("view-stack", "view", "stack", item={"growColumns": True, "growRows": True})
    s.add("backdrop", "strata-sky", "view-stack", hitTestable=False, frameUs=50000,
          layers=[{"kind": "field", "field": {"sky": "haze", "skyOptions": {"background": P["ink"], "hazeDepth": 0.5, "hazeTurnSeconds": 90}}},
                  {"kind": "stars", "stars": {"sky": "source"}}],
          view={"background": P["ink"], "fovDegrees": 70, "nearDepth": 0.1, "farDepth": 1000,
                "camera": {"exposureUs": 100000, "flight": {"kind": "steps", "origin": {"position": [0, 0, 0], "yaw": 24, "pitch": -4, "roll": -3},
                                                             "lookPitchMin": -90, "lookPitchMax": 90,
                                                             "steps": [{"kind": "turn", "durationUs": 60000000, "speed": 3, "degrees": 40,
                                                                        "bank": 6, "coordinated": True}]}}})
    s.add("model-view", "strata", "view-stack", mesh="now-wall", draw="faces", customCamera=True,
          camera={"position": list(CAM), "target": list(TARGET)},
          projection={"kind": "orthographic", "halfWidth": HALF_W, "halfHeight": HALF_H, "near": 0.1, "far": 300},
          sample={"mode": "braille", "average": "linear"}, lines=lines, points=plist, frameUs=50000, hitTestable=True)

    def pin(id, world, segments, dx=0, dy=0):
        column, row = project(world)
        column, row = max(0, column + dx), max(0, row + dy)
        s.box(id + "-at", "view-stack", "column", padding=(column, row, 0, 0), items=[rows(len(segments))], hitTestable=False)
        s.rich(id, id + "-at", segments)

    for name, y, what, mark in PLANES:
        pin("pl-" + name, (X0, y, -ZH), [[(mark + " " + name, P["bright"])], [(what, P["dim"])]], dx=-29, dy=-1)
    legend = [("lanes, front to back   ", P["faint"])]
    for agent in reversed(pack):
        legend += [(agent["sigil"] + " " + agent["name"] + "   ", agent["hue"])]
    s.box("legend-at", "view-stack", "column", padding=(2, VIEW_R - 1, 0, 0), items=[rows(1)], hitTestable=False)
    s.rich("legend", "legend-at", [legend])
    pin("now", (X1, 10.2, ZH), [[("now 14:32:11", P["mint"])]], dx=-4, dy=-2)
    pin("sel", chain[2], [[("◂ " + MARK["tool"] + " Edit append.rs", P["bright"])]], dx=3, dy=0)
    pin("held", hold[1], [[(MARK["hold"] + " held", P["rose"])]], dx=-8, dy=-1)
    pin("t0", (X0, PLANES[4][1], ZH), [[("14:28", P["faint"])]], dx=1, dy=1)
    pin("t1", (X1, PLANES[4][1], ZH), [[("14:32", P["faint"])]], dx=-6, dy=1)

    # ---- the thread, read out ---------------------------------------------
    rook = A["rook"]
    s.box("side", "main", "column", items=[rows(21), GROW])
    s.panel("thread", "side", title="THREAD · falls through 5 planes", hue=rook["dim"], padding=(1, 1, 1, 0))
    W2 = (GRADE["witnessed"][0], P["mint"])
    s.rich("thread-lines", "thread", [
        [(rook["sigil"] + " rook", rook["hue"]), (" · turn 12 · 14:29→14:31", P["dim"])],
        [("", P["dim"])],
        [("INTENT ", P["faint"]), (MARK["prompt"] + " make the witness retain…", P["bright"])],
        [("  │", P["faint"])],
        [("MIND   ", P["faint"]), (MARK["wire"] + " x_000805 opus 2.8k→377", P["sky"])],
        [("  │    ", P["faint"]), (MARK["think"] + " retention before co-sign", P["dim"])],
        [("  │", P["faint"])],
        [("HANDS  ", P["faint"]), (MARK["tool"] + " Edit append.rs", P["lilac"], P["sel_bg"]), (" ◂", P["bright"])],
        [("  │", P["faint"])],
        [("WORLD  ", P["faint"]), (MARK["edit"] + " append.rs v41 → v42", P["mint"])],
        [("  │    ", P["faint"]), (MARK["edit"] + " append.rs.orig ", P["text"]), (GRADE["gap"][0], P["warn"])],
        [("  │    ", P["faint"]), (MARK["os"] + " rustfmt · git", P["dim"])],
        [("  │", P["faint"])],
        [("PROOF  ", P["faint"]), (MARK["record"] + "48,207 ", P["good"]), W2],
        [("", P["dim"])],
        [("above is cause, below is effect", P["faint"])],
        [("enter", P["text"]), (" trace  ", P["faint"]), ("f", P["text"]), (" file story", P["faint"])],
    ], reveal=(900000, 2500))
    s.panel("read", "side", title="HOW TO READ IT", padding=(1, 1, 1, 0), title_ink=P["text"])
    s.rich("read-lines", "read", [
        [("→ ", P["text"]), ("time, to the wall of now", P["dim"])],
        [("↗ ", P["text"]), ("who: one lane an agent", P["dim"])],
        [("↓ ", P["text"]), ("intent to proof", P["dim"])],
        [("", P["dim"])],
        [("a dot is a record, in its", P["dim"])],
        [("agent's hue. a thread joins", P["dim"])],
        [("cause to effect. a thread", P["dim"])],
        [("that stops short is a ", P["dim"]), ("hold", P["rose"])],
        [("or a ", P["dim"]), ("gap", P["warn"]), (".", P["dim"])],
        [("", P["dim"])],
        [("every plane is a feed:", P["faint"])],
        [("2", P["text"]), (" lays this one flat", P["faint"])],
    ])
    return s
