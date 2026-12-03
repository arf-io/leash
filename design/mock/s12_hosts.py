"""12 · HOSTS: every machine the pack runs on, and the ledger that binds them.

One row per host: how Leash reaches it, what it can capture there, and which
arfd writes or witnesses its records. Below, the ledger topology (one primary
writer, any number of witnesses) and the identities enrolled to speak to it.
Adding a host, pointing at a remote arfd and enrolling a key all happen here.
"""
from leashkit import Scene, P, MARK, GRADE, rows, cols, GROW, fit
from chrome import frame
from world import HOSTS

OK, GAP = (GRADE["signed"][0], P["good"]), (GRADE["gap"][0], P["warn"])


def build():
    s = Scene("12-hosts", "Hosts and arfd")
    stage = frame(s, "pack", ["pack", "hosts"],
                  [("j/k", "host"), ("a", "add host"), ("e", "enrol a key"), ("w", "add witness"), ("u", "upgrade leashd"), ("d", "doctor"),
                   ("s", "sync now"), ("enter", "open")], composer=False)
    s.box("main", stage, "column", items=[rows(13), GROW])

    s.panel("hosts", "main", title="HOSTS · 3 · one leashd each", padding=(2, 0, 1, 0), title_ink=P["text"])
    lines = [[(fit(h, n), P["faint"]) for h, n in [("HOST", 10), ("SYSTEM", 20), ("REACHED BY", 14), ("LEASHD", 9), ("LAG", 8), ("AGENTS", 8),
                                                   ("WIRE", 6), ("TALK", 6), ("FILES", 24), ("OS", 12), ("LEDGER", 18)]]]
    cap = {"studio": [OK, OK, ("~ watcher + audit", P["amber"]), OK, ("primary", P["good"])],
           "forge": [OK, OK, (OK[0] + " cell, every write", P["good"]), OK, ("witness of studio", P["mint"])],
           "harbor": [GAP, OK, (GAP[0] + " not captured", P["warn"]), GAP, ("none · unsigned", P["warn"])]}
    for h in HOSTS:
        g = P["sel_bg"] if h["id"] == "forge" else None
        c = cap[h["id"]]
        lines.append([("▸" if g else " ", P["mint"], g), (fit(h["id"], 9), P["bright"] if g else P["text"], g), (fit(h["os"], 20), P["dim"], g),
                      (fit(h["link"], 14), P["text"], g), (fit(h["leashd"], 9), P["warn"] if h["state"] == "behind" else P["text"], g),
                      (fit(h["lag"], 8), P["warn"] if h["state"] == "behind" else P["dim"], g), (fit(str(h["agents"]), 8), P["text"], g),
                      (fit(c[0][0], 6), c[0][1], g), (fit(c[1][0], 6), c[1][1], g), (fit(c[2][0], 24), c[2][1], g), (fit(c[3][0], 12), c[3][1], g),
                      (fit(c[4][0], 18), c[4][1], g)])
        lines.append([(" ", P["dim"], g), (fit("", 9), P["dim"], g), (fit("role " + h["role"], 124), P["faint"], g)])
        lines.append([("", P["dim"])])
    lines.append([("~ ", P["amber"]), ("best effort: a file made and removed between two scans is missed.  ", P["faint"]),
                  (GAP[0] + " ", P["warn"]), ("harbor runs an older leashd with no interposer: transcripts only.  ", P["faint"]),
                  ("u", P["text"]), (" upgrade", P["faint"])])
    s.rich("hosts-rows", "hosts", lines, reveal=(300000, 900))

    s.box("low", "main", "row", gap=1, items=[GROW, cols(50)])
    s.panel("topo", "low", title="LEDGER · one writer, witnessed", padding=(2, 1, 1, 0), title_ink=P["text"])
    s.rich("topo-lines", "topo", [
        [("        ┌──────────────────────┐              ┌──────────────────────┐", P["faint"])],
        [("        │ ", P["faint"]), ("arfd@studio", P["bright"]), ("  PRIMARY", P["good"]), (" │", P["faint"]), ("  retain, then", P["dim"]),
         ("│ ", P["faint"]), ("arfd@forge", P["bright"]), ("  WITNESS", P["mint"]), ("  │", P["faint"])],
        [("        │ head ", P["faint"]), (MARK["record"] + "48,211", P["text"]), ("         │", P["faint"]), (" ═══════════▶ ", P["mint"]),
         ("│ holds ", P["faint"]), (MARK["record"] + "48,211", P["text"]), ("        │", P["faint"])],
        [("        │ key 6f2a…90c1        │", P["faint"]), ("  co-sign 38 ms", P["dim"]), ("│ key b81c…02ee        │", P["faint"])],
        [("        │ postgres · 1 writer  │              │ append-only files    │", P["faint"])],
        [("        └──────────▲───────────┘              └──────────────────────┘", P["faint"])],
        [("                   │ signed observations in, receipts out", P["dim"])],
        [("     ┌─────────────┼──────────────┬─────────────────┬────────────────┐", P["faint"])],
        [("  interposer    transcripts    fs observer      mcp proxy      operator keys", P["text"])],
        [("  studio forge  3 hosts        forge (cell)     studio         you · ines", P["dim"])],
        [("", P["dim"])],
        [("a producer signs what it saw; arfd alone assigns the sequence and signs the record.", P["faint"])],
        [("a host with no arfd still records: its history stays ", P["faint"]), ("held", P["text"]), (", not ", P["faint"]), ("signed", P["good"]),
         (", until one adopts it.", P["faint"])],
        [("", P["dim"])],
        [("w", P["text"]), (" add a witness    ", P["faint"]), ("r", P["text"]), (" point this pack at a remote arfd    ", P["faint"]),
         ("b", P["text"]), (" export a bundle", P["faint"])],
    ], reveal=(700000, 1200))

    s.box("side", "low", "column", items=[rows(16), GROW])
    s.panel("enrol", "side", title="ENROLLED · who may speak to arfd@studio", padding=(1, 1, 1, 0), title_ink=P["text"])
    w = [22, 11, 12]
    s.table("enrol-rows", "enrol", ["IDENTITY", "KEY", "LAST RECORD"], [
        [("◇ you · operator", P["bright"]), ("9f2c…41aa", P["dim"]), (OK[0] + " 14:29", P["good"])],
        [("◇ ines · operator", P["text"]), ("e17b…5c02", P["dim"]), (OK[0] + " 14:32", P["good"])],
        [("leashd@studio", P["text"]), ("30aa…91fe", P["dim"]), (OK[0] + " 14:32", P["good"])],
        [("leashd@forge", P["text"]), ("c9d4…7b13", P["dim"]), (OK[0] + " 14:32", P["good"])],
        [("interposer@studio", P["text"]), ("5e02…aa90", P["dim"]), (OK[0] + " 14:32", P["good"])],
        [("interposer@forge", P["text"]), ("77c1…0d4e", P["dim"]), (OK[0] + " 14:32", P["good"])],
        [("fs-observer@forge", P["text"]), ("1b6e…f2a8", P["dim"]), (OK[0] + " 14:31", P["good"])],
        [("mcp-proxy@studio", P["text"]), ("84f0…3c66", P["dim"]), (OK[0] + " 13:51", P["good"])],
        None,
        [("leashd@harbor", P["warn"]), ("—", P["dim"]), (GAP[0] + " none", P["warn"])],
    ], w, reveal=(1100000, 1200))

    s.panel("add", "side", title="ADD A HOST", hue=P["mint"], padding=(2, 1, 1, 0))
    s.rich("add-lines", "add", [
        [("1 ", P["mint"]), ("name it, give its ssh alias", P["text"])],
        [("2 ", P["mint"]), ("Leash looks before it installs:", P["text"])],
        [("  ", P["dim"]), ("os, harnesses, kernel file-capture", P["dim"])],
        [("3 ", P["mint"]), ("choose how much to capture", P["text"])],
        [("  ", P["dim"]), ("transcripts · + wire · + cell", P["dim"])],
        [("4 ", P["mint"]), ("enrol its key, or stay unsigned", P["text"])],
        [("", P["dim"])],
        [("nothing is installed until step 3;", P["faint"])],
        [("each step prints what it runs and", P["faint"])],
        [("how to undo it.", P["faint"])],
    ])
    return s
