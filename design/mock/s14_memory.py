"""14 · MEMORY: what the pack knows, how it came to know it, and what is carried forward.

Shared memory is a store every agent in the pack can recall from and add to.
An item starts as data and is promoted only on evidence: information when it
has context, knowledge when a second agent corroborates it, wisdom when it has
held up across sessions. Unused items fade. On the right, the context packs
that carry an agent's working state across a context limit or to a successor.
"""
from leashkit import Scene, P, MARK, GRADE, rows, cols, GROW, fit
from chrome import frame
from world import A, MEMORY

LEVEL = {"wisdom": P["mint"], "knowledge": P["lilac"], "information": P["sky"], "data": P["dim"]}


def names(text):
    out = []
    for name in text.split(", "):
        agent = A.get(name)
        out.append((agent["sigil"] + " " if agent else "◇ ", agent["hue"] if agent else P["bright"]))
    return out


def build():
    s = Scene("14-memory", "Memory")
    stage = frame(s, "memory", ["pack", "memory"],
                  [("j/k", "item"), ("enter", "sources"), ("+", "corroborate"), ("−", "challenge"), ("p", "pin"), ("f", "forget (kept, hidden)"),
                   ("c", "context packs"), ("/", "recall")], address="@pack", draft="recall: how do we start the mirror for e2e?")
    s.box("main", stage, "row", gap=1, items=[GROW, cols(50)])

    s.panel("shelf", "main", title="PACK MEMORY tidewatch · 212 items · 9 promoted today", padding=(2, 1, 1, 0), title_ink=P["text"])
    items = []
    for _ in MEMORY:
        items += [rows(1), rows(1), rows(1), rows(1)]
    s.box("shelf-col", "shelf", "column", items=[rows(2)] + items + [GROW])
    s.rich("shelf-head", "shelf-col", [
        [("data ", LEVEL["data"]), ("141", P["text"]), ("  →  ", P["faint"]), ("information ", LEVEL["information"]), ("52", P["text"]), ("  →  ", P["faint"]),
         ("knowledge ", LEVEL["knowledge"]), ("16", P["text"]), ("  →  ", P["faint"]), ("wisdom ", LEVEL["wisdom"]), ("3", P["text"]),
         ("       promoted on evidence, fades without use", P["faint"])],
        [("", P["dim"])]])
    for i, (level, text, by, corroborated, strength) in enumerate(MEMORY):
        ink = LEVEL[level]
        g = P["sel_bg"] if i == 1 else None
        s.rich("mem-a-%d" % i, "shelf-col", [[(MARK["memory"] + " ", ink, g), (fit(level.upper(), 12), ink, g), (fit(text, 72), P["bright"] if g else P["text"], g)]])
        who = names(by)
        s.rich("mem-b-%d" % i, "shelf-col", [[("  from ", P["faint"])] + who + [("  " + ("corroborated ×%d" % corroborated if corroborated else "one source, unconfirmed"),
                                                                                  P["good"] if corroborated > 1 else P["dim"]),
                                                                                 ("   used 14× this week" if i < 3 else "   not used yet", P["faint"])]])
        s.box("mem-c-%d" % i, "shelf-col", "row", gap=1, items=[cols(11), cols(40), GROW])
        s.rich("mem-c-l-%d" % i, "mem-c-%d" % i, [[("  strength", P["faint"])]])
        s.bar("mem-c-b-%d" % i, "mem-c-%d" % i, strength, 100, ink)
        s.rich("mem-c-r-%d" % i, "mem-c-%d" % i, [[("%d" % strength, P["text"]), ("  " + GRADE["signed"][0] + " sources held", P["good"])]])
        s.label("mem-d-%d" % i, "shelf-col", "")
    s.rich("shelf-foot", "shelf-col", [
        [("an agent recalls by asking; Leash returns items with their sources and their level, never as bare instructions.", P["faint"])],
        [("promotion and decay are records: ", P["faint"]), ("enter", P["text"]), (" shows which sessions an item rests on.", P["faint"])]])

    s.box("right", "main", "column", items=[rows(17), GROW])
    rook, vesper, juno, marlowe = A["rook"], A["vesper"], A["juno"], A["marlowe"]
    s.panel("packs", "right", title="CONTEXT PACKS · state that travels", padding=(1, 1, 1, 0), title_ink=P["text"])
    s.rich("packs-lines", "packs", [
        [("▸ ", P["mint"], P["sel_bg"]), (fit("witness-m3", 22), P["bright"], P["sel_bg"]), (fit("handoff   6.2k tok", 22), P["text"], P["sel_bg"])],
        [("    by ", P["dim"]), (marlowe["sigil"] + " marlowe", P["bright"]), (" 14:28 · for a new implementer", P["dim"])],
        [("    4 decisions · 3 open items · 5 files", P["dim"])],
        [("", P["dim"])],
        [("  ", P["dim"]), (fit("rook@70%", 22), P["text"]), (fit("checkpoint 9.8k tok", 22), P["dim"])],
        [("    auto at 700k of 1M · not needed yet", P["faint"])],
        [("", P["dim"])],
        [("  ", P["dim"]), (fit("vesper-relay-2", 22), P["text"]), (fit("relay     7.1k tok", 22), P["dim"])],
        [("    ", P["dim"]), (vesper["sigil"] + " vesper", vesper["hue"]), (" 12:40 → its successor ", P["dim"]), (GRADE["signed"][0], P["good"])],
        [("    successor read 7.1k, confirmed 3 items", P["faint"])],
        [("", P["dim"])],
        [("  ", P["dim"]), (fit("juno-e2e", 22), P["text"]), (fit("manual    2.0k tok", 22), P["dim"])],
        [("    ", P["dim"]), (juno["sigil"] + " juno", juno["hue"]), (" 13:15 · test fixtures and why", P["dim"])],
    ], reveal=(600000, 1500))

    s.panel("pack1", "right", title="witness-m3 · what a successor is handed", hue=P["line"], padding=(2, 1, 1, 0), title_ink=P["text"])
    s.rich("pack1-lines", "pack1", [
        [("TASK", P["faint"])],
        [("  finish the mirror handshake on forge", P["bright"])],
        [("DECIDED", P["faint"])],
        [("  retain before co-sign ", P["text"]), (rook["sigil"], rook["hue"]), (" " + GRADE["signed"][0], P["good"])],
        [("  fail closed when the mirror is behind", P["text"])],
        [("  one retry, keeping the proof", P["text"])],
        [("  no force-push on shared branches", P["text"])],
        [("OPEN", P["faint"])],
        [("  retains_on_retry is red", P["warn"])],
        [("  hold 0193 is with the operators", P["warn"])],
        [("  WitnessBehind: carry the mirror id?", P["text"])],
        [("KNOWS", P["faint"])],
        [("  " + MARK["memory"] + " 4 items from pack memory, by reference", P["lilac"])],
        [("FILES", P["faint"])],
        [("  append.rs v44 · witness.rs v18 · 3 more", P["dim"])],
        [("", P["dim"])],
        [("built from the record, not from a summary", P["faint"])],
        [("the agent wrote; every line links back.", P["faint"])],
    ], reveal=(1200000, 1800))
    return s
