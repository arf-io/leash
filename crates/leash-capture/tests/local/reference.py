"""Run the installed reference reader on exactly one caller-supplied snapshot."""

import importlib.util
import json
from pathlib import Path
from decimal import Decimal, ROUND_HALF_UP
import sqlite3
import os
import tempfile
import sys

harness = sys.argv[1]
reader, source = map(Path, sys.argv[2:])
spec = importlib.util.spec_from_file_location("local_reference", reader)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
# Exercise the reference application's own UID deduplication before comparing
# projections. A streamed assistant response can repeat its usage on every block.
sys.path.insert(0, str(reader.resolve().parent.parent))
from fleet.store import Store

scratch = tempfile.TemporaryDirectory(dir=os.environ["LEASH_BUILD_ROOT"])
store = Store(str(Path(scratch.name) / "reference.sqlite"))


def count(event):
    if event["t"] == "error":
        raise RuntimeError("reference reader reported an error")
    if event["t"] == "event":
        store.add_event("fixture",event,"fixture")
    elif event["t"] == "session":
        store.add_session("fixture",event,"fixture")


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
elif harness == "claude":
    reference = module.Claude("", reader, count, {}, archive="snapshot")
    reference.seen = set()
    reference.transcript(str(source), {})
elif harness == "codex":
    reference = module.Codex("", reader, count, {}, archive="snapshot")
    reference.rollout(str(source), source.stat().st_mtime, {})
elif harness == "agy":
    reference = module.Agy("", reader, count, {}, archive="snapshot")
    native_root = source
    summaries = source / "conversation_summaries.db"
    if summaries.is_file():
        with sqlite3.connect(summaries.resolve().as_uri() + "?mode=ro", uri=True) as conn:
            # New clients omit the old full-text table. The original reader
            # supports a conversation-only root but assumes that every summary
            # index includes that table. Give it the original journals intact.
            if not conn.execute("SELECT 1 FROM sqlite_master WHERE name='conversations_fts_content'").fetchone():
                ids = {row[0] for row in conn.execute("SELECT conversation_id FROM conversation_summaries")}
                journals = source / "conversations"
                if ids - {file.stem for file in journals.glob("*.db")}:
                    raise ValueError("a summary has no corresponding native conversation")
                native_root = Path(scratch.name) / "agy"
                native_root.mkdir()
                (native_root / "conversations").symlink_to(journals.resolve(), target_is_directory=True)
                if (source / "history.jsonl").is_file():
                    (native_root / "history.jsonl").symlink_to((source / "history.jsonl").resolve())
    reference.read_root(str(native_root), 0, set(), {}, [])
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
totals = {r[0]: {"session": 1} for r in store.db.execute("SELECT id FROM sessions")}
for sid, kind, n in store.db.execute("SELECT session,kind,count(*) FROM events GROUP BY session,kind"):
    totals.setdefault(sid,{})[kind] = n
for sid, *values in store.db.execute("SELECT session, sum(tin), sum(tout), sum(tcr), sum(tcw) FROM events WHERE kind='usage' AND snapshot=0 GROUP BY session"):
    for field, value in zip(("tin","tout","tcr","tcw"),values):
        if value:
            totals[sid][field] = value
for sid, cost in store.db.execute("SELECT e.session,e.cost FROM events e JOIN (SELECT max(n) AS n FROM events WHERE kind='usage' AND snapshot=1 AND cost IS NOT NULL GROUP BY session) last ON last.n=e.n"):
    if cost:
        totals[sid]["cost_micros"] = int((Decimal(str(cost)) * 1_000_000).quantize(1,rounding=ROUND_HALF_UP))
store.db.close()
scratch.cleanup()
print(json.dumps(totals))
