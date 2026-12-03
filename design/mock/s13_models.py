"""13 · MODELS: any harness with any model, and the truth about each pairing.

A harness speaks one wire protocol and a provider another. The interposer
routes and, where it can, translates. This is the whole matrix, with each cell
graded by evidence: proven end to end, request only, designed, or refused.
Leash never shows a pairing as working because its name resolves.
"""
from leashkit import Scene, P, MARK, GRADE, rows, cols, GROW, fit
from chrome import frame

HARNESS = [("claude code", "messages", "base URL + managed key"), ("codex", "responses", "provider config args"),
           ("antigravity", "gemini native", "forward proxy, tunnelled"), ("gemini cli", "gemini native", "base URL"),
           ("opencode", "chat", "base URL"), ("cline · aider", "chat", "base URL")]
BACKENDS = ["anthropic", "openai", "gemini", "local"]
# P proven · R request only · D designed · X refused · N native
CELL = {"N": ("● native", P["good"]), "P": ("● proven", P["good"]), "R": ("◐ request", P["amber"]), "D": ("○ designed", P["dim"]),
        "X": ("✗ refused", P["bad"])}
MATRIX = ["NRDP", "RNDP", "XXNX", "DDND", "PPDN", "PPDN"]


def build():
    s = Scene("13-models", "Models and harnesses")
    stage = frame(s, "wire", ["pack", "wire", "models"],
                  [("j/k ←/→", "cell"), ("enter", "evidence"), ("t", "run the pairing test"), ("a", "alias"), ("b", "backends"),
                   ("h", "harness settings"), ("k", "keys and leases")], composer=False)
    s.box("main", stage, "column", items=[rows(19), GROW])

    s.panel("matrix", "main", title="PAIRINGS · harness down, backend across · each cell is graded by a test that ran", padding=(2, 1, 1, 0),
            title_ink=P["text"])
    head = [(fit("HARNESS", 15), P["faint"]), (fit("SPEAKS", 15), P["faint"]), (fit("WRAPPED BY", 27), P["faint"])]
    for b in BACKENDS:
        head.append((fit(b.upper(), 14), P["faint"]))
    head.append((fit("CONTROL", 24), P["faint"]))
    control = ["owned · stream-json", "owned · app-server", "wrapped · acp, pty", "wrapped · acp, pty", "owned · http server",
               "wrapped · pty"]
    lines = [head, [("", P["dim"])]]
    for i, (name, speaks, wrap) in enumerate(HARNESS):
        row = [(fit(name, 15), P["bright"]), (fit(speaks, 15), P["dim"]), (fit(wrap, 27), P["text"])]
        for j, code in enumerate(MATRIX[i]):
            text, ink = CELL[code]
            g = P["sel_bg"] if (i, j) == (0, 1) else None
            row.append((fit(text, 14), ink, g))
        row.append((fit(control[i], 24), P["dim"]))
        lines += [row, [("", P["dim"])]]
    lines += [[("● native", P["good"]), (" same protocol both sides   ", P["faint"]), ("● proven", P["good"]), (" request, stream and tools pass the pairing test   ", P["faint"]),
               ("◐ request", P["amber"]), (" responses not yet translated   ", P["faint"])],
              [("○ designed", P["dim"]), (" no code yet   ", P["faint"]), ("✗ refused", P["bad"]),
               (" antigravity signs in to its own provider; it can be watched through the tunnel, not re-routed", P["faint"])]]
    s.rich("matrix-rows", "matrix", lines, reveal=(300000, 700))

    s.box("low", "main", "row", gap=1, items=[GROW, cols(50)])
    s.panel("cell", "low", title="claude code → openai · ◐ request only", hue=P["amber"], padding=(2, 1, 1, 0))
    s.rich("cell-lines", "cell", [
        [("WHAT HAPPENS", P["faint"])],
        [("  messages request ", P["text"]), ("→", P["dim"]), (" responses request", P["text"]), ("      lossless translator ", P["dim"]), (GRADE["signed"][0], P["good"])],
        [("  responses stream ", P["text"]), ("→", P["dim"]), (" messages stream", P["text"]), ("        text ", P["dim"]), (GRADE["signed"][0], P["good"]),
         ("  tool calls ", P["dim"]), (GRADE["gap"][0], P["warn"])],
        [("  tool results     ", P["text"]), ("→", P["dim"]), (" function outputs", P["text"]), ("       not written", P["warn"])],
        [("", P["dim"])],
        [("PAIRING TEST  ", P["faint"]), ("ran 14:02 on studio · 11 of 18 cases", P["text"])],
        [("  " + GRADE["signed"][0] + " plain turn    " + GRADE["signed"][0] + " streamed turn    " + GRADE["signed"][0] + " system prompt    " +
          GRADE["signed"][0] + " images", P["good"])],
        [("  " + GRADE["failed"][0] + " parallel tool calls    " + GRADE["failed"][0] + " tool result round trip    " +
          GRADE["failed"][0] + " thinking blocks", P["bad"])],
        [("", P["dim"])],
        [("So Leash will launch this pairing for ", P["dim"]), ("chat", P["text"]), (" and refuse it for ", P["dim"]), ("tool use", P["text"]),
         (",", P["dim"])],
        [("and says so on the launch screen before anything starts.", P["dim"])],
        [("", P["dim"])],
        [("t", P["text"]), (" run again   ", P["faint"]), ("enter", P["text"]), (" open the failing exchange in 5 · wire", P["faint"])],
    ], reveal=(900000, 1500))

    s.box("side", "low", "column", items=[rows(15), GROW])
    s.panel("alias", "side", title="NAMES · what a model name resolves to", padding=(1, 1, 1, 0), title_ink=P["text"])
    w = [14, 14, 18]
    s.table("alias-rows", "alias", ["YOU SAY", "BACKEND", "IT SENDS"], [
        [("opus", P["bright"]), ("anthropic", P["text"]), ("claude-opus-5-5", P["dim"])],
        [("sonnet", P["bright"]), ("anthropic", P["text"]), ("claude-sonnet-5-5", P["dim"])],
        [("haiku", P["bright"]), ("anthropic", P["text"]), ("claude-haiku-5-5", P["dim"])],
        [("fable", P["bright"]), ("anthropic", P["text"]), ("claude-fable-5-2", P["dim"])],
        [("sol", P["bright"]), ("openai", P["text"]), ("gpt-6.2-sol", P["dim"])],
        [("astra", P["bright"]), ("openai", P["text"]), ("gpt-6.2-astra", P["dim"])],
        [("luna", P["bright"]), ("openai", P["text"]), ("gpt-6-luna", P["dim"])],
        [("terra", P["bright"]), ("openai", P["text"]), ("gpt-6.1-terra", P["dim"])],
        [("neon", P["bright"]), ("gemini", P["text"]), ("gemini-4-neon", P["dim"])],
        [("ollama/…", P["bright"]), ("local@harbor", P["text"]), ("prefix stripped", P["dim"])],
        [("latest", P["mint"]), ("asked daily", P["dim"]), ("pinned per session", P["dim"])],
    ], w, reveal=(1200000, 900))

    s.panel("vaultkeys", "side", title="KEYS · never in an agent's hands", padding=(1, 1, 1, 0), title_ink=P["text"])
    s.rich("vaultkeys-lines", "vaultkeys", [
        [("the child gets a placeholder key", P["text"])],
        [("  sk-leash-managed-…", P["dim"])],
        [("the interposer swaps in the real one", P["text"])],
        [("  from the vault, by lease", P["dim"])],
        [("", P["dim"])],
        [("anthropic  ", P["text"]), ("oauth · you", P["dim"]), ("     " + GRADE["signed"][0], P["good"])],
        [("openai     ", P["text"]), ("oauth · you", P["dim"]), ("     " + GRADE["signed"][0], P["good"])],
        [("gemini     ", P["text"]), ("agy's own login", P["dim"]), (" " + GRADE["gap"][0], P["warn"])],
        [("local      ", P["text"]), ("none needed", P["dim"])],
        [("", P["dim"])],
        [("env passed to a child:", P["faint"])],
        [("PATH HOME USER LANG TERM", P["text"])],
    ])
    return s
