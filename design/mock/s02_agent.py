"""02 · AGENT: one agent's firehose, split into feeds.

An agent's activity is one stream of records. Leash never shows it as one
stream. It is cut by kind into feeds that sit side by side and scroll together
by time: MIND (what it was told, thought and said), HANDS (what it called and
ran) and WORLD (what changed because of it). Each feed has its own filter, its
own verbs and its own depth. A row in one feed lights its causes and effects
in the others.
"""
from leashkit import Scene, P, MARK, GRADE, rows, cols, GROW, fit
from chrome import frame, rise
from world import A, CALL

LINK = "#1b2233"


def header(s, parent):
    rook = A["rook"]
    s.box("who", parent, "row", gap=2, items=[cols(40), cols(27), cols(27), {"growColumns": True}])
    s.rich("who-id", "who", [
        [(rook["sigil"] + " rook", rook["hue"]), ("   implementer", P["dim"]), ("   working", P["mint"])],
        [("claude code 2.1 · opus-5.5 · effort high", P["text"])],
        [("session 3e1a148a · turn 12 · 41 min", P["dim"])],
    ])
    s.rich("who-where", "who", [
        [("host    ", P["faint"]), ("studio", P["text"]), ("  macOS", P["dim"])],
        [("cell    ", P["faint"]), ("worktree", P["text"]), (" wt/rook-m3", P["dim"])],
        [("control ", P["faint"]), ("owned", P["mint"]), (" · stream-json", P["dim"])],
    ])
    s.box("who-ctx", "who", "column", items=[rows(1), rows(1), rows(1)])
    s.rich("who-ctx-a", "who-ctx", [[("context ", P["faint"]), ("182k", P["bright"]), (" of 1M", P["dim"]), (" · relay 70%", P["faint"])]])
    s.bar("who-ctx-bar", "who-ctx", 182, 1000, rook["hue"])
    s.rich("who-ctx-b", "who-ctx", [[("spent   ", P["faint"]), ("$14.90", P["bright"]), ("  reported", P["dim"])]])
    s.rich("who-grade", "who", [
        [("capture ", P["faint"]), (GRADE["signed"][0] + " transcript  ", P["good"]), (GRADE["signed"][0] + " wire  ", P["good"]),
         (GRADE["signed"][0] + " files", P["good"])],
        [("        ", P["faint"]), (GRADE["held"][0] + " terminal    ", P["text"]), (GRADE["gap"][0] + " mmap writes", P["warn"])],
        [("ledger  ", P["faint"]), ("§48,107 … §48,211", P["text"]), ("  104 records", P["dim"])],
    ])


