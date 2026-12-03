# Leash data model

Part of the [specification](SPEC.md). This document defines the objects, how they refer to
each other, how they are stored, and how the stream of captured bytes becomes the graph the
screens show. Names here are the names in `leash-model`.

## 1. Two layers

```
  captured bytes ──▶ RECORDS ──(projection, rebuildable)──▶ ENTITIES and EDGES ──▶ views
        │                │
        └── custody ◀────┘   every record names its original bytes by SHA-256
```

- **Records** are primary and immutable. They are the only thing a producer writes.
- **Entities** (a session, a tool call, a file version) and **edges** between them are
  derived from records by projection. They carry the ids of the records they rest on.
- A screen queries entities and edges. A lens, a trace or a proof walks back to records and
  from there to bytes.

Losing every entity table loses nothing (INV-03). Losing a record loses a fact; losing
custody bytes downgrades records to *observed* and is reported (INV-01).

## 2. Identifiers

Ids are stable, typed by prefix, and safe to show. A content-derived id is the SHA-256 of
the canonical bytes; an assigned id is a ULID, so ids sort by creation time.

| Prefix | Entity | Derived from |
| --- | --- | --- |
| `rc_` | record | SHA-256 of the canonical record |
| `bl_` | blob (original bytes) | SHA-256 of the bytes |
| `ho_` | host | assigned at enrolment |
| `ws_` | workspace | host + canonical path |
| `rp_` | repository | first root commit, else path |
| `pk_` | pack | assigned |
| `pl_` | player | assigned; carries its public key |
| `ag_` | agent | assigned |
| `se_` | session | harness + harness's own session id + host |
| `tn_` | turn | session + ordinal |
| `ev_` | event | the record it projects |
| `tc_` | tool call | session + harness call id |
| `xw_` | wire exchange | interposer sequence |
| `fi_` | file | workspace + path lineage (survives renames) |
| `fv_` | file version | file + content hash + ordinal |
| `fx_` | file effect | the observation record(s) it joins |
| `px_` | process | host + pid + start time |
| `cn_` | connection | process + remote address + start |
| `cm_` | commit | Git object id |
| `rl_` | rule | rule pack + name |
| `dc_` | decision | the evaluation record |
| `hd_` | hold | the decision that opened it |
| `ms_` | message | assigned |
| `cl_` | claim | assigned |
| `me_` | memory item | assigned |
| `cp_` | context pack | assigned |
| `ce_` | cell | assigned at launch |
| `ls_` | lease | vault handle |

## 3. The record

```rust
pub struct Record {
    pub id: RecordId,                 // rc_ + sha256(canonical form)
    pub kind: Kind,                   // see section 4
    pub plane: Plane,                 // Intent | Mind | Hands | World | Proof
    pub at: Timestamp,                // when it happened, by the producer's clock
    pub seen: Timestamp,              // when the producer recorded it
    pub host: HostId,
    pub producer: Producer,           // which surface, which identity (key id)
    pub subject: Subject,             // session / agent / player / pack this is about
    pub refs: Vec<Ref>,               // typed edges to records and entities
    pub body: serde_json::Value,      // small, normalized, kind-specific fields
    pub raw: Option<Custody>,         // original bytes: blob id, offset, length, hash of the slice
    pub source: Option<SourcePointer>,// file, inode, byte offset in the harness's own store
    pub grade: Grade,                 // Observed | Held | Signed | Witnessed | Gap | Failed
    pub receipt: Option<Receipt>,     // ledger sequence, leaf, signatures, when signed
}
pub enum RefKind { CausedBy, PartOf, EffectOf, About, Supersedes, Corroborates, Answers, Witnesses }
```

**What the id covers.** The id is the SHA-256 of the record's canonical form: one line of JSON
with keys sorted by their UTF-8 bytes, no white space, and each number in plain decimal with the
fewest digits that read back as the same number. (PostgreSQL's `jsonb` re-spells numbers in those
ways, and an id must survive that.) A decimal of 2^53 or more is refused, because it may have been rounded
when it was read. Below that a fraction is kept as the nearest double, in the body and so in the id;
its further digits are in the original bytes. An amount that must be exact is a whole number of small
units, or text. `Draft::canonical_form` in `leash-model` is the definition.

| Covered | Not covered, because it can differ between two captures of one thing |
| --- | --- |
| `kind`, `plane`, `at`, `host`, `subject`, `body` | `seen` |
| the producer's surface | the producer's key |
| `refs`, as a set | `grade` and `receipt` |
| the hash of the raw slice alone | the blob that slice was captured in, which grows with a transcript |
| the byte offset in the source | the source's path and inode, which change when a harness moves or rewrites a transcript |

