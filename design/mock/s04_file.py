"""04 · FILE STORY: one file, every version, every author.

Select a file anywhere and this is its biography: every time it changed, which
agent (or person, or unowned process) changed it and through what, the diff
from the version before, the diff to the version after, and who wrote the
lines that are on disk now. A version no tool call accounts for is shown as
exactly that.
"""
from leashkit import Scene, P, MARK, GRADE, rows, cols, GROW, fit
from chrome import frame
from world import A, FILE_HISTORY, DIFF_PREV, DIFF_NEXT

INK = {"hunk": (P["lilac"], None), "ctx": (P["dim"], None), "add": (P["mint"], P["add_bg"]), "del": (P["rose"], P["del_bg"])}
OWNERS = "rrrrrrvvvvrrrrrrrrkkrrrrvvvvvvvvvjjjrrrrrrrrrrrrkkkkvvvvrrrrrrrruuvvvvvvrrrrjjjjjrrrrrrrkkrrrrrrvvvvvvrrrr"


def who(name):
    if name == "operator":
        return ("◇", P["bright"])
    return (A[name]["sigil"], A[name]["hue"])


def build():
    s = Scene("04-file", "File story")
    stage = frame(s, "files", ["pack", "ledger-core", "append.rs"],
                  [("j/k", "version"), ("d", "before ↔ this"), ("D", "this ↔ now"), ("b", "owners"), ("enter", "open the call"),
                   ("r", "restore"), ("e", "export"), ("t", "trace")], composer=False)
    s.box("main", stage, "column", items=[rows(2), rows(1), GROW])
    s.box("ident", "main", "row", gap=2, items=[GROW, cols(62)])
    s.rich("ident-a", "ident", [
        [(MARK["edit"] + " crates/ledger/src/", P["dim"]), ("append.rs", P["bright"]), ("    ledger-core @ studio · wt/rook-m3", P["dim"])],
        [("44 versions", P["text"]), (" · 5 authors · first seen today 11:47 · on disk ", P["dim"]), ("v44", P["bright"]),
         (" 6,733 B sha 0be1…77a4", P["dim"])]])
    authors = [("rook", 19), ("vesper", 11), ("kepler", 8), ("juno", 5)]
    line = [("changed by  ", P["faint"])]
    for name, n in authors:
        line += [(A[name]["sigil"] + " " + name + " ", A[name]["hue"]), ("%d   " % n, P["dim"])]
    line += [("◇ you ", P["bright"]), ("1", P["dim"])]
    s.rich("ident-b", "ident", [line, [("every version is held byte for byte; nothing is pruned", P["faint"])]])
    s.rule("ident-rule", "main", P["line"])

    s.box("cols", "main", "row", gap=1, items=[cols(47), GROW, cols(27)])

    # ---- versions -------------------------------------------------------
    s.panel("versions", "cols", title="VERSIONS · newest first", padding=(1, 0, 1, 0), title_ink=P["text"])
    lines = []
    for version, when, name, how, delta, note, grade in FILE_HISTORY:
        sigil, hue = who(name)
        chosen = version == "v42"
        ground = P["sel_bg"] if chosen else None
        mark, ink = GRADE[grade]
        lines.append([("▎" if chosen else " ", hue, ground), (fit(version, 4), P["bright"] if chosen else P["text"], ground),
                      (fit(when, 6), P["dim"], ground), (sigil + " " + fit(name, 9), hue, ground),
                      (fit(how, 12), P["lilac"] if how[0].isupper() else P["amber"], ground), (fit(delta, 8), P["mint"], ground),
                      (fit(mark, 2), ink, ground)])
        lines.append([(" ", P["dim"], ground), ("    " + fit(note, 37), P["warn"] if grade == "gap" else P["dim"], ground)])
        lines.append([("", P["dim"])])
    lines += [[(" …   37 earlier versions   ", P["faint"]), ("G", P["text"]), (" first", P["faint"])]]
    s.rich("versions-list", "versions", lines, reveal=(300000, 2500))

    # ---- diffs ----------------------------------------------------------
    s.box("diffs", "cols", "column", gap=0, items=[GROW, rows(15)])
    rook = A["rook"]
    s.panel("before", "diffs", title="BEFORE → THIS · v41 %s vesper → v42 %s rook · Edit 14:31:07" % (A["vesper"]["sigil"], rook["sigil"]),
            padding=(1, 0, 1, 0), title_ink=P["text"])
    s.rich("before-text", "before", [[(fit(t, 64), INK[k][0], INK[k][1])] for t, k in DIFF_PREV], reveal=(600000, 1800))
    s.panel("after", "diffs", title="THIS → NEXT · v42 → v43 %s rook · Edit 14:31:52 · 45 s later" % rook["sigil"],
            padding=(1, 0, 1, 0), title_ink=P["text"])
    s.rich("after-text", "after", [[(fit(t, 64), INK[k][0], INK[k][1])] for t, k in DIFF_NEXT], reveal=(1300000, 1800))

    # ---- owners ---------------------------------------------------------
    s.panel("owners", "cols", title="NOW ON DISK", padding=(1, 0, 1, 0), title_ink=P["text"])
    key = {"r": "rook", "v": "vesper", "k": "kepler", "j": "juno", "u": "operator"}
    ribbon = [[("who wrote each line", P["faint"])], [("212 lines · 8 a row", P["faint"])], [("", P["dim"])]]
    width = 4
    for start in range(0, len(OWNERS), width):
        chunk = OWNERS[start:start + width]
        segs = [("%3d " % (start * 2 + 1), P["faint"])]
        for ch in chunk:
            segs.append(("████", who(key[ch])[1]))
        ribbon.append(segs)
    ribbon += [[("", P["dim"])],
               [(A["rook"]["sigil"] + " rook   ", A["rook"]["hue"]), ("58%", P["text"])],
               [(A["vesper"]["sigil"] + " vesper ", A["vesper"]["hue"]), ("25%", P["text"])],
               [(A["kepler"]["sigil"] + " kepler ", A["kepler"]["hue"]), (" 9%", P["text"])],
               [(A["juno"]["sigil"] + " juno   ", A["juno"]["hue"]), (" 7%", P["text"])],
               [("◇ you    ", P["bright"]), (" 1%", P["text"])]]
    s.rich("owners-ribbon", "owners", ribbon, reveal=(900000, 900))
    return s
