"""The frame every Leash screen shares: masthead, rail of places, composer, key line."""
from leashkit import P, MARK, GRADE, rows, cols, GROW, fit, GONE_COLS, COMPACT
from world import PACK, A

# The places an operator can stand. Key, name, what it answers.
PLACES = [
    ("1", "pack", "who is doing what"),
    ("2", "agent", "one agent, as feeds"),
    ("3", "files", "what changed, by whom"),
    ("4", "git", "branches and proposals"),
    ("5", "wire", "what went to the model"),
    ("6", "proof", "what can be proven"),
    ("7", "rules", "what is allowed"),
    ("8", "chief", "delegate and brief"),
    ("9", "memory", "what the pack knows"),
    ("0", "strata", "all of it, in depth"),
]


def frame(s, place, crumbs, keys, address="@rook", draft="", holds=1, composer=True):
    """Mount the shared frame. Returns the id of the body box to fill."""
    s.ground()
    page_items = [rows(1), rows(1), GROW]
    if composer:
        page_items.append(rows(3))
    page_items.append(rows(1))
    # Everything sits in one stack, so a lens, a hold card or a palette can rise over the page.
    s.box("layers", "screen", "stack", item={"growColumns": True, "growRows": True})
    s.box("page", "layers", "column", items=page_items, padding=(2, 1, 2, 0))

    # masthead ------------------------------------------------------------
    s.box("mast", "page", "row", gap=2,
          items=[cols(9), {"growColumns": True}, cols(22), cols(15), cols(31), cols(8)])
    s.title("mast-name", "mast", "L E A S H", P["bright"])
    trail = [(PACK["name"], P["text"]), ("  ›  ", P["faint"])]
    for i, crumb in enumerate(crumbs):
        trail.append((crumb, P["bright"] if i == len(crumbs) - 1 else P["text"]))
        if i < len(crumbs) - 1:
            trail.append(("  ›  ", P["faint"]))
    s.rich("mast-trail", "mast", [trail])
    hold_ink = P["rose"] if holds else P["dim"]
    s.rich("mast-pack", "mast", [[("7", P["bright"]), (" agents  ", P["dim"]), ("5", P["mint"]), (" live  ", P["dim"]),
                                  (MARK["hold"] + " %d" % holds, hold_ink)]])
    s.rich("mast-cost", "mast", [[("$", P["dim"]), ("35.07", P["bright"]), (" today", P["dim"])]])
    s.box("mast-ledger", "mast", "row", items=[cols(2), cols(6), {"growColumns": True}])
    s.label("mast-ledger-mark", "mast-ledger", MARK["record"], P["good"])
    s.add("text-effect", "mast-ledger-seq", "mast-ledger", text="48,211", foreground=P["bright"], layout={"wrap": "none"},
          transition="departure-board", transitionOptions={"durationUs": 700000}, startUs=1500000, frameUs=16000,
          preferred={"columns": 6, "rows": 1}, hitTestable=False)
    s.rich("mast-ledger-rest", "mast-ledger", [[(" signed ", P["dim"]), (GRADE["witnessed"][0], P["mint"]), (" forge", P["dim"])]])
    s.label("mast-clock", "mast", "14:32:11", P["text"], align="end")
    s.rule("mast-rule", "page", P["line"], travelling=True)
    # compact: the masthead keeps the name, the trail and the hold flag
    s.react("mast", COMPACT, items=[cols(9), {"growColumns": True}, cols(22), GONE_COLS, GONE_COLS, GONE_COLS])

    # body ------------------------------------------------------------------
    s.box("body", "page", "row", gap=1, items=[cols(12), GROW])
    rail = []
    for key, name, _ in PLACES:
        here = name == place
        rail.append([(" " + key + " ", P["ink"] if here else P["dim"], P["mint"] if here else None),
                     (" " + fit(name, 7), P["bright"] if here else P["dim"])])
        rail.append([("", P["dim"])])
    s.box("rail", "body", "column", items=[rows(1), GROW], padding=(0, 0, 0, 0))
    s.label("rail-head", "rail", "PLACES", P["faint"])
    s.rich("rail-list", "rail", rail[:-1])
    s.box("stage", "body", "column", items=[GROW])
    # compact: the rail folds to its key digits
    s.react("body", COMPACT, items=[cols(3), GROW])

    # composer ------------------------------------------------------------
    if composer:
        who = A.get(address.lstrip("@"))
        ink = who["hue"] if who else P["bright"]
        s.panel("composer", "page", title="SAY", padding=(1, 0, 1, 0))
        s.box("composer-row", "composer", "row", gap=1, items=[cols(len(address) + 2), {"growColumns": True}, cols(40)])
        s.rich("composer-to", "composer-row", [[(MARK["prompt"] + " ", P["dim"]), (address, ink)]])
        s.box("composer-in", "composer-row", "row", items=[cols(max(1, len(draft))), cols(1), {"growColumns": True}])
        s.rich("composer-draft", "composer-in", [[(draft, P["bright"])]], reveal=(900000, 38000) if draft else None)
        s.add("cursor", "composer-caret", "composer-in", foreground=P["ink"], background=ink, phaseUs=530000, glyph="▏")
        s.label("composer-pad", "composer-in", "", P["dim"])
        s.rich("composer-mode", "composer-row", [[("steer", P["mint"]), (" · queue · interrupt   ", P["faint"]),
                                                   ("tab", P["dim"]), (" mode", P["faint"])]])
        s.react("composer-row", COMPACT, items=[cols(len(address) + 2), {"growColumns": True}, cols(6)])

    # key line ------------------------------------------------------------
    line = []
    for key, what in keys:
        line += [(key, P["text"]), (" " + what + "   ", P["faint"])]
    s.rich("keys", "page", [line])
    return "stage"


def rise(s, id, width, height, title, hue, dim=0.62, offset=(0, 0)):
    """A sheet that rises over the page: the page dims behind glass, the sheet arrives centred."""
    s.add("shade", id + "-dim", "layers", glass={"color": P["ink"], "alpha": dim}, hitTestable=False)
    s.box(id + "-place", "layers", "row", horizontal="center", vertical="center",
          items=[{"columns": {"min": width, "max": width, "bounded": True},
                  "rows": {"min": height, "max": height, "bounded": True}}],
          padding=(max(0, offset[0]), max(0, offset[1]), 0, 0))
    s.panel(id, id + "-place", title=title, hue=hue, fill=P["deep"], padding=(2, 1, 2, 1), style="rounded")
    return id
