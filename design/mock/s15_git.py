"""15 · GIT: the repository as the pack is changing it.

Rails on the left: every branch an agent works on, drawn in that agent's hue,
against the line they all left from. In the middle, the proposals waiting to
merge, each with its tests and its reviewer (always a different model from
its author). On the right, the selected commit: its files, and the tool calls
that produced each of them.
"""
from leashkit import Scene, P, MARK, GRADE, rows, cols, GROW, fit
from chrome import frame
from world import A


def build():
    s = Scene("15-git", "Git")
    stage = frame(s, "git", ["pack", "ledger-core", "git"],
                  [("j/k", "commit"), ("enter", "diff"), ("c", "compare with base"), ("r", "request review"), ("m", "merge (gates)"),
                   ("f", "files in common"), ("b", "branches"), ("a", "accounts")], composer=False)
    rook, vesper, kepler, juno, moss = A["rook"], A["vesper"], A["kepler"], A["juno"], A["moss"]
    s.box("main", stage, "row", gap=1, items=[cols(58), GROW, cols(44)])

    s.panel("rails", "main", title="RAILS · milestone/m3-witness and 5 agent branches", padding=(2, 1, 1, 0), title_ink=P["text"])
    R, V, K, J, B, F = rook["hue"], vesper["hue"], kepler["hue"], juno["hue"], P["dim"], P["faint"]
    sel = P["sel_bg"]

    def row(graph, sha, who, text, mark=None, chosen=False):
        g = sel if chosen else None
        line = list(graph) + [(" " * (12 - sum(len(t[0]) for t in graph)), F)]
        line += [(fit(sha, 8), P["bright"] if chosen else P["dim"], g)]
        if who:
            line += [(who["sigil"] + " ", who["hue"], g)]
        else:
            line += [("  ", F, g)]
        line += [(fit(text, 28), P["bright"] if chosen else P["text"], g)]
        if mark:
            line += [(mark[0], mark[1], g)]
        return line
    ok, wait, bad = (GRADE["signed"][0], P["good"]), ("…", P["amber"]), (GRADE["failed"][0], P["bad"])
    lines = [
        row([("│ ", B), ("│ ", V), ("● ", R)], "e41c07a", rook, "retry keeps the proof", wait),
        row([("│ ", B), ("│ ", V), ("● ", R)], "9b02f3d", rook, "retain before co-sign", ok, chosen=True),
        row([("│ ", B), ("● ", V), ("│ ", R)], "e88d3b2", vesper, "squash: mirror handshake", ("⚑", P["rose"])),
        row([("│ ", B), ("│ ", V), ("│ ", R), ("● ", J)], "c0917fa", juno, "e2e: mirror behind, then up", bad),
        row([("│ ", B), ("● ", V), ("│ ", R), ("│ ", J)], "7be02d1", vesper, "witness: retain api", ok),
        row([("│ ", B), ("● ", V), ("│ ", R), ("│ ", J)], "a41c9e0", vesper, "mirror: handshake v1", ok),
        row([("│ ", B), ("│ ", V), ("│ ", R), ("│ ", J), ("● ", K)], "55d0aa1", kepler, "review: notes on 9b02f3d", ok),
        row([("│ ", B), ("├─", V), ("┴─", R), ("┴─", J), ("╯ ", K)], "", None, ""),
        row([("● ", P["text"])], "1e07a44", None, "merge agent/moss/witness-docs", ok),
        row([("│ ", B), ("● ", moss["hue"])], "30c18be", moss, "WITNESS.md: retention", ok),
        row([("├─", B), ("╯ ", moss["hue"])], "", None, ""),
        row([("● ", P["text"])], "f2d7701", None, "milestone/m3-witness opened", ok),
        row([("│ ", B)], "", None, ""),
        row([("● ", B)], "77aa3e9", None, "main · m2 gate", (GRADE["witnessed"][0], P["mint"])),
    ]
    lines += [[("", F)],
              [("TIPS", F)],
              [(rook["sigil"] + " agent/rook/m3-retain", R), ("        2 ahead · tests …", P["dim"])],
              [(vesper["sigil"] + " agent/vesper/witness-mirror", V), (" 3 ahead · ", P["dim"]), ("push held", P["rose"])],
              [(juno["sigil"] + " agent/juno/e2e", J), ("              1 ahead · ", P["dim"]), ("1 failing", P["bad"])],
              [(kepler["sigil"] + " agent/kepler/review-9b02", K), ("    notes only", P["dim"])],
              [("", F)],
              [("SHARED PATHS", F)],
              [(MARK["edit"] + " crates/ledger/src/append.rs  ", P["text"]), (rook["sigil"], R), (" ", F), (kepler["sigil"], K), ("  claimed by rook", P["amber"])],
              [(MARK["edit"] + " crates/ledger/src/witness.rs ", P["text"]), (vesper["sigil"], V), (" ", F), (rook["sigil"], R), ("  read only by rook", P["dim"])]]
    s.rich("rails-lines", "rails", lines, reveal=(300000, 1100))

    s.panel("props", "main", title="PROPOSALS · 3 open", padding=(1, 1, 1, 0), title_ink=P["text"])
    s.rich("props-lines", "props", [
        [("▸ ", P["mint"], sel), (fit("retain before co-sign", 34), P["bright"], sel)],
        [("  ", F, sel), (rook["sigil"] + " rook", R, sel), (fit(" → m3-witness  +24 −5", 30), P["dim"], sel)],
        [("  tests   ", F), (wait[0] + " running · 41 of 44", P["amber"])],
        [("  review  ", F), (kepler["sigil"] + " kepler", K), (" · gemini  ", P["dim"]), ("1 note", P["amber"])],
        [("  rule    ", F), (GRADE["signed"][0] + " another model reviewed", P["good"])],
        [("  merge   ", F), ("waits on tests", P["dim"])],
        [("", F)],
        [("  ", F), (fit("mirror handshake", 34), P["text"])],
        [("  ", F), (vesper["sigil"] + " vesper", V), (" → m3-witness  +40 −14", P["dim"])],
        [("  tests   ", F), (GRADE["signed"][0] + " 44 of 44", P["good"])],
        [("  review  ", F), (rook["sigil"] + " rook", R), (" · opus    ", P["dim"]), ("not started", P["dim"])],
        [("  rule    ", F), ("⚑ push held", P["rose"])],
        [("", F)],
        [("  ", F), (fit("e2e: mirror behind, then up", 34), P["text"])],
        [("  ", F), (juno["sigil"] + " juno", J), (" → m3-witness  +44", P["dim"])],
        [("  tests   ", F), (GRADE["failed"][0] + " retains_on_retry", P["bad"])],
        [("  review  ", F), (vesper["sigil"] + " vesper", V), (" · sol     ", P["dim"]), ("waiting", P["dim"])],
        [("", F)],
        [("REVIEW GOES ROUND", F)],
        [("  opus ", R), ("→", F), (" gemini ", K), ("→", F), (" sol ", V), ("→", F), (" opus", R)],
        [("  never the author's own model", F)],
    ], reveal=(700000, 1500))

    s.panel("commit", "main", title="9b02f3d · retain before co-sign", hue=rook["dim"], padding=(2, 1, 1, 0))
    s.rich("commit-lines", "commit", [
        [(rook["sigil"] + " rook", R), ("  14:31:20 · 2 files · +24 −5", P["dim"])],
        [("signed  ", F), ("agent key 30aa… ", P["dim"]), (GRADE["witnessed"][0] + " §48,214", P["mint"])],
        [("", F)],
        [("FILES AND THE CALLS THAT MADE THEM", F)],
        [(MARK["edit"] + " append.rs", P["bright"]), ("   +18 −4", P["mint"])],
        [("    " + MARK["tool"] + " Edit 14:31:07", P["lilac"]), ("  v41 → v42", P["dim"])],
        [("    " + MARK["tool"] + " Edit 14:31:52", P["lilac"]), ("  v42 → v43", P["dim"])],
        [(MARK["edit"] + " append_e2e.rs", P["text"]), (" +6 −1", P["mint"])],
        [("    " + MARK["tool"] + " Edit 14:31:14", P["lilac"]), ("  v8 → v9", P["dim"])],
        [("", F)],
        [("NOT IN THE COMMIT, BUT CHANGED", F)],
        [(GRADE["gap"][0] + " append.rs.orig", P["warn"]), ("  made, removed", P["dim"])],
        [("  target/…  1,204 files", P["faint"]), (" ignored", P["faint"])],
        [("", F)],
        [("TREE CHECK", F)],
        [(GRADE["signed"][0] + " ", P["good"]), ("the commit's tree equals the", P["text"])],
        [("  files Leash watched being written", P["text"])],
        [("", F)],
        [("enter", P["text"]), (" diff   ", F), ("c", P["text"]), (" vs base   ", F), ("t", P["text"]), (" trace", F)],
    ], reveal=(1100000, 1500))
    return s