So importing a source again gives the same ids (INV-04), and signing a record does not change its
id (INV-02). When a record arrives whose id is already stored, the stored one stays exactly as it
is. `grade` is the grade at capture. The grade a screen shows is derived from it and from the later
records that refer to it: a receipt, a witness, a failed verification.

Rules.

- `body` never holds U+0000, which `jsonb` cannot store. A producer keeps the original in custody
  and a cleaned form in `body`.
- `body` never holds anything that is not also in `raw`, except values a producer computed
  (a duration, a token count). A projection may be rebuilt from `raw` alone when the
  projection version changes.
- `at` is never rewritten. Clock disagreement between hosts is recorded as an offset on the
  host, and ordering across hosts uses `(at + offset, host, sequence)`.
- A record about a secret holds the secret only in custody, flagged so; `body` carries its
  length and hash.

## 4. Kinds and planes

| Plane | Kind | Mark | Body carries |
| --- | --- | --- | --- |
| INTENT | `mandate` | `»` | the three lists, budget, signer |
| INTENT | `delegation` | `»` | from, to, task |
| INTENT | `prompt` | `❯` | text, author (operator, chief, another agent), delivery mode |
| INTENT | `message` | `»` | room or addressee, text, in-reply-to |
| INTENT | `launch` | `❯` | the launch spec |
| MIND | `exchange.request` | `⇄` | route, model, token count, harness protocol |
| MIND | `exchange.response` | `⇄` | token counts, stop reason, chunk count |
| MIND | `exchange.rewrite` | `⇄` | span, reason, rule; refs original and forwarded |
| MIND | `thinking` | `∴` | text or sealed-block size and hash |
| MIND | `prose` | `¶` | text |
| MIND | `plan` | `≡` | steps and states |
| MIND | `usage` | `Σ` | tokens in, out, cache; cost and its kind (reported, estimated) |
| HANDS | `tool.call` | `ƒ` | tool, input summary, call id |
| HANDS | `tool.result` | `↳` | status, duration, size |
| HANDS | `shell` | `$` | argv, cwd; refs the process |
| HANDS | `permission.request` | `⚑` | what the harness asked |
| WORLD | `fs.observation` | `±` | op, path, inode identity, pre and post hash, pid, source (tool patch, harness backup, observer, audit, scan) |
| WORLD | `process` | `⚙` | pid, parent, exe, argv hash, start, exit |
| WORLD | `net` | `⌁` | process, address, direction, how seen |
| WORLD | `git` | `⎇` | ref, object, kind (commit, checkpoint, push) |
| WORLD | `terminal` | — | PTY segment, direction, timing |
| PROOF | `decision` | `⚑` | rule, disposition, evaluator, matched text |
| PROOF | `hold.opened`, `hold.answered` | `⚑` | choices, answer, signer, votes |
| PROOF | `breaker` | — | type, from, to, value, limit |
| PROOF | `receipt` | `§` | sequence, leaf, signer key ids |
| PROOF | `witness` | `§` | head, witness key id |
| PROOF | `verification` | `§` | what was checked, result |
| PROOF | `gap` | `?` | what is missing, why, who would have captured it |
| any | `claim`, `con`, `presence`, `vote`, `comment` | — | the table |
| any | `memory.item`, `memory.promotion`, `memory.decay`, `context.pack`, `relay` | `⊛` | memory |
| any | `life` | — | session started, ended, waiting, resumed |

## 5. Entities and their edges

```
 Pack ──has──▶ Player (operator | reviewer | guest | Agent)
 Pack ──has──▶ RulePack, Memory, Room
 Agent ──runs──▶ Session ──on──▶ Host, Workspace, Cell
 Session ──has──▶ Turn ──has──▶ Event
 Turn ──started by──▶ Prompt ◀──from── Player
 Turn ──made──▶ Exchange ──carried──▶ ToolCall (as it streamed)
 ToolCall ──ran──▶ Process ──opened──▶ Connection
 ToolCall ──caused──▶ FileEffect ──on──▶ File ──has──▶ FileVersion ──bytes──▶ Blob
 FileVersion ──before / after──▶ FileVersion
 FileVersion ──in──▶ Commit ──on──▶ Branch ──of──▶ Repository
 ToolCall ◀──judged by── Decision ──of──▶ Rule
 Decision ──opened──▶ Hold ──answered by──▶ Player
 anything ──recorded as──▶ Record ──receipt──▶ ledger sequence ──witnessed by──▶ Host
 anything ◀──about── Message, Comment, Claim, MemoryItem
 Session ──relayed to──▶ Session (through a ContextPack)
```

