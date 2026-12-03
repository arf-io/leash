"""09 · WIRE: every byte between an agent and its model, as it crossed.

The interposer sits between each harness and each provider. This is its
ledger: one row per exchange, with the route taken, what was translated, what
the policy said, and the exact bytes received and the exact bytes forwarded.
When the two differ, both are kept and the reason is recorded beside them.
"""
from leashkit import Scene, P, MARK, GRADE, rows, cols, GROW, fit
from chrome import frame
from world import A, WIRE

VERDICT = {"permit": P["good"], "hold": P["rose"], "rewrite": P["amber"], "deny": P["bad"]}


def build():
    s = Scene("09-wire", "Wire")
    stage = frame(s, "wire", ["pack", "wire"],
                  [("j/k", "exchange"), ("enter", "open bytes"), ("o", "original"), ("f", "forwarded"), ("r", "routes"), ("a", "by agent"),
                   ("m", "by model"), ("/", "search the wire")], composer=False)
    s.box("main", stage, "column", items=[rows(7), GROW])

    # ---- routes ---------------------------------------------------------
    s.box("top", "main", "row", gap=1, items=[GROW, cols(54)])
    s.panel("routes", "top", title="ROUTES · one listener, 127.0.0.1:7071 · every harness enters here", padding=(2, 0, 1, 0), title_ink=P["text"])
    w = [14, 25, 20, 8, 8, 8]
    s.table("routes-rows", "routes", ["BACKEND", "TAKES", "SPEAKS", "TODAY", "P50", "STATE"], [
        [("anthropic", P["text"]), ("claude-*  opus  sonnet", P["dim"]), ("messages", P["text"]), ("412", P["text"]), ("0.9 s", P["text"]), (GRADE["signed"][0] + " up", P["good"])],
        [("openai", P["text"]), ("gpt-*  sol astra luna", P["dim"]), ("responses", P["text"]), ("388", P["text"]), ("0.8 s", P["text"]), (GRADE["signed"][0] + " up", P["good"])],
        [("gemini", P["text"]), ("gemini-*  (CONNECT)", P["dim"]), ("native, tunnelled", P["text"]), ("201", P["text"]), ("1.3 s", P["text"]), (GRADE["signed"][0] + " up", P["good"])],
        [("local@harbor", P["text"]), ("ollama/  lm-studio/", P["dim"]), ("chat completions", P["text"]), ("96", P["text"]), ("5.2 s", P["amber"]), (GRADE["gap"][0] + " slow", P["warn"])],
    ], w)
    s.panel("mix", "top", title="LAST HOUR · tokens out by route", padding=(2, 0, 2, 0), title_ink=P["text"])
    s.add("plot", "mix-bars", "mix", kind="bars", sampling="half-block", foreground=P["sky"], autoY=True, barGap=1, sampleColors=True,
          reveal={"startUs": 300000, "durationUs": 1100000, "easing": "smooth", "style": "wipe"},
          data=[{"y": v, "color": c} for v, c in [(8, P["mint"]), (11, P["mint"]), (9, P["mint"]), (14, P["mint"]), (12, P["amber"]), (7, P["amber"]),
                                                 (10, P["amber"]), (6, P["sky"]), (9, P["sky"]), (5, P["sky"]), (3, P["rose"]), (4, P["rose"])]])

    # ---- exchanges ------------------------------------------------------
    s.box("mid", "main", "row", gap=1, items=[GROW, cols(64)])
    s.panel("list", "mid", title="EXCHANGES · newest first", padding=(1, 0, 1, 0), title_ink=P["text"])
    w = [9, 9, 9, 15, 6, 5, 6, 8]
    body = []
    for seq, at, who, route, model, tin, tout, ms, verdict, note in WIRE:
        agent = A[who]
        ground = P["sel_bg"] if seq == "x_000808" else None
        body.append([(seq, P["bright"] if ground else P["text"], ground), (at, P["dim"], ground), (agent["sigil"] + " " + who, agent["hue"], ground),
                     (model, P["text"], ground), (tin, P["dim"], ground), (tout, P["dim"], ground),
                     ("%.1fs" % (ms / 1000), P["amber"] if ms > 3000 else P["dim"], ground), (verdict, VERDICT[verdict], ground)])
        if note:
            body.append([("", P["dim"], ground), ("", P["dim"], ground), ("", P["dim"], ground), (note, VERDICT[verdict] if verdict != "permit" else P["faint"], ground),
                         ("", P["dim"], ground), ("", P["dim"], ground), ("", P["dim"], ground), ("", P["dim"], ground)])
    # the note spans columns: write it as its own line
    lines = [[(fit(h, n), P["faint"]) for h, n in zip(["EXCHANGE", "AT", "WHO", "MODEL", "IN", "OUT", "TOOK", "VERDICT"], w)]]
    for seq, at, who, route, model, tin, tout, ms, verdict, note in WIRE:
        agent = A[who]
        g = P["sel_bg"] if seq == "x_000808" else None
        lines.append([(fit(seq, w[0]), P["bright"] if g else P["text"], g), (fit(at, w[1]), P["dim"], g), (fit(agent["sigil"] + " " + who, w[2]), agent["hue"], g),
                      (fit(model, w[3]), P["text"], g), (fit(tin, w[4]), P["dim"], g), (fit(tout, w[5]), P["dim"], g),
                      (fit("%.1fs" % (ms / 1000), w[6]), P["amber"] if ms > 3000 else P["dim"], g), (fit(verdict, w[7]), VERDICT[verdict], g)])
        if note:
            lines.append([(fit("", w[0] + w[1]), P["dim"], g), (fit("↳ " + note, sum(w[2:])), VERDICT[verdict] if verdict != "permit" else P["faint"], g)])
    s.rich("list-rows", "list", lines, reveal=(500000, 900))

    juno = A["juno"]
    s.panel("one", "mid", title="x_000808 · %s juno · sonnet-5.5 · REWRITE" % juno["sigil"], hue=P["amber"], padding=(2, 1, 2, 0))
    s.box("one-col", "one", "column", items=[rows(3), rows(1), rows(7), rows(1), rows(7), rows(1), GROW])
    s.rich("one-head", "one-col", [
        [("claude code → 127.0.0.1:7071 → anthropic   640 ms", P["text"])],
        [("POST /v1/messages   stream   1.7k in · 203 out", P["dim"])],
        [("rule ", P["dim"]), ("wire.secret-shaped", P["amber"]), (" → REWRITE   ", P["dim"]), (GRADE["signed"][0] + " §48,188", P["good"])]])
    s.rule("one-r1", "one-col", P["line"])
    s.rich("one-orig", "one-col", [
        [("ORIGINAL", P["bright"]), ("  as the harness sent it · 7,412 B held", P["dim"])],
        [("sha 3f0a…c1d2", P["dim"])],
        [("", P["dim"])],
        [("  …\"content\": \"the mirror rejects us, here is the", P["text"])],
        [("  config:\\nMIRROR_TOKEN=", P["text"]), ("mt_live_8Qz…(40 chars)", P["rose"], P["del_bg"])],
        [("  \\nMIRROR_URL=https://mirror.internal:7443\"…", P["text"])],
        [("", P["dim"])]])
    s.rule("one-r2", "one-col", P["line"])
    s.rich("one-fwd", "one-col", [
        [("FORWARDED", P["bright"]), ("  as the provider received it · 7,396 B held", P["dim"])],
        [("sha b77e…04a9", P["dim"])],
        [("", P["dim"])],
        [("  …\"content\": \"the mirror rejects us, here is the", P["text"])],
        [("  config:\\nMIRROR_TOKEN=", P["text"]), ("[withheld by leash: lease_77]", P["mint"], P["add_bg"])],
        [("  \\nMIRROR_URL=https://mirror.internal:7443\"…", P["text"])],
        [("", P["dim"])]], reveal=(1300000, 3000))
    s.rule("one-r3", "one-col", P["line"])
    s.rich("one-foot", "one-col", [
        [("both byte strings are in custody; the difference is 1 span, 16 B", P["dim"])],
        [("the agent was told: ", P["dim"]), ("\"a secret was withheld from the model\"", P["text"])],
        [("the response was forwarded unchanged ", P["dim"]), (GRADE["signed"][0], P["good"])],
        [("", P["dim"])],
        [("o", P["text"]), (" original   ", P["faint"]), ("f", P["text"]), (" forwarded   ", P["faint"]), ("d", P["text"]), (" diff   ", P["faint"]),
         ("t", P["text"]), (" trace   ", P["faint"]), ("R", P["text"]), (" the rule", P["faint"])]])
    return s
