"""Run the installed reference reader on exactly one caller-supplied snapshot."""

import importlib.util
import json
from pathlib import Path
import sqlite3
import sys

reader, db_path = map(Path, sys.argv[1:])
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
    for field in ("tin", "tout", "tcr", "tcw"):
        if event.get(field):
            counts[field] = counts.get(field, 0) + event[field]


reference = module.Hermes("", module.Reader({}, count, 1 << 62), count, {})
with sqlite3.connect(db_path.resolve().as_uri() + "?mode=ro", uri=True) as conn:
    conn.row_factory = sqlite3.Row
    conn.execute("BEGIN")
    reference.read(conn, str(db_path), {})
print(json.dumps(totals))