def build(with_lens=False):
    name = "03-lens" if with_lens else "02-agent"
    s = Scene(name, "Tool-call lens" if with_lens else "Agent")
    keys = ([("j/k", "file"), ("enter", "open file story"), ("d", "diff"), ("t", "trace"), ("r", "restore"), ("esc", "close")]
            if with_lens else
            [("tab", "feed"), ("j/k", "row"), ("space", "lens"), ("f", "filter"), ("z", "depth"), ("]", "add feed"),
             ("i", "say"), ("x", "interrupt"), ("T", "terminal")])
    stage = frame(s, "agent", ["pack", "rook"] + (["Edit append.rs"] if with_lens else []), keys,
                  address="@rook", draft="" if with_lens else "line 212: keep the proof when you retry")
    rook, kepler, marlowe = A["rook"], A["kepler"], A["marlowe"]
    s.box("main", stage, "column", gap=0, items=[rows(3), rows(1), GROW, rows(10)])
    header(s, "main")
    s.rule("who-rule", "main", P["line"])
    s.box("feeds", "main", "row", gap=1, items=[GROW, cols(44), cols(42)])

    # ---- MIND -------------------------------------------------------------
    s.panel("mind", "feeds", title="MIND · told · thought · said", padding=(2, 0, 1, 0), title_ink=P["text"])
    s.box("mind-col", "mind", "column", items=[rows(1), rows(2), rows(1), rows(4), rows(1), rows(3), rows(1), rows(3), rows(1), rows(5), rows(1), rows(3), GROW])
    s.rich("mind-filter", "mind-col", [[("12 turns", P["dim"]), ("   show ", P["faint"]), ("❯ ¶ ∴ »", P["text"]), ("   hide ", P["faint"]), ("Σ", P["faint"]),
                                        ("        depth ", P["faint"]), ("full", P["mint"])]])
    s.rich("mind-1", "mind-col", [
        [("14:29:02 ", P["faint"]), (MARK["msg"] + " ", P["bright"]), (marlowe["sigil"] + " marlowe", P["bright"])],
        [("         witness retention first, then the retry.", P["text"])]])
    s.label("mind-g1", "mind-col", "")
    s.rich("mind-2", "mind-col", [
        [("14:29:10 ", P["faint"]), (MARK["prompt"] + " operator", P["bright"]), ("  via marlowe", P["dim"])],
        [("         make the witness retain exact records", P["bright"])],
        [("         before it co-signs the head they produce.", P["bright"])],
        [("         ", P["dim"]), (GRADE["signed"][0] + " §48,131", P["good"])]])
    s.label("mind-g2", "mind-col", "")
    s.rich("mind-3", "mind-col", [
        [("14:29:31 ", P["faint"]), (MARK["think"] + " thinking", P["dim"]), ("  1.9k tok · summary", P["faint"])],
        [("         Retention has to come before the co-sign,", P["dim"])],
        [("         or a crash leaves a signed head with no …", P["dim"])]])
    s.label("mind-g3", "mind-col", "")
    s.rich("mind-4", "mind-col", [
        [("14:30:58 ", P["faint"]), (MARK["prose"] + " rook", rook["hue"])],
        [("         I'll move retain() ahead of sign_head()", P["text"])],
        [("         and fail closed when the mirror is behind.", P["text"])]], reveal=(500000, 9000))
    s.label("mind-g4", "mind-col", "")
    s.rich("mind-5", "mind-col", [
        [("14:31:52 ", P["faint"]), (MARK["msg"] + " ", P["bright"]), (kepler["sigil"] + " kepler", kepler["hue"]), ("  → rook", P["dim"])],
        [("         line 212 is the bug: retry drops `proof`.", P["text"])],
        [("", P["dim"])],
        [("14:32:11 ", P["faint"]), (MARK["prose"] + " rook", rook["hue"]), ("  streaming", P["mint"])],
        [("         Agreed. Keeping the proof across the retry", P["bright"])]], reveal=(1300000, 14000))
    s.label("mind-g5", "mind-col", "")
    s.box("mind-live", "mind-col", "row", items=[cols(9), cols(2), {"growColumns": True}])
    s.label("mind-live-pad", "mind-live", "")
    s.spinner("mind-live-spin", "mind-live", rook["hue"])
    s.rich("mind-live-text", "mind-live", [[("412 tok · 38 tok/s", P["dim"])]])
    s.label("mind-rest", "mind-col", "")

    # ---- HANDS ------------------------------------------------------------
    s.panel("hands", "feeds", title="HANDS · called · ran", padding=(2, 0, 1, 0), title_ink=P["text"])
    s.box("hands-col", "hands", "column", items=[rows(1), GROW])
    s.rich("hands-filter", "hands-col", [[("31 calls", P["dim"]), ("   show ", P["faint"]), ("ƒ $ ↳", P["text"]), ("   only ", P["faint"]), ("failed ☐", P["faint"])]])
    sel = P["sel_bg"]
    hands = [
        [("14:30:04 ", P["faint"]), (MARK["tool"] + " Read  ", P["lilac"]), ("append.rs", P["text"]), ("      212 ln", P["dim"])],
        [("14:30:21 ", P["faint"]), (MARK["tool"] + " Grep  ", P["lilac"]), ("cosign\\(", P["text"]), ("       7 hits", P["dim"])],
        [("14:30:33 ", P["faint"]), (MARK["tool"] + " Read  ", P["lilac"]), ("witness.rs", P["text"]), ("     188 ln", P["dim"])],
        [("", P["dim"])],
        [("14:31:07 ", P["bright"], sel), (MARK["tool"] + " Edit  ", P["lilac"], sel), ("append.rs", P["bright"], sel), ("   +18 −4  ", P["mint"], sel)],
        [("         ", P["dim"], sel), (MARK["result"] + " ok · 412 ms · 3 files  ", P["text"], sel), (GRADE["signed"][0] + "   ", P["good"], sel)],
        [("", P["dim"])],
        [("14:31:33 ", P["faint"]), (MARK["shell"] + " cargo check", P["amber"])],
        [("         ", P["dim"]), (MARK["result"] + " exit 0 · 8.2 s · 41 procs", P["dim"])],
        [("14:31:41 ", P["faint"]), (MARK["shell"] + " cargo test -p ledger", P["amber"])],
        [("         ", P["dim"]), (MARK["result"] + " exit 101 · 1 failed", P["bad"])],
        [("         ", P["dim"]), ("  retains_on_retry", P["bad"])],
        [("", P["dim"])],
        [("14:31:52 ", P["faint"]), (MARK["tool"] + " Edit  ", P["lilac"]), ("append.rs", P["text"]), ("   +6 −1", P["mint"])],
        [("         ", P["dim"]), (MARK["result"] + " ok · 301 ms · 1 file  ", P["dim"]), (GRADE["signed"][0], P["good"])],
        [("14:32:02 ", P["faint"]), (MARK["shell"] + " cargo test retains", P["amber"])],
        [("         ", P["dim"]), ("  running 00:09", P["mint"])],
    ]
    s.rich("hands-list", "hands-col", hands, reveal=(700000, 4000))

    # ---- WORLD ------------------------------------------------------------
    s.panel("world", "feeds", title="WORLD · changed", padding=(2, 0, 1, 0), title_ink=P["text"])
    s.box("world-col", "world", "column", items=[rows(1), GROW])
    s.rich("world-filter", "world-col", [[("9 files", P["dim"]), ("   show ", P["faint"]), ("± ⚙ ⌁ ⎇", P["text"]), ("   hide ", P["faint"]), ("ignored", P["faint"])]])
    world = [
        [("14:31:07 ", P["bright"], sel), (MARK["edit"] + " append.rs", P["bright"], sel), ("        v42 ", P["text"], sel), (GRADE["signed"][0] + "   ", P["good"], sel)],
        [("         ", P["dim"], sel), ("  modify +18 −4 · by Edit  ", P["text"], sel), ("    ", P["dim"], sel)],
        [("14:31:07 ", P["faint"]), (MARK["edit"] + " append.rs.orig", P["text"]), ("   v1  ", P["dim"]), (GRADE["gap"][0], P["warn"])],
        [("         ", P["dim"]), ("  made and removed · fs only", P["dim"])],
        [("14:31:08 ", P["faint"]), (MARK["os"] + " rustfmt", P["dim"]), (" pid 60412 · 38 ms", P["faint"])],
        [("", P["dim"])],
        [("14:31:33 ", P["faint"]), (MARK["os"] + " cargo → rustc ×40", P["dim"])],
        [("         ", P["dim"]), ("  1,204 opens · 0 writes kept", P["faint"])],
        [("14:31:41 ", P["faint"]), (MARK["net"] + " 127.0.0.1:7443", P["sky"]), ("  mirror", P["dim"])],
        [("", P["dim"])],
        [("14:31:52 ", P["faint"]), (MARK["edit"] + " append.rs", P["text"]), ("        v43 ", P["dim"]), (GRADE["signed"][0], P["good"])],
        [("         ", P["dim"]), ("  modify +6 −1 · by Edit", P["dim"])],
        [("", P["dim"])],
        [("14:32:02 ", P["faint"]), (MARK["git"] + " wt/rook-m3", P["amber"]), ("  2 ahead", P["dim"])],
        [("         ", P["dim"]), ("  uncommitted: 1 file", P["dim"])],
    ]
    s.rich("world-list", "world-col", world, reveal=(900000, 4000))

    # ---- a second shelf: feeds are placed, not fixed -----------------------
    s.box("shelf", "main", "row", gap=1, items=[GROW, cols(44), cols(42)])
    s.panel("term", "shelf", title="TERMINAL · its own screen, live · T to enter", padding=(2, 0, 1, 0), title_ink=P["text"])
    s.rich("term-lines", "term", [
        [("● ", "#d97757"), ("Update(crates/ledger/src/append.rs)", P["text"])],
        [("  ⎿  Updated with 6 additions and 1 removal", P["dim"])],
        [("● ", "#d97757"), ("Bash(cargo test retains_on_retry)", P["text"])],
        [("  ⎿  Running… ", P["dim"]), ("(9s · esc to interrupt)", P["faint"])],
        [("", P["dim"])],
        [("╭────────────────────────────────────────────────╮", P["faint"])],
        [("│ > ", P["faint"]), ("                                            ", P["text"]), (" │", P["faint"])],
        [("╰────────────────────────────────────────────────╯", P["faint"])],
    ])
    s.panel("plan", "shelf", title="PLAN · 5 steps", padding=(2, 0, 1, 0), title_ink=P["text"])
    s.rich("plan-lines", "plan", [
        [(GRADE["signed"][0] + " ", P["good"]), ("read append and witness paths", P["dim"])],
        [(GRADE["signed"][0] + " ", P["good"]), ("retain before co-sign", P["dim"])],
        [("▸ ", P["mint"]), ("keep the proof across a retry", P["bright"])],
        [("· ", P["faint"]), ("end-to-end: mirror behind, then up", P["text"])],
        [("· ", P["faint"]), ("hand to kepler for review", P["text"])],
        [("", P["dim"])],
        [("from ", P["faint"]), ("TodoWrite", P["lilac"]), (" 14:30:58 · 2 revisions", P["faint"])],
    ])
    s.panel("links", "shelf", title="LINKED · the selected row, everywhere", padding=(2, 0, 1, 0), title_ink=P["text"])
    s.rich("links-lines", "links", [
        [(MARK["prompt"] + " ", P["bright"]), ("turn 12 prompt", P["text"]), ("          cause", P["faint"])],
        [(MARK["wire"] + " ", P["sky"]), ("x_000805 opus-5.5", P["text"]), ("       cause", P["faint"])],
        [(MARK["tool"] + " ", P["lilac"]), ("Edit append.rs", P["bright"]), ("          this", P["mint"])],
        [(MARK["edit"] + " ", P["mint"]), ("3 files · 2 processes", P["text"]), ("   effect", P["faint"])],
        [(MARK["record"] + " ", P["good"]), ("§48,207", P["text"]), ("                 proof", P["faint"])],
        [("", P["dim"])],
        [("p", P["text"]), (" pivot to any of these", P["faint"])],
    ])

    if with_lens:
        lens(s)
    return s


