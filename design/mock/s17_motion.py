"""17 · MOTION: what moves in Leash, and what each movement means.

A thing moves while it is arriving or unsettled; a settled fact is still. This
board is the motion vocabulary, built from the SDK's own named effects: twelve
of its text transitions, nine of its stock materials and six of its stage
backgrounds, each bound to one meaning. A screen may use a movement only for
the meaning given here, so motion can be read like colour and shape.
"""
from leashkit import Scene, P, MARK, rows, cols, GROW, fit, mix
from chrome import frame
from world import A

TEXT = [
    # transition, sample, meaning, ink, options
    ("keystep", "Agreed. Keeping the proof across the retry.", "an agent speaking, as it streams", "text", {}),
    ("cipher-resolve", "sha 9c41e07a 51d0a2bc 77e20c19 0be177a4", "a hash being checked against its bytes", "good", {"alphabet": "0123456789abcdef", "scrambleHz": 28}),
    ("departure-board", "§ 48,211    $35.07    182k tok", "a counter that changed", "bright", {}),
    ("station-board", "HOLD 0193 · VESPER · 4:44 LEFT", "something needs an operator", "rose", {"jitterUs": 90000}),
    ("static-resolve", "S T R A T A", "a place arriving", "bright", {}),
    ("ink-dissolve", "retain before co-sign · v41 → v42", "history, scrolled into view", "text", {}),
    ("weft-left", "» kepler → rook  line 212 is the bug", "a message from another player", "sky", {}),
    ("iris-type", "LENS · ƒ Edit append.rs · 3 files", "a lens opening on a selection", "lilac", {}),
    ("curtain-type", "PACK MEMORY · 212 items · 9 promoted", "a panel taking its title", "text", {}),
    ("ticker-type", "x_000812 opus-5.5 3.1k→412 permit", "the wire, passing", "sky", {}),
    ("scanline-type", "signatures ✓  sequence ✓  lineage ✓", "a verification pass, line by line", "good", {}),
    ("zipper-type", "witness forge co-signed head 48,211", "two ledgers closing on one head", "mint", {}),
]
MATERIALS = [
    # stock, palette, base, meaning, glyph
    ("oklch-breathe", None, None, "working: an agent is live", "◆ rook\n  working\n━━━━━━━━━━━━"),
    ("pattern-aurora", [P["ink"], "#0f1a2c", "#14142a", "#0c1220"], P["ink"], "the ground: quiet, never dead", None),
    ("pattern-plasma", ["#2a1218", "#7a2f42", P["rose"], "#f2b0a4", "#3a141d"], "#1a0c10", "a hold: heat that wants an answer", None),
    ("pattern-chevrons", ["#0c1a26", "#1d4863", P["sky"], "#b9e1f7"], "#0a121a", "the wire: bytes in transit", None),
    ("pattern-interference", ["#0b1f1a", "#1f6b57", P["mint"], "#d9fff2"], "#08140f", "witnessing: two ledgers agree", None),
    ("pattern-wave", ["#17122a", "#4a3a8a", P["lilac"], "#e6dcff"], "#0e0b1a", "memory, strengthening", None),
    ("pattern-diamond", ["#221708", "#7a5518", P["amber"], "#ffe6b0"], "#150e05", "a breaker, half-open", None),
    ("oklch-hue", None, None, "identity: every hue, one lightness", "◆ ● ▲ ■ ⬢ ◈\n▼ ◐ ◉ ⬣ ◇ ○"),
    ("gradient", None, None, "the cursor's selection", "▸ append.rs\n▸ witness.rs"),
]
STAGES = [
    # stage, options, meaning
    ("aurora", {"grid": "braille", "pattern": {"palette": ["#12203a", "#1b3a4d", "#2a2f5e", "#123a36"], "base": P["ink"]}}, "pack · calm water"),
    ("plasma", {"pattern": {"palette": ["#2a1218", "#7a2f42", P["rose"], "#3a141d"], "base": "#12090c"}}, "hold · heat"),
    ("interference", {"grid": "braille", "pattern": {"palette": ["#0b1f1a", "#1f6b57", P["mint"], "#12332b"], "base": P["ink"]}}, "proof · agreement"),
    ("concentric", {"pattern": {"palette": ["#101a2e", "#24406b", P["sky"], "#1a2a4a"], "base": P["ink"]}, "rippleOpacity": 900, "rippleRings": 3,
                    "impulses": [{"x": 6, "y": 4, "atMs": 300, "strength": 1000, "kind": "ripple", "id": 5},
                                 {"x": 15, "y": 3, "atMs": 1500, "strength": 800, "kind": "ripple", "id": 300},
                                 {"x": 10, "y": 6, "atMs": 2700, "strength": 900, "kind": "ripple", "id": 41}]}, "strata · a record lands"),
    ("chevrons", {"grid": "cells", "pattern": {"palette": ["#0c1a26", "#1d4863", P["sky"], "#0f2233"], "base": P["ink"]}, "starDensity": 200, "starPeak": 900},
     "wire · traffic"),
    ("diamond", {"grid": "vertical-halves", "pattern": {"palette": ["#17122a", "#4a3a8a", P["lilac"], "#221a40"], "base": P["ink"]},
                 "novaChance": 700, "novaCycleMs": 1400, "novaDurationMs": 900}, "launch · ignition"),
]


