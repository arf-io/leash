"""The made-up world every mock screen draws.

One pack ("tidewatch") working one repository ("ledger-core") across three
hosts. Every name, hash, cost and path here is invented and shaped like the
record it stands for. No live Leash, ARF or provider data is read.
"""
from leashkit import identity, P

PACK = {"name": "tidewatch", "repo": "ledger-core", "branch": "milestone/m3-witness",
        "mandate": "Ship witness retention with a green end-to-end suite. Ask before force-pushes, "
                   "credential use and anything outside ledger-core."}

HOSTS = [
    {"id": "studio", "os": "macOS 27 · arm64", "role": "home", "leashd": "0.3.0", "arfd": "local · primary",
     "link": "unix socket", "lag": "0 ms", "state": "ok", "agents": 4, "capture": "ES audit · watcher · vault"},
    {"id": "forge", "os": "Debian 13 · x86-64", "role": "build", "leashd": "0.3.0", "arfd": "witness of studio",
     "link": "ssh · mTLS", "lag": "38 ms", "state": "ok", "agents": 2, "capture": "fanotify cell · auditd"},
    {"id": "harbor", "os": "Debian 13 · arm64", "role": "bench", "leashd": "0.2.9", "arfd": "none",
     "link": "ssh", "lag": "212 ms", "state": "behind", "agents": 1, "capture": "transcripts only"},
]

_AGENTS = [
    # name, role, harness, model, host, control, state, cell
    ("marlowe", "chief of staff", "claude", "opus-5.5", "studio", "owned", "listening", "host"),
    ("rook", "implementer", "claude", "opus-5.5", "studio", "owned", "working", "worktree"),
    ("vesper", "implementer", "codex", "gpt-6.2-sol", "forge", "wrapped", "held", "cell"),
    ("kepler", "reviewer", "agy", "gemini-4-neon", "studio", "wrapped", "working", "worktree"),
    ("juno", "tests", "claude", "sonnet-5.5", "studio", "owned", "waiting", "worktree"),
    ("moss", "docs", "codex", "gpt-6-luna", "forge", "owned", "idle", "cell"),
    ("wren", "bench", "opencode", "ollama/qwen3-coder", "harbor", "observed", "working", "host"),
]
AGENTS = []
for i, (name, role, harness, model, host, control, state, cellkind) in enumerate(_AGENTS):
    ident = identity(max(0, i - 1))
    AGENTS.append({"name": name, "role": role, "harness": harness, "model": model, "host": host,
                   "control": control, "state": state, "cell": cellkind, **ident})
# The chief of staff carries the bright neutral: it speaks for the operator, it is not one of the pack.
AGENTS[0].update(sigil="★", hue=P["bright"], dim=P["dim"], ground=P["raised"])
A = {a["name"]: a for a in AGENTS}

STATE_INK = {"working": P["mint"], "waiting": P["amber"], "held": P["rose"], "idle": P["dim"],
             "listening": P["bright"], "done": P["dim"]}

