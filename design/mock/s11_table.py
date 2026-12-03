"""11 · TABLE: multi-player, for people and for agents.

Everyone at the table is a player: operators and agents alike. A player has a
seat (what it may do), a cursor (what it is attending to right now), claims
(what it has asked others to leave alone) and a voice (the party line). Hollow
marks are people, solid marks are agents. One player at a time holds the con
of an agent; the others watch, or ask for it.

The right-hand panel is the same table as an agent receives it from the
`leash.table` tool: the AI's point of view is the same data, not a summary.
"""
from leashkit import Scene, P, MARK, GRADE, rows, cols, GROW, fit, oklch
from chrome import frame
from world import A, AGENTS, STATE_INK

HUMANS = [
    {"name": "you", "seat": "operator", "hue": P["bright"], "at": "8 chief", "note": "holds the con of ★ marlowe"},
    {"name": "ines", "seat": "operator", "hue": oklch(0.82, 0.10, 350), "at": "6 proof · append.rs v42", "note": "voted deny on hold 0193"},
    {"name": "sam", "seat": "reviewer", "hue": oklch(0.82, 0.10, 100), "at": "2 agent · ● vesper", "note": "following vesper · read only"},
]
ATTEND = {"marlowe": "the hold queue", "rook": "append.rs:212", "vesper": "waiting: hold 0193", "kepler": "append.rs (paused)",
          "juno": "append_e2e.rs", "moss": "idle", "wren": "bench/append"}


