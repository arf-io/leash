"""08 · PROOF: from any object, the whole chain that explains it, and how far it can be proven.

Trace walks one thing (here, version 42 of a file) back to the words that
caused it and forward to the ledger record that binds it. Each link names the
original bytes Leash holds, their hash, who signed for them and who witnessed
that. The panel on the right re-checks all of it on demand and says plainly
what the chain does not prove.
"""
from leashkit import Scene, P, MARK, GRADE, rows, cols, GROW, fit
from chrome import frame
from world import A

W2 = (GRADE["witnessed"][0], P["mint"])
S1 = (GRADE["signed"][0], P["good"])


def link(mark, ink, name, what, seq, grade=W2, sub=()):
    lines = [[(mark + " ", ink), (fit(name, 20), P["bright"]), (fit(what, 53), P["text"]), (fit(seq, 13), P["dim"]), grade]]
    for text, colour in sub:
        lines.append([("│   ", P["faint"]), (fit(text, 86), colour)])
    lines.append([("│", P["faint"])])
    return lines


def build():
    s = Scene("08-proof", "Proof")
    stage = frame(s, "proof", ["pack", "append.rs", "v42", "trace"],
                  [("j/k", "link"), ("enter", "open the bytes"), ("v", "verify again"), ("x", "export bundle"), ("w", "witnesses"),
                   ("g", "as a graph"), ("0", "in strata")], composer=False)
    rook, marlowe = A["rook"], A["marlowe"]
    s.box("main", stage, "column", items=[GROW, rows(10)])
    s.box("top", "main", "row", gap=1, items=[GROW, cols(45)])

    s.panel("chain", "top", title="TRACE · why append.rs v42 exists, and what vouches for it", padding=(2, 1, 1, 0), title_ink=P["text"])
    lines = []
    lines += link(MARK["msg"], P["bright"], "mandate v3", "you → " + marlowe["sigil"] + " marlowe · ship witness retention", "§47,902")
    lines += link(MARK["msg"], P["bright"], "delegation", marlowe["sigil"] + " marlowe → " + rook["sigil"] + " rook · witness retention first", "§48,130")
    lines += link(MARK["prompt"], P["bright"], "prompt · turn 12", "\"make the witness retain exact records before…\"", "§48,131")
    lines += link(MARK["wire"], P["sky"], "exchange x_000805", "opus-5.5 via anthropic · 2.8k in · 377 out · 1.5 s", "§48,203–5", sub=[
        ("request   6,204 B held  sha 51d0…a2bc   forwarded unchanged", P["dim"]),
        ("response  1,911 B held  sha a09e…77f1   stream of 38 chunks, every boundary kept", P["dim"])])
    lines += link(MARK["hold"], P["good"], "policy", "rule fs.inside-workspace → PASS · by arfd@studio", "§48,206")
    lines += [[(MARK["tool"] + " ", P["lilac"], P["sel_bg"]), (fit("tool call · Edit", 20), P["bright"], P["sel_bg"]),
               (fit("append.rs +18 −4 · 412 ms · exit ok", 53), P["bright"], P["sel_bg"]), (fit("§48,207", 13), P["text"], P["sel_bg"]),
               (W2[0], W2[1], P["sel_bg"])],
              [("│   ", P["faint"]), (fit("input 1,204 B held  sha 9c41…e07a   result 96 B held  sha 2b7f…1d03", 86), P["dim"])],
              [("│", P["faint"])]]
    lines += link(MARK["edit"], P["mint"], "file effect", "v41 → v42 · writer pid 60388 claude · inode 8841207", "§48,207.fs", sub=[
        ("before  6,120 B held  sha 77e2…0c19     after  6,711 B held  sha 0c19…5be2", P["dim"]),
        ("also in the same call: append.rs.orig made and removed by rustfmt, held, unowned", P["warn"])])
    lines += [[(MARK["record"] + " ", P["good"]), (fit("ledger", 20), P["bright"]), (fit("leaf 9c41…e07a · parent 1e07…44b0 · tree size 48,211", 53), P["text"]),
               (fit("head", 13), P["dim"]), W2],
              [("    ", P["dim"]), (fit("signed arfd@studio key 6f2a…90c1 · co-signed forge key b81c…02ee after retaining 48,211", 86), P["dim"])]]
    s.rich("chain-lines", "chain", lines, reveal=(300000, 1300))

    s.panel("verify", "top", title="VERIFIED 14:32:11 · on this machine, offline", hue=P["good"], padding=(2, 1, 1, 0))
    s.box("verify-col", "verify", "column", items=[rows(1), rows(1), rows(1), GROW])
    # the pass itself is motion: a scanline over what is being checked, and the head's hash resolving
    s.add("text-effect", "verify-scan", "verify-col", text="re-hashing 6 originals · 9 signatures", foreground=P["good"],
          layout={"wrap": "none"}, transition="scanline-type", transitionOptions={"durationUs": 900000}, startUs=700000, frameUs=16000,
          preferred={"columns": 0, "rows": 1}, hitTestable=False)
    s.add("text-effect", "verify-hash", "verify-col", text="head 9c41e07a51d0a2bc77e20c190be177a4", foreground=P["mint"],
          layout={"wrap": "none"}, transition="cipher-resolve", transitionOptions={"alphabet": "0123456789abcdef", "scrambleHz": 30, "durationUs": 1100000},
          startUs=1100000, frameUs=16000, preferred={"columns": 0, "rows": 1}, hitTestable=False)
    s.label("verify-gap", "verify-col", "")
    s.rich("verify-lines", "verify-col", [
        [(S1[0] + " ", S1[1]), ("signatures", P["text"]), ("      9 of 9, two keys", P["dim"])],
        [(S1[0] + " ", S1[1]), ("sequence", P["text"]), ("        no gap 47,902…48,211", P["dim"])],
        [(S1[0] + " ", S1[1]), ("lineage", P["text"]), ("         every parent present", P["dim"])],
        [(S1[0] + " ", S1[1]), ("original bytes", P["text"]), ("  6 of 6 re-hashed", P["dim"])],
        [(W2[0] + " ", W2[1]), ("witness", P["text"]), ("        forge holds the same", P["dim"])],
        [("   ", P["dim"]), ("               records, byte for byte", P["dim"])],
        [("", P["dim"])],
        [("DOES NOT PROVE", P["faint"])],
        [(GRADE["gap"][0] + " ", P["warn"]), ("the model's private reasoning:", P["text"])],
        [("  the provider sent a 1.9k summary and", P["dim"])],
        [("  a sealed block; both are held as sent", P["dim"])],
        [(GRADE["gap"][0] + " ", P["warn"]), ("writes through shared memory maps", P["text"])],
        [("  on studio (macOS observer limit)", P["dim"])],
        [(GRADE["gap"][0] + " ", P["warn"]), ("who owns append.rs.orig: no call", P["text"])],
        [("  claims it; the process tree does", P["dim"])],
        [("", P["dim"])],
        [("AGAINST WHOM", P["faint"])],
        [("  a third party: any change is detected", P["dim"])],
        [("  this host: forge would have to collude", P["dim"])],
        [("", P["dim"])],
        [("x", P["text"]), (" export 1 bundle, 214 kB, verifiable", P["faint"])],
        [("  without Leash or an account", P["faint"])],
    ], reveal=(2300000, 2000))

    s.panel("ledger", "main", title="LEDGER · newest first · arfd@studio · head 48,211", padding=(2, 0, 1, 0), title_ink=P["text"])
    w = [9, 10, 12, 14, 52, 18, 12]
    tail = [("48,211", "14:32:11", "rook", "wire", "x_000812 opus-5.5 3.1k→412", "9a02…1c7e", "witnessed"),
            ("48,210", "14:32:11", "marlowe", "msg", "brief → operator", "44e1…b20f", "witnessed"),
            ("48,209", "14:32:05", "vesper", "hold", "git.no-force-push → HOLD", "c3d9…7a11", "witnessed"),
            ("48,208", "14:31:07", "vesper", "edit", "witness.rs v17 → v18", "0f6b…e2d4", "witnessed"),
            ("48,207", "14:31:07", "rook", "edit", "append.rs v41 → v42", "9c41…e07a", "witnessed"),
            ("48,206", "14:31:06", "rook", "hold", "fs.inside-workspace → PASS", "71aa…03bd", "witnessed"),
            ("48,205", "14:31:06", "rook", "wire", "x_000805 response", "a09e…77f1", "witnessed")]
    body = []
    for seq, at, who, kind, what, sha, grade in tail:
        agent = A[who]
        ground = P["sel_bg"] if seq == "48,207" else None
        body.append([(MARK["record"] + seq, P["bright"] if ground else P["text"], ground), (at, P["dim"], ground),
                     (agent["sigil"] + " " + who, agent["hue"], ground), (MARK[kind] + " " + kind, P["text"], ground), (what, P["text"], ground),
                     ("sha " + sha, P["dim"], ground), (GRADE[grade][0] + " " + grade, GRADE[grade][1], ground)])
    s.table("ledger-rows", "ledger", ["SEQ", "AT", "WHO", "KIND", "WHAT", "LEAF", "SURE"], body, w, reveal=(900000, 1200))
    return s