TOKENS = {"marlowe": "41k", "rook": "182k", "vesper": "96k", "kepler": "74k", "juno": "23k", "moss": "8k", "wren": "55k"}
COST = {"marlowe": 3.22, "rook": 14.90, "vesper": 9.44, "kepler": 6.02, "juno": 1.18, "moss": 0.31, "wren": 0.0}
SPARK = {
    "marlowe": [1, 1, 2, 1, 1, 3, 1, 1, 2, 1, 1, 2, 4, 1, 1, 2],
    "rook": [2, 4, 3, 6, 8, 5, 7, 9, 6, 8, 9, 7, 8, 9, 6, 8],
    "vesper": [3, 5, 7, 6, 8, 9, 7, 8, 6, 4, 2, 1, 0, 0, 0, 0],
    "kepler": [0, 1, 1, 3, 2, 4, 5, 3, 6, 5, 7, 6, 5, 7, 8, 6],
    "juno": [0, 0, 2, 5, 7, 6, 3, 1, 0, 0, 1, 4, 6, 2, 0, 0],
    "moss": [1, 2, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    "wren": [4, 4, 5, 4, 6, 5, 5, 6, 4, 5, 6, 5, 4, 6, 5, 5],
}

# The Score: one row per moment, one column per agent. (agent, kind, text, grade)
SCORE = [
    ("14:29:02", [("marlowe", "msg", "@rook witness retention first", "signed")]),
    ("14:29:10", [("rook", "prompt", "make the witness retain exact", "signed"), ("wren", "shell", "hyperfine ./bench/append", "observed")]),
    ("14:29:31", [("rook", "think", "retention must precede co-sign", "held"), ("kepler", "tool", "Read witness.rs", "signed")]),
    ("14:30:04", [("rook", "tool", "Read append.rs", "signed"), ("vesper", "shell", "cargo test -p ledger", "signed")]),
    ("14:30:19", [("vesper", "result", "41 passed · 2 failed", "signed"), ("juno", "edit", "append_e2e.rs +44", "signed")]),
    ("14:30:40", [("kepler", "prose", "retain() drops the proof on retry", "signed"), ("wren", "result", "p50 1.84 ms ±0.06", "observed")]),
    ("14:31:07", [("rook", "edit", "append.rs +18 −4", "signed"), ("vesper", "edit", "witness.rs +9 −2", "signed")]),
    ("14:31:33", [("rook", "shell", "cargo check", "signed"), ("juno", "shell", "cargo test append_e2e", "signed")]),
    ("14:31:52", [("rook", "edit", "append.rs +6 −1", "signed"), ("kepler", "msg", "@rook line 212 is the bug", "signed")]),
    ("14:32:05", [("vesper", "hold", "git push --force origin", "signed"), ("juno", "result", "1 failed: retains_on_retry", "signed")]),
    ("14:32:11", [("marlowe", "prose", "Hold is yours: force-push", "signed"), ("rook", "wire", "opus-5.5 3.1k→412", "signed")]),
]

# The selected tool call, used by the lens and the file biography.
CALL = {
    "id": "tc_7f3a91", "agent": "rook", "tool": "Edit", "at": "14:31:07", "ms": 412,
    "path": "crates/ledger/src/append.rs", "summary": "+18 −4", "seq": 48207,
    "turn": "t_0412", "prompt": "make the witness retain exact records before it co-signs the head",
    "exchange": "x_000812", "model": "opus-5.5", "tin": 3104, "tout": 412,
    "files": [
        ("crates/ledger/src/append.rs", "modify", "+18 −4", "v41 → v42", "tool · fs · signed"),
        ("crates/ledger/src/append.rs.orig", "create+unlink", "0 → 6.1k → gone", "v1 · deleted", "fs only"),
        ("target/debug/.fingerprint/ledger-…/dep", "modify", "rebuilt", "v880 → v881", "fs only · ignored"),
    ],
    "procs": [("rustfmt", "--edition 2024 append.rs", "0"), ("git", "status --porcelain", "0")],
}

FILE_HISTORY = [
    # version, when, agent, how, delta, note, grade
    ("v44", "14:38", "kepler", "Edit", "+2 −2", "review fix: off-by-one in retained range", "signed"),
    ("v43", "14:31", "rook", "Edit", "+6 −1", "retry keeps the proof", "signed"),
    ("v42", "14:31", "rook", "Edit", "+18 −4", "retain before co-sign", "signed"),
    ("v41", "13:02", "vesper", "apply_patch", "+31 −12", "mirror handshake", "signed"),
    ("v40", "11:47", "rook", "Write", "+212", "new: append path", "signed"),
    ("v39", "yest.", "operator", "editor", "+3 −3", "hand edit outside any agent", "held"),
    ("v38", "yest.", "juno", "sed -i", "+1 −1", "seen by fs observer, no tool call", "gap"),
]

DIFF_PREV = [
    ("@@ -204,11 +204,25 @@ impl Appender {", "hunk"),
    ("     pub fn commit(&mut self, batch: Batch) -> Result<Receipt> {", "ctx"),
    ("         let leaf = self.tree.append(&batch)?;", "ctx"),
    ("-        let head = self.sign_head(leaf)?;", "del"),
    ("-        self.witness.cosign(&head)?;", "del"),
    ("+        // A witness must hold the exact committed records before it", "add"),
    ("+        // co-signs the head they produce.", "add"),
    ("+        let retained = self.witness.retain(&batch.records, leaf)?;", "add"),
    ("+        if retained.through != leaf.index {", "add"),
    ("+            return Err(Error::WitnessBehind { want: leaf.index,", "add"),
    ("+                                             have: retained.through });", "add"),
    ("+        }", "add"),
    ("+        let head = self.sign_head(leaf)?;", "add"),
    ("+        self.witness.cosign(&head, &retained.proof)?;", "add"),
    ("         Ok(Receipt::new(leaf, head))", "ctx"),
    ("     }", "ctx"),
]
DIFF_NEXT = [
    ("@@ -209,7 +209,12 @@ impl Appender {", "hunk"),
    ("         let retained = self.witness.retain(&batch.records, leaf)?;", "ctx"),
    ("-        if retained.through != leaf.index {", "del"),
    ("+        if retained.through < leaf.index {", "add"),
    ("+            // retry once: the mirror may still be flushing", "add"),
    ("+            let again = self.witness.retain(&batch.records, leaf)?;", "add"),
    ("+            if again.through < leaf.index {", "add"),
    ("             return Err(Error::WitnessBehind { want: leaf.index,", "ctx"),
    ("-                                             have: retained.through });", "del"),
    ("+                                             have: again.through });", "add"),
    ("+            }", "add"),
    ("         }", "ctx"),
]

HOLD = {
    "id": "hold_0193", "agent": "vesper", "at": "14:32:05", "expires": 284,
    "action": "git push --force origin feat/witness-mirror",
    "rule": "git.no-force-push", "pack": "tidewatch/base v7", "disposition": "HOLD",
    "why": "Rewrites 3 commits on a branch kepler has checked out. 1 of them is juno's.",
    "scope": ["remote origin (git.example.net)", "branch feat/witness-mirror", "3 commits replaced · 2 authors"],
}

RULES = [
    # id, when, disposition, hits 24h, last
    ("git.no-force-push", "shell matches `git push --force*`", "HOLD", 1, "14:32"),
    ("fs.outside-workspace", "write outside the cell's workspace", "BLOCK", 0, "—"),
    ("net.first-contact", "first connection to a new host", "ASK", 3, "13:51"),
    ("secrets.read", "open of a credential path", "HOLD", 0, "—"),
    ("wire.reasoning-retain", "provider reasoning present on the wire", "PASS", 412, "14:32"),
    ("budget.session-tokens", "session over 250k tokens", "WARN", 1, "14:20"),
    ("deps.new-crate", "Cargo.toml gains a dependency", "DEFER", 2, "12:07"),
    ("review.round-robin", "merge without a second model's review", "BLOCK", 0, "—"),
]
BREAKERS = [
    # type, state, value, limit, fed
    ("TokenBudget", "closed", 479, 1200, "k tok today"),
    ("RepeatedFailure", "half-open", 2, 3, "same test failing"),
    ("Stall", "closed", 41, 600, "s since last event"),
    ("ScopeViolation", "closed", 0, 1, "writes out of scope"),
    ("FileConflict", "open", 1, 1, "append.rs: rook + kepler"),
    ("HealthDegradation", "closed", 0, 2, "hosts behind"),
]

WIRE = [
    # seq, at, agent, route, model, in, out, ms, verdict, note
    ("x_000812", "14:32:11", "rook", "anthropic", "opus-5.5", "3.1k", "412", 1840, "permit", ""),
    ("x_000811", "14:32:02", "vesper", "openai", "gpt-6.2-sol", "8.4k", "96", 911, "hold", "tool_use git push --force"),
    ("x_000810", "14:31:58", "kepler", "gemini", "gemini-4-neon", "5.2k", "288", 1320, "permit", ""),
    ("x_000809", "14:31:49", "wren", "local", "qwen3-coder", "2.0k", "640", 5210, "permit", "translated messages→chat"),
    ("x_000808", "14:31:40", "juno", "anthropic", "sonnet-5.5", "1.7k", "203", 640, "rewrite", "redacted 1 secret-shaped string"),
    ("x_000807", "14:31:33", "rook", "anthropic", "opus-5.5", "2.9k", "118", 702, "permit", ""),
    ("x_000806", "14:31:21", "moss", "openai", "gpt-6-luna", "0.9k", "51", 388, "permit", ""),
    ("x_000805", "14:31:07", "rook", "anthropic", "opus-5.5", "2.8k", "377", 1502, "permit", ""),
    ("x_000804", "14:30:55", "vesper", "openai", "gpt-6.2-sol", "7.9k", "140", 1011, "permit", ""),
    ("x_000803", "14:30:40", "kepler", "gemini", "gemini-4-neon", "4.8k", "512", 2104, "permit", ""),
]

MEMORY = [
    # level, text, by, corroborated, strength
    ("wisdom", "A witness co-signs only what it retains; never the reverse.", "kepler, rook, vesper", 3, 96),
    ("knowledge", "append_e2e needs the mirror up; start it with `just mirror`.", "juno, rook", 2, 81),
    ("knowledge", "Codex ignores OPENAI_BASE_URL under a ChatGPT login; wrap by provider config.", "vesper", 2, 77),
    ("information", "retain() returned through=leaf-1 on forge at 14:30 under load.", "vesper", 1, 52),
    ("information", "kepler prefers review notes as a numbered list with file:line.", "marlowe", 1, 44),
    ("data", "bench p50 1.84 ms ±0.06 on harbor (qwen run 3).", "wren", 0, 18),
]

MODELS = [
    # harness, wrap mode, model, backend, translation, status
    ("claude", "base URL + managed key", "opus-5.5", "anthropic", "native messages", "proven"),
    ("claude", "base URL + managed key", "gpt-6.2-sol", "openai", "messages → responses", "request only"),
    ("codex", "provider config args", "gpt-6.2-sol", "openai", "native responses", "proven"),
    ("codex", "provider config args", "opus-5.5", "anthropic", "responses → messages", "designed"),
    ("agy", "forward proxy (CONNECT)", "gemini-4-neon", "gemini", "native", "proven"),
    ("opencode", "base URL", "ollama/qwen3-coder", "local", "chat completions", "proven"),
    ("gemini", "base URL", "gemini-4-neon", "gemini", "native", "built"),
]
