"""10 · RULES: governance and the policy engine, as the operator reads them.

Three questions on one screen. What is allowed (the rule pack, each rule with
its disposition and how often it fired). What is tripping (circuit breakers
and budgets, each with the live value that feeds it). Who may decide (the
operator, the chief of staff within its mandate, and the gates no single agent
can pass alone). Every evaluation is a ledger record and can be opened.
"""
from leashkit import Scene, P, MARK, GRADE, rows, cols, GROW, fit
from chrome import frame
from world import A, RULES, BREAKERS

DISP = {"PASS": P["good"], "WARN": P["amber"], "ASK": P["sky"], "DEFER": P["lilac"], "HOLD": P["rose"], "BLOCK": P["bad"], "WITHHOLD": P["amber"]}
STATE = {"closed": P["good"], "half-open": P["amber"], "open": P["rose"]}


def build():
    s = Scene("10-rules", "Rules")
    stage = frame(s, "rules", ["pack", "rules"],
                  [("j/k", "rule"), ("enter", "open"), ("e", "edit (signed)"), ("t", "try against history"), ("b", "breakers"), ("a", "authority"),
                   ("p", "packs"), ("d", "decisions")], composer=False)
    s.box("main", stage, "column", items=[GROW, rows(11)])
    s.box("top", "main", "row", gap=1, items=[GROW, cols(45), cols(38)])

    # ---- rules ----------------------------------------------------------
    s.panel("pack", "top", title="RULE PACK tidewatch/base v7 · signed by you · applies to 7 agents", padding=(1, 1, 1, 0), title_ink=P["text"])
    s.box("pack-col", "pack", "column", items=[rows(1 + 2 * len(RULES)), rows(1), GROW])
    lines = [[(fit("RULE", 27), P["faint"]), (fit("ACTS", 9), P["faint"]), (fit("24 H", 7), P["faint"]), (fit("LAST", 6), P["faint"])]]
    for rule, when, disp, hits, last in RULES:
        g = P["sel_bg"] if rule == "git.no-force-push" else None
        lines.append([("▸" if g else " ", P["mint"], g), (fit(rule, 26), P["bright"] if g else P["text"], g), (fit(disp, 9), DISP[disp], g),
                      (fit(str(hits) if hits else "·", 7), P["text"] if hits else P["faint"], g), (fit(last, 6), P["dim"], g)])
        lines.append([(" ", P["dim"], g), (fit("  when " + when, 52), P["dim"], g)])
    s.rich("pack-rules", "pack-col", lines, reveal=(300000, 1500))
    s.rule("pack-r", "pack-col", P["line"])
    s.rich("pack-src", "pack-col", [
        [("git.no-force-push", P["bright"]), ("  as written", P["faint"])],
        [("  on ", P["lilac"]), ("shell", P["text"]), (" where ", P["lilac"]), ("argv ~ `git push --force*`", P["text"])],
        [("  unless ", P["lilac"]), ("branch.authors == [self]", P["text"])],
        [("  then ", P["lilac"]), ("hold", P["rose"]), (" for ", P["lilac"]), ("operator", P["text"]), (" within ", P["lilac"]), ("5m", P["text"]),
         (" else ", P["lilac"]), ("deny", P["rose"])],
        [("", P["dim"])],
        [("t", P["text"]), (" would have fired 4× last week: 3 held, 1 self-only", P["faint"])]])

    # ---- breakers -------------------------------------------------------
    s.panel("breakers", "top", title="BREAKERS · what is tripping", padding=(2, 1, 2, 0), title_ink=P["text"])
    items = []
    for _ in BREAKERS:
        items += [rows(1), rows(1), rows(1)]
    s.box("breakers-col", "breakers", "column", items=items + [GROW])
    for i, (kind, state, value, limit, fed) in enumerate(BREAKERS):
        ink = STATE[state]
        s.rich("br-a-%d" % i, "breakers-col", [[(fit(kind, 19), P["bright"] if state != "closed" else P["text"]), (fit(state, 10), ink),
                                                (("%s / %s" % (value, limit)).rjust(10), P["dim"])]])
        s.bar("br-b-%d" % i, "breakers-col", value, limit, ink)
        s.rich("br-c-%d" % i, "breakers-col", [[(fit(fed, 39), P["warn"] if state == "open" else P["faint"])]])
    s.rich("br-foot", "breakers-col", [
        [("", P["dim"])],
        [("open", P["rose"]), (" pauses the agents it names", P["dim"])],
        [("half-open", P["amber"]), (" lets one attempt through", P["dim"])],
        [("FileConflict paused ", P["dim"]), (A["kepler"]["sigil"] + " kepler", A["kepler"]["hue"])],
        [("  by ", P["dim"]), ("★ marlowe", P["bright"]), (" 14:31 ", P["dim"]), (GRADE["signed"][0], P["good"])]])

    # ---- authority ------------------------------------------------------
    s.panel("auth", "top", title="AUTHORITY · who may decide", padding=(2, 1, 1, 0), title_ink=P["text"])
    s.rich("auth-lines", "auth", [
        [("◇ you", P["bright"]), ("  operator", P["dim"])],
        [("  every HOLD · rule edits", P["text"])],
        [("  mandates · secrets", P["text"])],
        [("  key ed25519 9f2c…41aa", P["faint"])],
        [("", P["dim"])],
        [("★ marlowe", P["bright"]), ("  chief of staff", P["dim"])],
        [("  ASK from its allow-list", P["text"])],
        [("  pause, reassign, brief", P["text"])],
        [("  mandate v3 · 14 decisions", P["faint"])],
        [("", P["dim"])],
        [("⬡ guardian", P["lilac"]), ("  local model", P["dim"])],
        [("  scores each request for", P["text"])],
        [("  drift and injection", P["text"])],
        [("  advises; never decides", P["faint"])],
        [("", P["dim"])],
        [("GATES NO AGENT PASSES ALONE", P["faint"])],
        [(GRADE["signed"][0] + " ", P["good"]), ("review by another model", P["text"])],
        [(GRADE["signed"][0] + " ", P["good"]), ("tests green in CI", P["text"])],
        [(GRADE["gap"][0] + " ", P["warn"]), ("two-model sign-off", P["text"])],
        [("  on rule packs: not set", P["warn"])],
    ], reveal=(900000, 2000))

    # ---- decisions ------------------------------------------------------
    s.panel("dec", "main", title="DECISIONS · every evaluation is a record · 2,612 this month", padding=(2, 0, 1, 0), title_ink=P["text"])
    w = [10, 11, 23, 8, 46, 20, 12]
    rowsd = [("14:32:05", "vesper", "git.no-force-push", "HOLD", "$ git push --force origin feat/witness-mirror", "waiting on you 4:44", "§48,209"),
             ("14:31:40", "juno", "wire.secret-shaped", "REWRITE", "MIRROR_TOKEN withheld from the model", "interposer", "§48,188"),
             ("14:31:06", "rook", "fs.outside-workspace", "PASS", "Edit crates/ledger/src/append.rs", "arfd@studio", "§48,206"),
             ("14:20:11", "rook", "budget.session-tokens", "WARN", "session at 150k of 250k", "★ marlowe told rook", "§47,960"),
             ("13:51:02", "wren", "net.first-contact", "ASK", "connect static.crates.io:443", "★ marlowe allowed", "§47,711"),
             ("12:07:44", "vesper", "deps.new-crate", "DEFER", "Cargo.toml gains `zerocopy`", "queued for review", "§47,102"),
             ("11:58:30", "moss", "fs.outside-workspace", "BLOCK", "Write ~/.config/…", "refused, told why", "§47,066")]
    body = []
    for at, who, rule, disp, what, by, seq in rowsd:
        agent = A[who]
        ink = P["amber"] if disp == "REWRITE" else DISP[disp]
        body.append([(at, P["dim"]), (agent["sigil"] + " " + who, agent["hue"]), (rule, P["text"]), (disp, ink), (what, P["text"]),
                     (by, P["rose"] if "waiting" in by else P["dim"]), (GRADE["signed"][0] + " " + seq, P["good"])])
    s.table("dec-rows", "dec", ["AT", "WHO", "RULE", "ACTED", "ON", "RESOLVED BY", "RECORD"], body, w, reveal=(1200000, 1000))
    return s