def build():
    s = Scene("17-motion", "Motion")
    stage = frame(s, "pack", ["design", "motion"],
                  [("r", "play again"), ("m", "motion: full · reduced · still"), ("t", "text"), ("M", "materials"), ("s", "stages"),
                   ("p", "palette")], composer=False)
    s.box("main", stage, "column", items=[rows(2), rows(15), rows(9), GROW])
    s.rich("lead", "main", [
        [("MOTION", P["bright"]), ("   a thing moves while it is arriving or unsettled; a settled fact is still.", P["text"])],
        [("each movement below is a stock Nocturne effect, used for one meaning only. ", P["dim"]), ("m", P["text"]),
         (" reduces or stops all of it; nothing is lost when it does.", P["dim"])]])

    # ---- text transitions ------------------------------------------------
    s.panel("text", "main", title="TEXT · 12 of the 36 stock transitions", padding=(2, 1, 2, 0), title_ink=P["text"])
    s.box("text-cols", "text", "row", gap=4, items=[GROW, GROW])
    for side in (0, 1):
        s.box("text-col-%d" % side, "text-cols", "column", item=rows(2))
        for k in range(6):
            index = side * 6 + k
            name, sample, meaning, ink, options = TEXT[index]
            s.box("tx-%d" % index, "text-col-%d" % side, "column", items=[rows(1), rows(1)])
            opts = {"durationUs": 900000}
            opts.update(options)
            s.add("text-effect", "tx-t-%d" % index, "tx-%d" % index, text=sample, foreground=P[ink], layout={"wrap": "none"}, hitTestable=False,
                  transition=name, transitionOptions=opts, startUs=300000 + index * 260000, frameUs=16000, preferred={"columns": 0, "rows": 1})
            s.rich("tx-c-%d" % index, "tx-%d" % index, [[(fit(name, 17), P["dim"]), (meaning, P["faint"])]])

    # ---- materials -------------------------------------------------------
    s.panel("mats", "main", title="MATERIALS · 9 of the 24 stock materials", padding=(2, 0, 2, 0), title_ink=P["text"])
    s.box("mats-row", "mats", "row", gap=1, item=cols(14))
    for i, (stock, palette, base, meaning, glyphs) in enumerate(MATERIALS):
        options = {}
        if palette:
            options.update(palette=palette, base=base)
        s.add("material", "mat-%d" % i, stock=stock, stockOptions=options or None)
        s.box("mt-%d" % i, "mats-row", "column", items=[rows(4), rows(1), rows(2)])
        if glyphs:
            s.add("label", "mt-l-%d" % i, "mt-%d" % i, text="\n" + glyphs, wrap="word", foreground=P["bright"], material="mat-%d" % i)
        else:
            s.add("label", "mt-l-%d" % i, "mt-%d" % i, text="█" * 13 * 4, wrap="cluster", foreground=P["text"], material="mat-%d" % i)
        s.label("mt-n-%d" % i, "mt-%d" % i, fit(stock.replace("pattern-", ""), 13), P["dim"])
        s.label("mt-m-%d" % i, "mt-%d" % i, meaning, P["faint"], wrap="word")

    # ---- stages ----------------------------------------------------------
    s.panel("stages", "main", title="STAGES · 6 of the 12 stage backgrounds · each place has its own weather", padding=(2, 1, 2, 0),
            title_ink=P["text"])
    s.box("stages-row", "stages", "row", gap=2, item=GROW)
    for i, (name, options, meaning) in enumerate(STAGES):
        s.box("sg-%d" % i, "stages-row", "column", items=[GROW, rows(2)])
        s.add("backdrop", "sg-b-%d" % i, "sg-%d" % i, stage=name, stageOptions=options, view={"background": P["ink"]}, frameUs=33000,
              hitTestable=False)
        s.rich("sg-c-%d" % i, "sg-%d" % i, [[(name, P["dim"])], [(meaning, P["faint"])]])
    return s
