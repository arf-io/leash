"""01 · PACK: who is doing what, right now, across every host.

The Score is the heart: one lane per agent, time running left to right, the
newest moment at the right edge. A mark's shape says what happened and the
lane's hue says who. The column under the cursor is one moment across the
whole pack, and the Moment panel below reads that column out in full.
"""
from leashkit import Scene, P, MARK, GRADE, rows, cols, GROW, fit, GONE_COLS, GONE_ROWS, COMPACT, BELOW_WIDE, SHORT, TIGHT
from chrome import frame
from world import AGENTS, A, STATE_INK, TOKENS, SPARK, CALL, HOLD

CODE = {"p": "prompt", "r": "prose", "t": "think", "f": "tool", "s": "shell", "e": "edit", "w": "wire",
        "h": "hold", "m": "msg", "R": "result", "n": "net", "M": "memory"}
TICKS = 50
CURSOR = 34
LANES = {
    "marlowe": {0: "m", 17: "r", 26: "M", 40: "m", 49: "r"},
    "rook": {2: "p", 4: "w", 6: "t", 9: "f", 12: "f", 15: "w", 19: "t", 22: "f", 26: "w", 30: "t", 34: "e", 37: "s",
             39: "R", 42: "w", 45: "e", 47: "s", 49: "w"},
    "vesper": {0: "w", 1: "f", 5: "s", 10: "R", 13: "w", 16: "f", 20: "t", 24: "w", 29: "f", 34: "e", 38: "s", 41: "R",
               44: "w", 48: "h"},
    "kepler": {7: "w", 9: "f", 14: "f", 18: "t", 23: "w", 27: "r", 32: "f", 36: "w", 43: "r", 46: "m"},
    "juno": {11: "w", 14: "e", 18: "s", 21: "R", 35: "w", 38: "s", 49: "R"},
    "moss": {0: "w", 1: "e", 5: "r"},
    "wren": {0: "s", 3: "R", 8: "s", 15: "R", 20: "n", 25: "s", 31: "R", 37: "s", 43: "R", 48: "s"},
}


def lane(agent):
    hue, quiet = agent["hue"], P["line"]
    marks = LANES[agent["name"]]
    segments = []
    for tick in range(TICKS):
        ground = P["sel_bg"] if tick == CURSOR else None
        if tick in marks:
            kind = CODE[marks[tick]]
            ink = P["rose"] if kind == "hold" else (P["bright"] if tick == CURSOR else hue)
            segments.append((MARK[kind], ink, ground))
        else:
            segments.append(("·", quiet, ground))
    return segments