Every arrow can be walked both ways. That is the meaning of "circular": there is no object
from which the rest cannot be reached.

## 6. File effects and attribution

The claim "this tool call changed these files" is the join the whole product turns on, and
it is rarely stated by any one source. The attribution engine builds it.

**Inputs**, each a `fs.observation` record with a source:

| Source | Knows | Strength |
| --- | --- | --- |
| Cell observer | path, inode, pre and post bytes, writing pid, kernel sequence | strong |
| Harness's own file history or backup | path, bytes before, the session | strong for that path |
| Patch inside a tool result | path, the diff, the call | strong for that path |
| OS audit (Endpoint Security, auditd) | path, pid, operation, time | medium (no bytes) |
| Watcher or vault scan | path, bytes after, a time window | weak |
| Git checkpoint diff | set of paths between two commits | weak, set-level |

**Steps.**

1. Group observations that describe the same change: same file identity and same post
   hash, or overlapping time with no intervening write.
2. Find the writer. If a pid is known, walk the process tree to the session's root
   process, then choose the tool call whose execution window contains the write. If no pid
   is known, match by path named in a tool input within the window. Otherwise attribute to
   the session with no call. If no session's process tree and no call can account for it,
   the effect is **unowned** and a `gap` record says so.
3. Emit one `FileEffect` with every contributing record as evidence, a confidence
   (*certain*, *likely*, *guess*) and the resulting `FileVersion`s.
4. Order versions per file by time, then by kernel sequence where known. A version with no
   bytes (audit only) exists with a `gap` for its content.

**Properties** tested as invariants: every observation ends in exactly one effect
(INV-07); in a cell the kernel sequence has no holes that are not gaps (INV-08); an
attribution never rises in confidence without new evidence.

A file's identity survives renames: `fi_` follows the inode within a cell and Git's rename
detection across commits; a new path with the old content hash after an unlink is offered
as the same file with confidence *likely*.

## 7. Storage

### 7.1 PostgreSQL (home)

```sql
create schema leash;

create table leash.record (
    id           text        primary key,  -- rc_…
    cursor       bigint      generated always as identity unique,  -- the order of commits
    kind         text        not null,
    plane        smallint    not null,     -- 0 intent … 4 proof
    at           timestamptz not null,
    seen         timestamptz not null,
    host         text        not null,
    surface      text        not null,     -- what the producer watches
    producer_key text,                     -- the key it signs with
    subject      jsonb       not null,     -- {pack, agent, session, player}
    refs         jsonb       not null,     -- [{kind, to}]
    body         jsonb       not null,
    raw          jsonb,                    -- {blob, offset, length, slice}; null when only observed
    source       jsonb,
    grade        smallint    not null,     -- at capture
    receipt      jsonb
);

create table leash.ref (                   -- every record's edges, to be walked from either end
    src text not null references leash.record, kind text not null, dst text not null,
    primary key (src, kind, dst)
);

-- projections: every table below is rebuildable, and carries projection_version
create table leash.session (...);   create table leash.turn (...);
create table leash.tool_call (...); create table leash.exchange (...);
create table leash.file (...);      create table leash.file_version (...);
create table leash.file_effect (...);
create table leash.process (...);   create table leash.connection (...);
create table leash.decision (...);  create table leash.hold (...);
create table leash.player (...);    create table leash.agent (...);    create table leash.pack (...);
create table leash.claim (...);     create table leash.message (...);
create table leash.memory_item (...); create table leash.context_pack (...);
create table leash.search_text (...); -- tsvector over prose, prompts, commands, paths
create table leash.embedding (...);   -- pgvector, model-scoped
```

Column lists for the projections are fixed in M0 by the store track and recorded here in
the same change. Two rules bind them: every row names the record ids it was derived from,
and nothing in a projection is not derivable.

The definition is `crates/leash-store/src/schema.sql`. Three rules hold there:

- The database refuses `UPDATE`, `DELETE` and `TRUNCATE` on records and their edges (INV-02).
- Appends take one lock until they commit, so cursors appear in commit order and a subscriber that
  has passed a cursor has missed nothing before it (INV-06).
- A record's id is worked out again when it is read. One that does not match is reported, not served.

`LISTEN/NOTIFY` on record insert drives the Live API's subscriptions on home.

