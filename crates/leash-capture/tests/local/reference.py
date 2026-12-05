"""Run the installed reference reader on exactly one caller-supplied snapshot."""

import importlib.util
import json
from pathlib import Path
from decimal import Decimal, ROUND_HALF_UP
import sqlite3
import sys

harness = sys.argv[1]
reader, source = map(Path, sys.argv[2:])
spec = importlib.util.spec_from_file_location("local_reference", reader)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
totals = {}


def count(event):
    if event["t"] == "error":
        raise RuntimeError("reference reader reported an error")
    if event["t"] not in {"session", "event"}:
        return
    key = event["id"] if event["t"] == "session" else event["session"]
    counts = totals.setdefault(key, {})
    if event["t"] == "session":
        counts["session"] = counts.get("session", 0) + 1
        return
    kind = event["kind"]
    counts[kind] = counts.get(kind, 0) + 1
    if event.get("cost"):
        billed = int((Decimal(str(event["cost"])) * 1_000_000).quantize(1, rounding=ROUND_HALF_UP))
        counts["cost_micros"] = billed if event.get("snapshot") else counts.get("cost_micros", 0) + billed
    for field in ("tin", "tout", "tcr", "tcw"):
        if event.get(field):
            counts[field] = counts.get(field, 0) + event[field]


reader = module.Reader({}, count, 1 << 62)
if harness in {"hermes", "opencode"}:
    reference = module.ADAPTERS[harness]("", reader, count, {})
    with sqlite3.connect(source.resolve().as_uri() + "?mode=ro", uri=True) as conn:
        conn.row_factory = sqlite3.Row
        conn.execute("BEGIN")
        if harness == "hermes":
            reference.read(conn, str(source), {})
        else:
            reference.read(conn, str(source))
elif harness == "agy":
    reference = module.Agy("", reader, count, {}, archive="snapshot")
    reference.read_root(str(source), 0, set(), {}, [])
elif harness == "aider":
    reference = module.Aider("", reader, count, {}, archive="snapshot")
    reference.history(str(source), {})
elif harness == "gemini":
    reference = module.Gemini("", reader, count, {}, archive="snapshot")
    reference.sent = set()
    session = reference.chat(str(source))
    if session:
        count(session)
elif harness == "cline":
    reference = module.Cline("", reader, count, {}, archive="snapshot")
    reference.conversation(str(source), str(source.with_suffix(".messages.json")))
elif harness == "fx":
    reference = module.Fx("", reader, count, {}, archive="snapshot")
    reference.root = lambda: str(source)
    reference.run(0)
else:
    raise ValueError("unsupported comparison")
print(json.dumps(totals))