def build():
    s = Scene("11-table", "Table")
    stage = frame(s, "pack", ["pack", "table"],
                  [("j/k", "player"), ("f", "follow"), ("c", "ask for the con"), ("g", "give the con"), ("v", "vote"), ("i", "invite"),
                   ("s", "seats"), ("enter", "go where they are")], address="#tidewatch", draft="ines: I'll take the hold, you keep rook moving")
    ines, sam = HUMANS[1], HUMANS[2]
    s.box("main", stage, "row", gap=1, items=[cols(50), GROW, cols(41)])

    # ---- players --------------------------------------------------------
    s.panel("players", "main", title="PLAYERS · 3 people · 7 agents · hollow is human", padding=(1, 1, 1, 0), title_ink=P["text"])
    lines = [[("PEOPLE", P["faint"])]]
    for i, h in enumerate(HUMANS):
        g = P["sel_bg"] if i == 0 else None
        lines.append([("◇ ", h["hue"], g), (fit(h["name"], 8), h["hue"], g), (fit(h["seat"], 10), P["dim"], g), (fit("→ " + h["at"], 26), P["text"], g)])
        lines.append([("  " + fit(h["note"], 44), P["faint"], g)])
    lines += [[("", P["dim"])], [("AGENTS", P["faint"]), ("                        attending to   con", P["faint"])]]
    con = {"marlowe": ("you", P["bright"]), "rook": ("you", P["bright"]), "vesper": ("ines", ines["hue"]), "kepler": ("—", P["faint"]),
           "juno": ("—", P["faint"]), "moss": ("—", P["faint"]), "wren": ("—", P["faint"])}
    for agent in AGENTS:
        name = agent["name"]
        lines.append([(agent["sigil"] + " ", agent["hue"]), (fit(name, 8), agent["hue"]), (fit(agent["state"], 10), STATE_INK[agent["state"]]),
                      (fit(ATTEND[name], 20), P["text"]), ("◇ " + con[name][0] if con[name][0] != "—" else "  —", con[name][1])])
        lines.append([("  " + fit(agent["role"] + " · " + agent["control"], 44), P["faint"])])
    lines += [[("", P["dim"])], [("SEATS", P["faint"])],
              [("operator ", P["text"]), ("decide holds, edit rules, any con", P["dim"])],
              [("reviewer ", P["text"]), ("read all, comment, vote; no con", P["dim"])],
              [("guest    ", P["text"]), ("one pack, read only, expires", P["dim"])]]
    s.rich("players-lines", "players", lines, reveal=(300000, 1200))

    # ---- the line -------------------------------------------------------
    s.panel("line", "main", title="PARTY LINE #tidewatch · one room", padding=(2, 1, 1, 0), title_ink=P["text"])
    rook, kepler, vesper, marlowe = A["rook"], A["kepler"], A["vesper"], A["marlowe"]
    s.rich("line-lines", "line", [
        [("14:31:52 ", P["faint"]), (kepler["sigil"] + " kepler", kepler["hue"]), (" → ", P["dim"]), (rook["sigil"] + " rook", rook["hue"])],
        [("         line 212 is the bug: retry drops", P["text"])],
        [("         `proof`.", P["text"])],
        [("", P["dim"])],
        [("14:31:58 ", P["faint"]), (rook["sigil"] + " rook", rook["hue"]), ("  claims ", P["dim"]), (MARK["edit"] + " append.rs", P["mint"]), (" to 14:40", P["dim"])],
        [("         ", P["dim"]), (kepler["sigil"] + " kepler", kepler["hue"]), (" yields; edit parked", P["dim"])],
        [("", P["dim"])],
        [("14:32:05 ", P["faint"]), (MARK["hold"] + " hold 0193", P["rose"]), ("  ", P["dim"]), (vesper["sigil"] + " vesper", vesper["hue"]),
         (" force-push", P["text"])],
        [("         needs 1 operator · ", P["dim"]), ("◇ ines", ines["hue"]), (" deny", P["rose"]), (" · ", P["dim"]), ("◇ you", P["bright"]), (" …", P["dim"])],
        [("", P["dim"])],
        [("14:32:09 ", P["faint"]), ("◇ ines", ines["hue"]), (" → ", P["dim"]), ("◇ you", P["bright"])],
        [("         I read the trace. Deny, and I'll tell", P["bright"])],
        [("         vesper to rebase on juno's commit.", P["bright"])],
        [("", P["dim"])],
        [("14:32:11 ", P["faint"]), (marlowe["sigil"] + " marlowe", P["bright"]), (" → ", P["dim"]), ("◇ you", P["bright"]), (" ◇ ines", ines["hue"])],
        [("         Brief ready. One ask for an operator.", P["text"])],
        [("", P["dim"])],
        [("14:32:14 ", P["faint"]), ("◇ sam", sam["hue"]), ("  comment on ", P["dim"]), (MARK["tool"] + " Edit v42", P["lilac"])],
        [("         should WitnessBehind carry the", P["text"])],
        [("         mirror id?", P["text"])],
        [("         ", P["dim"]), (rook["sigil"] + " rook", rook["hue"]), (" sees this next turn", P["faint"])],
        [("", P["dim"])],
        [("◇ ines is typing …", ines["hue"])],
    ], reveal=(600000, 3500))

    # ---- claims, and the agent's view -----------------------------------
    s.box("right", "main", "column", items=[rows(13), GROW])
    s.panel("claims", "right", title="CLAIMS · left alone, by request", padding=(1, 1, 1, 0), title_ink=P["text"])
    s.rich("claims-lines", "claims", [
        [(MARK["edit"] + " append.rs", P["bright"]), ("        ", P["dim"]), (rook["sigil"] + " rook", rook["hue"]), (" to 14:40", P["dim"])],
        [("    waiting: ", P["faint"]), (kepler["sigil"] + " kepler", kepler["hue"]), ("  v44-draft parked", P["faint"])],
        [(MARK["edit"] + " witness.rs", P["text"]), ("       ", P["dim"]), (vesper["sigil"] + " vesper", vesper["hue"]), ("", P["dim"])],
        [(MARK["git"] + " feat/witness-mirror", P["text"]), (" ", P["dim"]), (vesper["sigil"] + " vesper", vesper["hue"])],
        [(MARK["hold"] + " hold 0193", P["rose"]), ("        ", P["dim"]), ("◇ ines", ines["hue"]), ("   deciding", P["dim"])],
        [("", P["dim"])],
        [("a claim is a request, kept by leashd.", P["faint"])],
        [("breaking one opens FileConflict.", P["faint"])],
        [("x", P["text"]), (" release   ", P["faint"]), ("t", P["text"]), (" take over (operator)", P["faint"])]])
    s.panel("ai", "right", title="AS %s ROOK SEES IT · leash.table()" % rook["sigil"], hue=rook["dim"], padding=(1, 1, 1, 0))
    k, v, d = P["sky"], P["text"], P["dim"]
    s.rich("ai-lines", "ai", [
        [("you", k), (": rook · implementer · owned", v)],
        [("con", k), (": operator \"you\"", v)],
        [("players", k), (":", d)],
        [("  people ", d), ("you ines sam(reviewer)", v)],
        [("  agents ", d), ("marlowe vesper* kepler~", v)],
        [("         ", d), ("juno moss wren", v), ("   *held ~paused", d)],
        [("claims", k), (":", d)],
        [("  mine   ", d), ("append.rs until 14:40", v)],
        [("  others ", d), ("witness.rs vesper", v)],
        [("for_you", k), (":", d)],
        [("  kepler ", d), ("line 212: retry drops proof", v)],
        [("  sam    ", d), ("carry the mirror id? (comment)", v)],
        [("rules", k), (": 8", v), (" · scope ledger-core/", d)],
        [("budget", k), (": 182k of 250k tok", v)],
        [("", d)],
        [("the same record a person sees, as data.", P["faint"])],
        [("agents call it; nothing is injected", P["faint"])],
        [("into their context unasked.", P["faint"])],
    ], reveal=(1500000, 2500))
    return s
