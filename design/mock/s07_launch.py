"""07 · LAUNCH: any harness, any model, any host, on a leash from the first byte.

Starting an agent is five choices read left to right: what runs, what it
thinks with, where it runs, what it may do, and what it starts out knowing.
The band below shows exactly what will be executed and what will be captured,
before anything starts. A choice Leash cannot honour is shown as such, never
silently downgraded.
"""
from leashkit import Scene, P, GRADE, rows, cols, GROW, fit
from chrome import frame
from world import A

SEL = P["sel_bg"]


def column(s, id, parent, title, lines):
    s.panel(id, parent, title=title, padding=(1, 1, 1, 0), title_ink=P["text"])
    s.rich(id + "-lines", id, lines, reveal=(300000, 1500))


def pick(label, note, state, width):
    """state: 'on' chosen, 'off' cannot be honoured, '' available."""
    ground = SEL if state == "on" else None
    ink = P["bright"] if state == "on" else (P["faint"] if state == "off" else P["text"])
    return [[("▸ " if state == "on" else "  ", P["mint"], ground), (fit(label, width - 2), ink, ground)],
            [("  " + fit(note, width - 2), P["warn"] if state == "off" else P["dim"], ground)]]


def build():
    s = Scene("07-launch", "Launch")
    stage = frame(s, "pack", ["pack", "new agent"],
                  [("tab", "next choice"), ("j/k", "pick"), ("enter", "launch"), ("s", "save as template"), ("p", "whole pack from a file"),
                   ("?", "why is this greyed")], composer=False)
    s.box("main", stage, "column", items=[rows(2), GROW, rows(11)])
    s.rich("lead", "main", [
        [("NEW AGENT", P["bright"]), ("   joins ", P["dim"]), ("tidewatch", P["text"]), (" as ", P["dim"]), ("◈ pike", "#c9a0dc"),
         ("  ·  role ", P["dim"]), ("implementer", P["text"]), ("  ·  reports to ", P["dim"]), ("★ marlowe", P["bright"])],
        [("or start from a template:  ", P["faint"]), ("reviewer", P["text"]), ("   bounded-test", P["text"]), ("   docs", P["text"]),
         ("   fable+astra pair", P["text"]), ("   triad", P["text"])]])
    s.box("cols", "main", "row", gap=1, items=[cols(27), cols(28), cols(28), cols(28), GROW])

    w = 23
    lines = [[("12 found on the hosts", P["faint"])], [("", P["dim"])]]
    for label, note, state in [("claude code 2.1", "owned · hooks · mcp", ""), ("codex 0.173", "owned · app-server", "on"),
                               ("antigravity 1.5", "wrapped · acp", ""), ("gemini cli 0.59", "wrapped · acp", ""),
                               ("opencode", "owned · http", ""), ("cline, aider, hermes", "wrapped · pty", ""),
                               ("goose, gptme, q", "observed only", "off")]:
        lines += pick(label, note, state, w) + [[("", P["dim"])]]
    lines += [[("owned", P["mint"]), ("    a protocol", P["faint"])], [("wrapped", P["text"]), ("  pty + wire", P["faint"])],
              [("observed", P["dim"]), (" read only", P["faint"])]]
    column(s, "harness", "cols", "1 · HARNESS", lines)

    w = 24
    lines = [[("through the interposer", P["faint"])], [("", P["dim"])]]
    for label, note, state in [("gpt-6.2-sol", "openai · native", "on"), ("gpt-6.2-astra", "openai · native", ""),
                               ("opus-5.5", "anthropic, translated", ""), ("gemini-4-neon", "gemini · designed", "off"),
                               ("ollama/qwen3-coder", "local@harbor · chat", ""), ("fable-5.2", "needs your approval", "")]:
        lines += pick(label, note, state, w) + [[("", P["dim"])]]
    lines += [[("effort ", P["faint"]), ("low med ", P["dim"]), ("high", P["bright"], SEL), (" xhigh", P["dim"])],
              [("", P["dim"])], [("translated: request and", P["faint"])], [("stream proven, tools in", P["faint"])],
              [("part. See 5 · wire.", P["faint"])]]
    column(s, "model", "cols", "2 · MODEL", lines)

    lines = [[("host", P["faint"])]]
    for label, note, state in [("studio", "macOS · 4 agents", ""), ("forge", "linux · 2 agents", "on"), ("harbor", "leashd behind", "off")]:
        lines += pick(label, note, state, w)
    lines += [[("", P["dim"])], [("workspace", P["faint"])]]
    for label, note, state in [("new worktree", "wt/pike-m3", "on"), ("shared checkout", "conflicts are yours", "")]:
        lines += pick(label, note, state, w)
    lines += [[("", P["dim"])], [("cell", P["faint"])]]
    for label, note, state in [("cell", "every write seen", "on"), ("micro-vm", "lima · studio only", "off"),
                               ("worktree only", "no containment", ""), ("host", "watcher, best effort", "")]:
        lines += pick(label, note, state, w)
    column(s, "where", "cols", "3 · WHERE", lines)

    lines = [[("rule pack", P["faint"])]]
    for label, note, state in [("tidewatch/base v7", "8 rules · 3 hold", "on"), ("read-only", "no writes, no network", ""),
                               ("open", "record, stop nothing", "")]:
        lines += pick(label, note, state, w)
    lines += [[("", P["dim"])], [("limits", P["faint"])],
              [("  tokens ", P["dim"]), ("250k", P["text"]), (" a session", P["dim"])],
              [("  spend  ", P["dim"]), ("$8", P["text"]), (" then ask", P["dim"])],
              [("  stall  ", P["dim"]), ("10 min", P["text"]), (" then tell", P["dim"])],
              [("  scope  ", P["dim"]), ("ledger-core/", P["text"])],
              [("", P["dim"])], [("secrets", P["faint"])],
              [("  none", P["text"]), (" · by lease only", P["dim"])],
              [("", P["dim"])], [("review before merge", P["faint"])],
              [("  " + A["kepler"]["sigil"] + " kepler", A["kepler"]["hue"]), (" · gemini", P["dim"])],
              [("  always another model", P["faint"])]]
    column(s, "rules", "cols", "4 · MAY DO", lines)

    column(s, "knows", "cols", "5 · STARTS OUT KNOWING", [
        [("▸ ", P["mint"], SEL), (fit("context pack", 22), P["bright"], SEL)],
        [("  ", P["dim"], SEL), (fit("witness-m3", 22), P["bright"], SEL)],
        [("  6.2k tok · 4 decisions", P["dim"])],
        [("  3 open items", P["dim"])],
        [("  by ", P["dim"]), ("★ marlowe", P["bright"]), (" 14:28 ", P["dim"]), (GRADE["signed"][0], P["good"])],
        [("", P["dim"])],
        [("☑ ", P["mint"]), ("pack memory", P["text"])],
        [("  recall and store", P["dim"])],
        [("☑ ", P["mint"]), ("party line", P["text"])],
        [("  room #tidewatch", P["dim"])],
        [("☐ ", P["dim"]), ("other packs' memory", P["text"])],
        [("", P["dim"])],
        [("first words  ", P["faint"]), ("e", P["text"]), (" edit", P["faint"])],
        [("\"Take over the mirror", P["text"])],
        [(" handshake from vesper's", P["text"])],
        [(" branch; do not push.\"", P["text"])]])

    s.panel("run", "main", title="WILL RUN · nothing has started", hue=P["mint"], padding=(2, 1, 2, 0))
    s.box("run-row", "run", "row", gap=3, items=[GROW, cols(58)])
    s.rich("run-cmd", "run-row", [
        [("on ", P["dim"]), ("forge", P["bright"]), (" in cell ", P["dim"]), ("c-forge-03", P["bright"]), (" as user ", P["dim"]), ("leash-agent", P["text"]),
         (" in ", P["dim"]), ("wt/pike-m3", P["text"])],
        [("", P["dim"])],
        [("$ ", P["amber"]), ("codex ", P["bright"]), ("-m gpt-6.2-sol -c model_reasoning_effort=high \\", P["text"])],
        [("    -c model_provider=leash -c model_providers.leash.wire_api=responses \\", P["text"])],
        [("    -c model_providers.leash.base_url=", P["text"]), ("http://127.0.0.1:7071/v1", P["sky"]), (" \\", P["text"])],
        [("    -c model_providers.leash.requires_openai_auth=false", P["text"])],
        [("", P["dim"])],
        [(" enter ", P["ink"], P["mint"]), (" launch", P["bright"]), ("     about $0.90 an hour at this pack's pace", P["dim"])],
    ], reveal=(900000, 2500))
    s.rich("run-facts", "run-row", [
        [("wrap     ", P["faint"]), ("provider config", P["text"]), (" → interposer → openai", P["dim"])],
        [("control  ", P["faint"]), ("owned", P["mint"]), (" · app-server, and the pty is yours", P["dim"])],
        [("capture  ", P["faint"]), (GRADE["signed"][0] + " wire  ", P["good"]), (GRADE["signed"][0] + " transcript  ", P["good"]),
         (GRADE["signed"][0] + " files  ", P["good"]), (GRADE["signed"][0] + " terminal", P["good"])],
        [("ledger   ", P["faint"]), ("arfd@studio", P["text"]), (" · witnessed by forge ", P["dim"]), (GRADE["witnessed"][0], P["mint"])],
        [("env      ", P["faint"]), ("PATH HOME USER LANG TERM", P["text"]), (" and nothing else", P["dim"])],
        [("gaps     ", P["faint"]), (GRADE["gap"][0] + " ", P["warn"]), ("shared-memory writes are not seen on Linux", P["warn"])],
    ], reveal=(1400000, 2500))
    return s