def lens(s):
    """The tool-call lens: everything one call did to the world, risen over the feeds."""
    rook = A["rook"]
    rise(s, "lens", 112, 31, "LENS · %s Edit · %s rook · 14:31:07" % (MARK["tool"], rook["sigil"]), rook["dim"])
    s.box("lens-col", "lens", "column", gap=0, items=[rows(2), rows(1), rows(8), rows(1), GROW, rows(1), rows(1)])
    s.rich("lens-head", "lens-col", [
        [(CALL["path"], P["bright"]), ("    +18 −4", P["mint"]), ("    412 ms · exit ok · turn 12 · exchange x_000805", P["dim"])],
        [("asked for 1 file  ·  ", P["dim"]), ("3 files changed", P["bright"]), ("  ·  2 processes  ·  0 connections  ·  ", P["dim"]),
         (GRADE["witnessed"][0] + " §48,207", P["mint"])]])
    s.rule("lens-r1", "lens-col", P["line"])
    sel = P["sel_bg"]
    widths = [3, 44, 15, 17, 14, 12]
    s.table("lens-files", "lens-col", ["", "FILE", "WHAT", "VERSION", "SEEN BY", "SURE"], [
        [("▸ ", P["mint"], sel), (MARK["edit"] + " crates/ledger/src/append.rs", P["bright"], sel), ("modify +18 −4", P["text"], sel),
         ("v41 → v42", P["text"], sel), ("tool · fs", P["text"], sel), (GRADE["signed"][0] + " signed", P["good"], sel)],
        [("", P["dim"]), ("    6,120 B → 6,711 B · sha 77e2…0c19", P["dim"]), ("", P["dim"]), ("", P["dim"]), ("", P["dim"]), ("", P["dim"])],
        [("  ", P["dim"]), (MARK["edit"] + " crates/ledger/src/append.rs.orig", P["text"]), ("made, removed", P["text"]),
         ("v1 · gone", P["dim"]), ("fs only", P["warn"]), (GRADE["gap"][0] + " unowned", P["warn"])],
        [("", P["dim"]), ("    6,120 B held · lived 0.3 s · writer pid 60412 rustfmt", P["dim"]), ("", P["dim"]), ("", P["dim"]), ("", P["dim"]), ("", P["dim"])],
        [("  ", P["dim"]), (MARK["edit"] + " target/debug/.fingerprint/ledger-…", P["dim"]), ("rebuilt", P["dim"]),
         ("v880 → v881", P["faint"]), ("fs only", P["dim"]), (GRADE["held"][0] + " ignored", P["dim"])],
        None,
        [("  ", P["dim"]), ("every write under the cell is listed; none are dropped", P["faint"]), ("", P["dim"]), ("", P["dim"]), ("", P["dim"]), ("", P["dim"])],
    ], widths, reveal=(600000, 3000))
    s.rule("lens-r2", "lens-col", P["line"])
    s.box("lens-diff", "lens-col", "row", gap=2, items=[GROW, cols(38)])
    from world import DIFF_PREV
    ink = {"hunk": (P["lilac"], None), "ctx": (P["dim"], None), "add": (P["mint"], P["add_bg"]), "del": (P["rose"], P["del_bg"])}
    s.rich("lens-diff-text", "lens-diff", [[(fit(text, 68), ink[kind][0], ink[kind][1])] for text, kind in DIFF_PREV[:13]],
           reveal=(1100000, 2500))
    s.rich("lens-side", "lens-diff", [
        [("THIS FILE", P["faint"])],
        [("44 versions · 5 authors", P["text"])],
        [(A["rook"]["sigil"] + "×19 ", A["rook"]["hue"]), (A["vesper"]["sigil"] + "×11 ", A["vesper"]["hue"]),
         (A["kepler"]["sigil"] + "×8 ", A["kepler"]["hue"]), (A["juno"]["sigil"] + "×5 ", A["juno"]["hue"]), ("you×1", P["bright"])],
        [("", P["dim"])],
        [("AFTER THIS CALL", P["faint"])],
        [("v43 ", P["text"]), (A["rook"]["sigil"] + " rook", A["rook"]["hue"]), ("   +6 −1   45 s later", P["dim"])],
        [("v44 ", P["text"]), (A["kepler"]["sigil"] + " kepler", A["kepler"]["hue"]), (" +2 −2   7 min later", P["dim"])],
        [("", P["dim"])],
        [("NOW ON DISK", P["faint"])],
        [("v44", P["bright"]), (" · differs from this call", P["warn"])],
        [("", P["dim"])],
        [("d", P["text"]), (" this ↔ before   ", P["faint"]), ("D", P["text"]), (" this ↔ now", P["faint"])],
    ])
    s.rule("lens-r3", "lens-col", P["line"])
    s.rich("lens-foot", "lens-col", [[("enter", P["text"]), (" file story    ", P["faint"]), ("t", P["text"]), (" trace to prompt and ledger    ", P["faint"]),
                                      ("r", P["text"]), (" restore v41 (keeps v44)    ", P["faint"]), ("y", P["text"]), (" copy record id", P["faint"])]])
