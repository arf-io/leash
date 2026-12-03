"""06 · CHIEF: the operator's own agent, which runs the pack on a written mandate.

The chief of staff is an agent like any other (any harness, any model) with
one difference: it is given Leash's own tools. It can read every feed, message
and reassign agents, start bounded helpers and answer the rules its mandate
lists. Everything it decides for the operator is listed, signed and reversible.
What is outside the mandate comes back to the operator as a hold.
"""
from leashkit import Scene, P, MARK, GRADE, rows, cols, GROW, fit
from chrome import frame
from world import A, AGENTS, STATE_INK


def build():
    s = Scene("06-chief", "Chief of staff")
    stage = frame(s, "chief", ["pack", "marlowe"],
                  [("enter", "send"), ("y/n", "answer"), ("m", "mandate"), ("b", "brief me now"), ("u", "undo its last decision"),
                   ("g", "task graph"), ("@", "address an agent")], address="@marlowe", draft="yes, always, within ledger-core")
    marlowe = A["marlowe"]
    s.box("main", stage, "row", gap=1, items=[GROW, cols(48), cols(35)])

    # ---- the conversation -----------------------------------------------
    s.panel("talk", "main", title="%s marlowe · chief of staff · claude · opus-5.5 · owned" % marlowe["sigil"], padding=(2, 1, 2, 0),
            title_ink=P["bright"])
    s.box("talk-col", "talk", "column", items=[rows(2), rows(1), rows(5), rows(1), rows(12), rows(1), rows(5), GROW])
    s.rich("talk-1", "talk-col", [
        [("14:02 ", P["faint"]), ("you    ", P["bright"]), ("ship witness retention today.", P["bright"])],
        [("       ", P["dim"]), ("       keep me out of the weeds.", P["bright"])]])
    s.label("talk-g1", "talk-col", "")
    s.rich("talk-2", "talk-col", [
        [("14:02 ", P["faint"]), (marlowe["sigil"] + "      ", P["bright"]), ("Plan, in four lanes:", P["text"])],
        [("              ", P["dim"]), (A["rook"]["sigil"] + " rook", A["rook"]["hue"]), (" implements · ", P["text"]),
         (A["vesper"]["sigil"] + " vesper", A["vesper"]["hue"]), (" mirrors", P["text"])],
        [("              ", P["dim"]), (A["kepler"]["sigil"] + " kepler", A["kepler"]["hue"]), (" reviews · ", P["text"]),
         (A["juno"]["sigil"] + " juno", A["juno"]["hue"]), (" tests", P["text"])],
        [("              I ask before a force-push, a secret,", P["text"])],
        [("              or anything outside the repo.", P["text"])]])
    s.label("talk-g2", "talk-col", "")
    s.rich("talk-3", "talk-col", [
        [("14:32 ", P["faint"]), (marlowe["sigil"] + " BRIEF", P["bright"]), ("  three things since you looked", P["dim"])],
        [("", P["dim"])],
        [("       1 ", P["dim"]), (MARK["hold"] + " ", P["rose"]), (A["vesper"]["sigil"] + " vesper", A["vesper"]["hue"]),
         (" is held on a force-push.", P["text"])],
        [("         Outside my mandate. It is yours: ", P["dim"]), ("h", P["text"])],
        [("       2 ", P["dim"]), (A["rook"]["sigil"] + " rook", A["rook"]["hue"]), (" and ", P["text"]),
         (A["kepler"]["sigil"] + " kepler", A["kepler"]["hue"]), (" agree on the bug at", P["text"])],
        [("         append.rs:212. The fix is in flight.", P["text"])],
        [("       3 ", P["dim"]), ("FileConflict", P["amber"]), (" opened: both edited", P["text"])],
        [("         append.rs. I paused kepler's edit.", P["text"])],
        [("         Nothing was lost; v44 is held.", P["dim"])],
        [("", P["dim"])],
        [("       ASK ", P["amber"]), ("may I settle same-file conflicts by", P["bright"])],
        [("           giving the file to one agent?  ", P["bright"]), ("y n always", P["text"])]], reveal=(500000, 4500))
    s.label("talk-g3", "talk-col", "")
    s.rich("talk-4", "talk-col", [
        [("WHAT IT USED TO SAY THIS", P["faint"])],
        [(MARK["tool"] + " leash.feed", P["lilac"]), (" ×7   ", P["dim"]), (MARK["tool"] + " leash.holds", P["lilac"]), (" ×1   ", P["dim"]),
         (MARK["tool"] + " leash.diff", P["lilac"]), (" ×2", P["dim"])],
        [(MARK["memory"] + " recalled 2", P["lilac"]), ("  ", P["dim"]), ("\"co-sign only what it retains\"", P["dim"])],
        [(MARK["wire"] + " x_000813", P["sky"]), ("  opus-5.5  6.4k→318  $0.14  ", P["dim"]), (GRADE["signed"][0], P["good"])],
        [("space", P["text"]), (" open its lens", P["faint"])]])
    s.label("talk-rest", "talk-col", "")

    # ---- the delegation -------------------------------------------------
    s.panel("tree", "main", title="DELEGATED · 6 tasks · 1 blocked", padding=(2, 1, 1, 0), title_ink=P["text"])
    tasks = {"rook": ("retain before co-sign", 70, "append.rs · 2 edits"), "vesper": ("mirror handshake on forge", 55, "held: force-push"),
             "kepler": ("review rook's diff", 40, "1 note sent"), "juno": ("e2e: mirror behind, then up", 60, "waits on rook"),
             "moss": ("WITNESS.md", 10, "idle since 13:10"), "wren": ("bench the append path", 85, "p50 1.84 ms")}
    lines = [[(marlowe["sigil"] + " marlowe", P["bright"]), ("   mandate v3 · $35.07 of $60", P["dim"])], [("│", P["line"])]]
    pack = [a for a in AGENTS if a["name"] != "marlowe"]
    for i, agent in enumerate(pack):
        last = i == len(pack) - 1
        task, done, note = tasks[agent["name"]]
        filled = round(done / 100 * 12)
        lines.append([("└─ " if last else "├─ ", P["faint"]), (agent["sigil"] + " " + fit(agent["name"], 8), agent["hue"]),
                      (fit(task, 26), P["bright"] if agent["state"] == "working" else P["text"])])
        lines.append([("   " if last else "│  ", P["faint"]), ("  ", P["dim"]), ("━" * filled, agent["hue"]), ("━" * (12 - filled), P["line"]),
                      (" %3d%%  " % done, P["dim"]), (fit(agent["state"], 9), STATE_INK[agent["state"]])])
        lines.append([("   " if last else "│  ", P["faint"]), ("  " + fit(note, 30), P["rose"] if "held" in note else P["faint"])])
        lines.append([("   " if last else "│", P["faint"])])
    lines += [[("DEPENDS", P["faint"])],
              [(A["juno"]["sigil"] + " juno", A["juno"]["hue"]), (" ← ", P["dim"]), (A["rook"]["sigil"] + " rook", A["rook"]["hue"]),
               (" ← ", P["dim"]), (A["kepler"]["sigil"] + " kepler", A["kepler"]["hue"]), ("  review gates merge", P["faint"])],
              [(A["vesper"]["sigil"] + " vesper", A["vesper"]["hue"]), (" ← ", P["dim"]), ("you", P["bright"]), ("   the hold", P["faint"])]]
    s.rich("tree-lines", "tree", lines, reveal=(800000, 2500))

    # ---- the mandate ----------------------------------------------------
    s.panel("mandate", "main", title="MANDATE v3 · signed by you 13:58", padding=(2, 1, 1, 0), title_ink=P["text"])
    s.box("mandate-col", "mandate", "column", items=[rows(19), rows(1), rows(1), rows(1), GROW])
    s.rich("mandate-a", "mandate-col", [
        [("MAY", P["good"])],
        [(" message, queue, reassign", P["text"])],
        [(" start helpers up to sonnet", P["text"])],
        [(" and luna, $5 each", P["text"])],
        [(" answer ASK from the allow-list", P["text"])],
        [(" pause an agent, never end one", P["text"])],
        [("", P["dim"])],
        [("MUST ASK YOU", P["amber"])],
        [(" any HOLD", P["text"])],
        [(" secrets and vault leases", P["text"])],
        [(" spend past $60 a day", P["text"])],
        [(" anything outside ledger-core", P["text"])],
        [(" starting opus/sol/fable/astra", P["text"])],
        [("", P["dim"])],
        [("NEVER", P["rose"])],
        [(" decide its own escalation", P["text"])],
        [(" edit rules or this mandate", P["text"])],
        [(" sign as you", P["text"])],
        [("", P["dim"])]])
    s.rich("mandate-b", "mandate-col", [[("BUDGET ", P["faint"]), ("$35.07", P["bright"]), (" of $60", P["dim"])]])
    s.bar("mandate-bar", "mandate-col", 3507, 6000, P["mint"])
    s.label("mandate-g", "mandate-col", "")
    s.rich("mandate-c", "mandate-col", [
        [("DECIDED FOR YOU TODAY", P["faint"]), ("  14", P["text"])],
        [("14:31 ", P["faint"]), ("paused ", P["text"]), (A["kepler"]["sigil"], A["kepler"]["hue"]), (" edit", P["text"]),
         ("   " + GRADE["signed"][0], P["good"])],
        [("14:20 ", P["faint"]), ("WARN budget ", P["text"]), (A["rook"]["sigil"], A["rook"]["hue"]), ("    " + GRADE["signed"][0], P["good"])],
        [("13:51 ", P["faint"]), ("ASK net crates.io ", P["text"]), ("ok", P["good"]), ("  " + GRADE["signed"][0], P["good"])],
        [("13:10 ", P["faint"]), ("started ", P["text"]), (A["moss"]["sigil"] + " moss", A["moss"]["hue"]), ("   " + GRADE["signed"][0], P["good"])],
        [("u", P["text"]), (" undo   ", P["faint"]), ("enter", P["text"]), (" why", P["faint"])]])
    return s