### 7.2 Custody

The `leash-history` archive format: chunks of up to 4 MiB, compressed, stored once under
their SHA-256; a manifest lists a logical object's chunks, length and digest. SQLite
databases are captured as one consistent read. Restoring needs only the archive and the
`leash-history` binary. The legacy vault's content is imported by hash, not by copy, where
the chunks already exist.

An archive is a folder that only its owner can enter.

```text
objects/ab/ab12….zst      a chunk, under the SHA-256 of its own bytes
manifests/cd34….json      what a file was cut into, under the SHA-256 of this text
blobs/ef/ef56…            the manifest that holds the blob bl_ef56…
```

Bytes are checked each time they are read: the manifest, every chunk and the slice a record names. What
does not match is reported and not served (INV-01). `leash-store` has a test that restores an archive it
wrote with the `leash-history` program, run where that program is installed.

### 7.3 Edge spool

On a host that is not home: `spool/segment-<n>.jsonl` (records, append only, fsynced before
acknowledgement), `spool/cursor` (last segment and offset home has acknowledged), and a
local custody store. Segments are sealed at a size and named by the hash of their content;
home requests by hash, so a transfer can resume and can be verified.

## 8. Bringing the existing history in

Nothing is re-captured. Existing stores become records.

| Existing | Becomes | Note |
| --- | --- | --- |
| `leash_legacy.sessions` | `life` records and `session` rows | host, harness, id, parent, cwd, branch, model, tmux and ancestry evidence carried into `body` |
| `leash_legacy.events` kind `input` | `prompt` | |
| … `text` | `prose` | |
| … `thinking` | `thinking` | sealed blocks keep size and hash |
| … `tool`, `result` | `tool.call`, `tool.result` | joined by `tool_id` |
| … `edit` | `tool.call` + `fs.observation` (source: patch) | `patch` goes to custody |
| … `usage` | `usage` | cost kind kept |
| … `policy` | `permission.request` | |
| … `plan` | `plan` | |
| … `life` | `life` | |
| … `os` (the largest by far) | `process`, `net`, `fs.observation` (source: audit) | imported, shown on request as today |
| `leash_legacy.backups` | `fs.observation` (source: harness backup) + file versions | |
| `leash_legacy.work_*` | pack suggestions | inferred groups become proposed packs the operator can accept |
| `leash.manifests`, `artifacts`, `files` | custody manifests and blobs | already content-addressed |
| `leash.documents`, `records` | records, `raw` pointing at the artifact and ordinal | their `kind` maps to the table in section 4 per harness |
| `leash.embeddings` | `leash.embedding` | model-scoped, kept |
| `leash.published_sources` | provenance of imports, as `source` | |

The import runs on the operator's machine only; none of the imported history, and no
count or sample of it, enters the public repository ([PUBLIC](PUBLIC.md)).

Every imported record gets grade *held* when its bytes are in custody and *observed*
otherwise; none is *signed* (no receipt exists for them). The import is idempotent
(INV-04) and reconciles counts per host and harness against the legacy store before the M0
gate passes.

## 9. What each screen asks

| Screen | Query, in words |
| --- | --- |
| Pack | Agents of a pack with state; per agent, records in a time window bucketed by tick and kind; open holds |
| Agent | One session's records by plane, newest last, with cross-plane refs for the selected row |
| Lens | One tool call: its file effects with versions and evidence, its processes and connections, its causes (refs upward) and its receipt |
| File story | One file: versions newest first with author, call and grade; diff of any two adjacent versions; line ownership of the newest |
| Git | Commits and refs of a repository; per commit, the file versions it contains and the calls behind them; proposals with gates |
| Wire | Exchanges newest first; one exchange's original and forwarded bytes and their difference |
| Proof | The upward and downward closure of refs from one object, with grades; the ledger tail |
| Rules | A rule pack's rules with counts from decisions; breakers with live values; decisions newest first |
| Chief | Delegations from the chief with state; its decisions; its mandate; its messages |
| Memory | Items by level with strength and sources; context packs; relays |
| Table | Players with presence; claims; the con of each agent; the room's messages; open votes |
| Hosts | Hosts with daemon version, lag, capture coverage, ledger role; enrolled identities |
| Models | Harness descriptors, routes, aliases, pairing-test results |
| Strata | Records in a window as `(time, lane, plane)` points, and refs between them as threads |
| Search | Text and vector matches over any kind, grouped by kind |

Each is one `subscribe` on the Live API, so each stays current without being asked again.