def build(size=(160, 48)):
    s = Scene("01-pack", "Pack", size=size)
    stage = frame(s, "pack", ["pack"],
                  [("j/k", "agent"), ("←/→", "moment"), ("enter", "open"), ("space", "lens"), ("h", "hold"),
                   ("n", "new agent"), ("/", "search"), (":", "command"), ("?", "help")],
                  address="@rook", draft="line 212: keep the proof when you retry")
    s.box("main", stage, "row", gap=1, items=[GROW, cols(46)])
    # below wide: the lens leaves the page and opens as a rising sheet (space)
    s.react("main", BELOW_WIDE, items=[GROW, GONE_COLS])

    # ---- left: the score, the moment, the hold --------------------------
    s.box("left", "main", "column", gap=0, items=[GROW, rows(8), rows(3)])
    # short: the moment folds away; the hold stays, because it is the operator's to answer
    s.react("left", SHORT, items=[GROW, GONE_ROWS, rows(3)])
    s.panel("score", "left", title="SCORE · 7 lanes · 4 s a mark", padding=(2, 1, 1, 0))
    s.box("score-col", "score", "column", items=[rows(1), rows(1), GROW])
    s.react("score-col", SHORT, items=[rows(1), GONE_ROWS, GROW])
    s.box("axis", "score-col", "row", items=[cols(31), cols(TICKS), {"growColumns": True}])
    s.react("axis", COMPACT, items=[cols(12), cols(TICKS), {"growColumns": True}])
    s.label("axis-pad", "axis", "", P["dim"])
    s.rich("axis-times", "axis", [[("14:28:44", P["faint"]), ("    14:29", P["faint"]), ("          14:30", P["faint"]),
                                   ("          14:31", P["dim"]), ("▾", P["mint"]), ("          now", P["faint"])]])
    s.label("axis-right", "axis", " tokens", P["faint"])
    s.label("axis-gap", "score-col", "", P["dim"])
    # Lanes are four columns side by side (bar, who, marks, tokens), so one rule narrows "who"
    # for every lane at once and one rule a column drops the spacer row when the window is short.
    s.box("lanes", "score-col", "row", items=[cols(1), cols(30), cols(TICKS), {"growColumns": True}])
    s.react("lanes", COMPACT, items=[cols(1), cols(11), cols(TICKS), {"growColumns": True}])
    tall, low = rows(3), rows(2)
    for column in ("lane-bars", "lane-ids", "lane-tracks", "lane-toks"):
        s.box(column, "lanes", "column", item=tall)
        s.react(column, TIGHT, item=low)
    for i, agent in enumerate(AGENTS):
        name = agent["name"]
        selected = name == "rook"
        s.rich("lane-bar-%s" % name, "lane-bars",
               [[("▎" if selected else " ", agent["hue"])], [("▎" if selected else " ", agent["hue"])]])
        state_ink = STATE_INK[agent["state"]]
        s.rich("lane-id-%s" % name, "lane-ids", [
            [(agent["sigil"] + " ", agent["hue"]), (fit(name, 9), P["bright"] if selected else P["text"]),
             (fit(agent["state"], 10), state_ink), (fit(agent["control"], 8), P["faint"])],
            [("  " + fit(agent["harness"] + "·" + agent["model"], 25), P["dim"])],
        ])
        s.box("lane-track-%s" % name, "lane-tracks", "column", items=[rows(1), rows(1)])
        s.rich("lane-marks-%s" % name, "lane-track-%s" % name, [lane(agent)], reveal=(250000 + i * 110000, 9000))
        s.spark("lane-spark-%s" % name, "lane-track-%s" % name, SPARK[name], agent["dim"], start=500000 + i * 110000, ymax=9)
        s.rich("lane-tok-%s" % name, "lane-toks",
               [[(" " + TOKENS[name].rjust(5), P["text"])], [(" " + fit(agent["host"], 7), P["faint"])]])

    s.panel("moment", "left", title="MOMENT 14:31:07 · 2 agents acted · append.rs and witness.rs move together",
            title_ink=P["dim"], padding=(2, 0, 1, 0))
    rook, vesper, juno, kepler = A["rook"], A["vesper"], A["juno"], A["kepler"]
    s.rich("moment-lines", "moment", [
        [(rook["sigil"] + " rook    ", rook["hue"]), (MARK["edit"] + " Edit         ", P["mint"]),
         (fit("crates/ledger/src/append.rs", 34), P["bright"]), ("+18 −4   ", P["text"]),
         (GRADE["signed"][0] + " §48,207", P["good"])],
        [(vesper["sigil"] + " vesper  ", vesper["hue"]), (MARK["edit"] + " apply_patch  ", P["mint"]),
         (fit("crates/ledger/src/witness.rs", 34), P["text"]), ("+9 −2    ", P["text"]),
         (GRADE["signed"][0] + " §48,208", P["good"])],
        [("", P["dim"])],
        [("  before  ", P["faint"]), (kepler["sigil"] + " kepler ", kepler["dim"]),
         (MARK["prose"] + " retain() drops the proof on retry", P["dim"]), ("                 −27 s", P["faint"])],
        [("  after   ", P["faint"]), (juno["sigil"] + " juno   ", juno["dim"]),
         (MARK["shell"] + " cargo test append_e2e", P["dim"]), ("                             +26 s", P["faint"])],
    ], reveal=(1300000, 5000))

    s.panel("hold", "left", title="%s HOLD · yours to decide · h open · a allow once · d deny" % MARK["hold"], hue=P["rose"],
            fill=P["hold_bg"], padding=(2, 0, 1, 0))
    s.rich("hold-line", "hold", [[
        (vesper["sigil"] + " vesper ", vesper["hue"]), ("wants ", P["dim"]), (HOLD["action"], P["bright"]),
        ("   rule ", P["dim"]), (HOLD["rule"], P["rose"]), ("   4:44 left", P["amber"])]])

    # ---- right: the lens ------------------------------------------------
    s.panel("lens", "main", title="LENS · tool call", hue=rook["dim"], padding=(2, 1, 2, 0))
    s.box("lens-col", "lens", "column", items=[rows(4), rows(1), rows(6), rows(1), rows(4), rows(1), rows(7), rows(1), rows(6), GROW, rows(2)])
    s.rich("lens-head", "lens-col", [
        [(MARK["tool"] + " Edit", P["lilac"]), ("  by ", P["dim"]), (rook["sigil"] + " rook", rook["hue"])],
        [("14:31:07 · 412 ms · exit ok", P["dim"])],
        [(fit(CALL["path"], 40), P["bright"])],
        [("+18 −4   v41 → v42", P["mint"])],
    ])
    s.rule("lens-r1", "lens-col", P["line"])
    files = [[("FILES THIS CALL CHANGED", P["faint"]), ("   3", P["text"])]]
    files.append([(MARK["edit"] + " append.rs", P["bright"]), ("           modify  +18 −4", P["text"])])
    files.append([("    v41 → v42 · tool · fs ", P["dim"]), (GRADE["signed"][0], P["good"])])
    files.append([(MARK["edit"] + " append.rs.orig", P["text"]), ("      made, removed", P["dim"])])
    files.append([("    6.1 kB kept · fs only ", P["dim"]), (GRADE["held"][0], P["text"])])
    files.append([(MARK["edit"] + " target/…/dep", P["dim"]), ("        rebuilt · ignored", P["faint"])])
    s.rich("lens-files", "lens-col", files, reveal=(1500000, 6000))
    s.rule("lens-r2", "lens-col", P["line"])
    s.rich("lens-procs", "lens-col", [
        [("PROCESSES IT STARTED", P["faint"]), ("      2", P["text"])],
        [(MARK["os"] + " rustfmt ", P["text"]), ("--edition 2024 append.rs", P["dim"])],
        [(MARK["os"] + " git ", P["text"]), ("status --porcelain", P["dim"])],
        [(MARK["net"] + " no connections", P["faint"])],
    ])
    s.rule("lens-r3", "lens-col", P["line"])
    s.rich("lens-cause", "lens-col", [
        [("WHY IT HAPPENED", P["faint"])],
        [(MARK["msg"] + " ", P["bright"]), ("marlowe", P["bright"]), ("  witness retention first", P["dim"])],
        [(" │", P["line"])],
        [(MARK["prompt"] + " ", P["bright"]), ("make the witness retain exact…", P["text"])],
        [(" │", P["line"])],
        [(MARK["wire"] + " ", P["sky"]), ("x_000805", P["text"]), ("  opus-5.5  2.8k→377", P["dim"])],
        [(" └ ", P["line"]), (MARK["tool"] + " Edit", P["lilac"]), ("  this call", P["dim"])],
    ])
    s.rule("lens-r4", "lens-col", P["line"])
    s.rich("lens-proof", "lens-col", [
        [("HOW SURE", P["faint"])],
        [(GRADE["signed"][0] + " ", P["good"]), ("transcript line", P["text"]), ("      sha 9c41…e07a", P["dim"])],
        [(GRADE["signed"][0] + " ", P["good"]), ("wire bytes", P["text"]), ("           sha 51d0…a2bc", P["dim"])],
        [(GRADE["signed"][0] + " ", P["good"]), ("fs pre/post image", P["text"]), ("    sha 77e2…0c19", P["dim"])],
        [(GRADE["witnessed"][0] + " ", P["mint"]), ("ledger §48,207", P["text"]), ("      forge co-signed", P["dim"])],
        [(GRADE["gap"][0] + " ", P["warn"]), ("append.rs.orig", P["text"]), ("  no tool call owns it", P["warn"])],
    ], reveal=(1900000, 5000))
    s.label("lens-pad", "lens-col", "", P["dim"])
    s.rich("lens-keys", "lens-col", [
        [("enter", P["text"]), (" open   ", P["faint"]), ("f", P["text"]), (" file story   ", P["faint"]),
         ("t", P["text"]), (" trace", P["faint"])],
        [("p", P["text"]), (" pivot  ", P["faint"]), ("d", P["text"]), (" diff   ", P["faint"]),
         ("r", P["text"]), (" restore v41", P["faint"])],
    ])
    return s
