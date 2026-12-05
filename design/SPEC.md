# Leash: experience and architecture specification

Status: **draft 1, 2026-12-03**, written by the experience architect for the operator's review.
It is the authority for what Leash is to become. Where it and the current code disagree, the
code is the past and this is the plan. Where it and a later, operator-approved revision
disagree, the later revision wins and this file is updated in the same change.

Companions: [data model](DATA-MODEL.md) · [screens](SCREENS.md) · [flows](FLOWS.md) ·
[milestones](MILESTONES.md) · [triad protocol](TRIAD.md) ·
[Nocturne contributions](NOCTURNE-CONTRIBUTIONS.md) · [mock screens](mock/README.md)

---

## 1. What Leash is

Leash is the place an operator stands to run agents. Any agent, on any harness, with any
model, on any host: seen, searched, steered and held to account from one surface.

It does four things that today need four tools, and it does them over one body of records.

1. **It keeps everything.** Every prompt, reply, thought the provider exposes, tool call,
   result, byte on the wire, file written, process started and decision made, held byte for
   byte and never pruned.
2. **It connects everything.** A tool call knows the files it changed. A file knows every
   version it ever had and who made each. A version knows the prompt that caused it and the
   ledger record that vouches for it. Any object leads to every related object.
3. **It puts the operator in control.** Launch, message, interrupt, hold, approve, reassign
   and hand over, for one agent or a pack of them, directly or through a chief of staff that
   works on a written mandate.
4. **It says how sure it is.** Every statement Leash makes carries a grade, from "read in a
   transcript" to "signed into a ledger and co-signed by an independent witness", and every
   known gap is shown as a gap.

It is not another agent wrapper. A wrapper owns the agents it starts. Leash holds the leash
on agents it started, agents it only wrapped and agents it merely found running, and says
plainly which is which.

### 1.1 What exists today

The repository holds a working first attempt, described accurately in the
[README](../README.md): a C front end on Nocturne SDK 2, a Rust runtime, a Python collector
for nine harnesses, a byte-for-byte vault, an OS audit recorder, work groups, dashboards and
the `leash-history` archive with its PostgreSQL catalogue. An operator who has run agents for a year has millions of records across several hosts
and harnesses. That
history is the first data the new Leash must show, whole.

What the first attempt lacks is the subject of this document: one model under every view,
control beyond typing into a terminal, the interposer and ledger from ARF, rules, more than
one player, and an experience designed as a whole.

### 1.2 What is reused

The hard parts exist and are proven in the ARF codebase and its predecessors. Leash reuses
them as code, not as inspiration. Section 9 maps each donor to its place here, with the
revision to take it from. The operator's private ARF source collection includes a concept atlas that records which
revision of each concept is strongest and why; implementers read the relevant report
before porting. Its location and the exact revisions are in the private donor pins, which
are not part of the public repository ([PUBLIC](PUBLIC.md)).

---

## 2. Principles

Each principle is a decision. A change that breaks one needs the operator's approval and a
revision of this file.

**P1. One graph.** Everything Leash knows is a record, and records point at each other.
Every screen is a view of that one graph. Anything shown can be selected; anything selected
offers the same four verbs (5.2).

**P2. Nothing is cut.** Original bytes are held under their SHA-256. Everything the screens
show is derived from them and can be rebuilt from them.

**P3. Say how sure, and say what is missing.** Every assertion carries an evidence grade
(4.7). An absence Leash knows about is recorded and shown as a gap. Leash never shows a
weaker thing as a stronger one: it refuses, or it downgrades in plain sight.

**P4. Hue is who, shape is what, finish is how sure, motion is unsettled.** Four visual
channels, each with exactly one meaning, the same on every screen (5.4).

**P5. Observed, wrapped, owned.** Leash controls an agent as far as its harness allows and
no further, and names the grade (4.5).

**P6. People and agents are both players.** They sit at one table, see the same records and
have the same kinds of rights, differing only in their seat (4.9).

**P7. Reactive throughout.** The interface is a function of subscribed state and of the
window's size. Nothing polls, nothing is positioned by hand, and every screen works from
80 × 25 upward (5.6).

**P8. Screens are documents.** A screen is a Nocturne scene document bound to data by a
map, editable in the Nocturne Studio and tested by its frames (5.9).

**P9. Rust, and upstream.** Leash is one Rust workspace. Capability that Nocturne lacks is
added to Nocturne, in C, and contributed back, never drawn around by hand.

**P11. Built in public, with nothing private in it.** Every commit is public as it is made.
No secret, no path or host of the operator's, and no personal detail enters the repository,
its history, its change requests or its CI logs; a check enforces it before a commit
exists and again in CI ([PUBLIC](PUBLIC.md)). The one personal detail that is public on
purpose is the operator's commit identity: the operator answers for the work and is its
only contributor.

**P10. Tests are the foundation.** CI exists before features. Every invariant in section 7
has a test that fails when it is broken, and every bug gets a regression test before its fix.

---

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| **Operator** | A person with authority over a pack. There can be several. |
| **Agent** | A persistent worker identity: a name, a sigil, a hue, a role, a harness and a model. It outlives any one session. |
| **Session** | One run of a harness: one transcript, one process tree. An agent has many, in sequence (relays) or in parallel. |
| **Pack** | Agents working toward one goal, with their operators, rules, memory and room. |
| **Player** | Anyone at a pack's table: an operator, a reviewer, a guest or an agent. |
| **Seat** | What a player may do: operator, reviewer, guest, or an agent's role. |
| **Harness** | The program that runs a model as an agent: Claude Code, Codex, Antigravity, Gemini CLI, OpenCode, Cline, Aider and others. |
| **Control grade** | *Owned* (Leash drives it through a protocol), *wrapped* (Leash holds its terminal and its wire), *observed* (Leash reads what it leaves behind). |
| **Wrap mode** | How the interposer gets between a harness and its provider: base URL, provider configuration, or a forward proxy. |
| **Record** | One captured or decided thing, with its original bytes, its references and its grade. The only primary data. |
| **Evidence grade** | *Observed*, *held*, *signed*, *witnessed*; or *gap*, *failed*. |
| **Plane** | One of five levels of distance from intent: INTENT, MIND, HANDS, WORLD, PROOF. Every record sits on one. |
| **Feed** | A filtered, ordered view of records with its own verbs. An agent's firehose is shown only as feeds. |
| **Lens** | The sheet that shows everything one selected object did or is. |
| **Pivot** | Moving from an object to a related object, keeping the trail. |
| **Trace** | The causal chain through an object, from intent to proof. |
| **Rule** | A condition and a disposition, in a signed rule pack. |
| **Hold** | An action stopped at a rule, waiting on an operator's signed decision. |
| **Breaker** | A circuit breaker fed by live values: budget, repeated failure, stall, scope, file conflict, health. |
| **Mandate** | The signed statement of what the chief of staff may do, must ask and may never do. |
| **Con** | The exclusive right to speak to an agent through the composer. One player holds it at a time. |
| **Claim** | A player's recorded request that something be left alone for a while. |
| **Cell** | An execution environment with a boundary Leash can observe completely. |
| **Place** | A top-level screen: pack, agent, files, git, wire, proof, rules, chief, memory, strata. |

---

## 4. System architecture

### 4.1 Processes and crates

Leash is one Cargo workspace. Three programs run.

| Program | Runs | Does |
| --- | --- | --- |
| `leashd` | One per host, as the user | Supervises capture, writes records, serves the Live API, drives agents, asks arfd and the policy engine, keeps the table |
| `leash` | One per operator window | The Nocturne front end, and every command-line verb. It holds no state of its own beyond view state |
| `arfd` | Optional, where a ledger is wanted | The canonical ledger writer from ARF: verifies producers, assigns sequence, signs receipts, witnesses heads |

Helpers that `leashd` starts as children, each with its own signing identity so that a
record says who saw it: the interposer (`leash-wire`), the filesystem observer, the MCP
proxy, the per-agent PTY holder.

| Crate | Holds |
| --- | --- |
| `leash-model` | Types only: ids, records, kinds, grades, planes, the entity structs. No I/O |
| `leash-store` | PostgreSQL schema and migrations, the custody store, projections, queries |
| `leash-api` | The Live API: message types, framing, client and server halves |
| `leash-capture` | Producers: harness transcript readers, PTY, OS audit, git, the watcher |
| `leash-drivers` | One driver per harness, behind one trait |
| `leash-wire` | The interposer: routing, translation, capture, tool interception (from ARF) |
| `leash-proof` | Signing envelopes, the arfd client, receipt and bundle verification (from ARF) |
| `leash-policy` | Rule packs, evaluation, holds, breakers, authority (from ARF) |
| `leash-cells` | Worktrees, micro-VMs, Linux cells and the file observer (from ARF) |
| `leash-play` | Players, seats, presence, the con, claims, votes, the party line |
| `leash-memory` | Pack memory, context packs, relays |
| `leash-chief` | The chief of staff's tools and mandate enforcement |
| `leash-mcp` | The MCP server through which agents reach the table, memory and the party line |
| `leash-ui` | The front end: reactive store, binding engine, screens, input |
| `leash-cli` | The `leash` binary |
| `leashd` | The daemon binary |
| `leash-testkit` | Fixtures, the fake harness, the golden-frame harness, the sample world |

The first attempt (C, Python and Rust) stays in its private repository as a reference and
keeps running for the operator until the new Leash replaces each thing it does, proven
equal (M1 for the front end and readers). None of it is copied into the public repository:
what it does is rebuilt here, and its fixtures are replaced by synthetic ones
([PUBLIC](PUBLIC.md)).

### 4.2 Capture: what is recorded, and how

A producer watches one surface and submits records. No producer decides what a record
means; that is projection (4.3).

| Surface | Captures | Platforms | Best grade | Source |
| --- | --- | --- | --- | --- |
| Harness transcripts | Prompts, replies, exposed reasoning, tool calls, results, usage, the harness's own file backups | all | held | Existing nine readers, ported to Rust against their fixtures |
| Wire | Every request, response and stream chunk between a harness and its provider, before and after any change | all | witnessed | ARF `arf-proxy`, `arf-interposer` |
| Terminal | Every byte in and out of the agent's PTY, with timing | Unix | held | ARF `arf-pty`, output custody |
| Files, in a cell | Every create, write, rename, unlink and attribute change, with pre-image and post-image and the writing process | Linux cells | witnessed | ARF `arf-cell-fs-observer` |
| Files, on a host | Changes under watched roots by scan and notification; OS audit events for agent process trees | macOS, Linux | held | Existing watcher, vault and audit recorder |
| Processes and network | exec, exit, connect for agent process trees | macOS (Endpoint Security), Linux (audit) | held | Existing audit recorder |
| Tools over MCP | Every JSON-RPC message to and from a wrapped MCP server | all | witnessed | ARF `arf-mcp-proxy` |
| Git | Commits, refs, worktree state at checkpoints | all | signed | ARF `arf-worktree`, existing Git yard |
| Harness hooks | Tool-use and permission events at the harness's own hook points | harnesses with hooks | signed | ARF hook adapters |
| Decisions | Policy evaluations, holds, operator answers, chief-of-staff actions | all | witnessed | ARF policy and operator control |
| The table | Messages, claims, the con, votes, presence changes | all | signed | new |

Two rules hold for every producer.

- **Block on failure where the operator asked for proof.** In a pack whose rules require
  signed capture, an exchange or a tool result is released to the agent only after its
  record is durably spooled (ARF's behaviour). Elsewhere capture never blocks the agent.
- **Account for what was not captured.** A producer that cannot see something it is
  responsible for (a file it could not read, a platform limit, a refused object) writes a
  gap record naming it.

"100% lossless file capture" therefore has a precise meaning in Leash: **inside a cell,
every mutation is either held with its bytes or listed as a named gap, and the count of
both is checked against the kernel's event sequence.** Outside a cell Leash reports its
coverage honestly as best effort. Section 8 lists the known limits.

### 4.3 Records, custody and the store

A **record** is `(id, kind, plane, at, host, producer, subject…, refs[], body, raw, grade)`.
`raw` names the original bytes in the custody store; `body` holds the small normalized
fields; `refs` are typed edges to other records and entities. The full shape is in the
[data model](DATA-MODEL.md).

The **custody store** is content-addressed: files cut into chunks, each compressed and
stored once under its SHA-256, described by manifests. It is the format `leash-history`
already writes and can restore without Leash, extended to be the one home for everything
the legacy vault, file backups and wire capture hold.

The **home store** is PostgreSQL with pgvector, on the operator's home host. It holds the
record table and the projections: sessions, turns, tool calls, file effects, file versions,
exchanges, decisions, memory, the table. Projections are derived. Dropping them and
replaying the records must reproduce them exactly (INV-03).

A host that is not home keeps an **edge spool**: append-only segment files and its own
custody store, with no database. Home pulls or the edge pushes; either way a record arrives
exactly once (INV-05).

Search is two indexes over projections: full text, and vector embeddings computed locally.

### 4.4 The Live API

The single way anything talks to `leashd`. The front end, the command line, the MCP server,
other hosts' daemons and tests all use it. It answers the gap the earlier ARF interface
study called the most important missing piece: a live event stream for an interface.

- **Transport.** A Unix socket, mode 0600, for the same host. For another host, the same
  protocol over an SSH channel or mutually authenticated TLS.
- **Framing.** One JSON object a line; byte payloads as separate length-prefixed frames.
- **Three verbs.** `query` returns part of the graph. `subscribe` returns a query's result
  and then its changes, each with a cursor. `command` asks for an effect and returns the
  record that the effect produced.
- **Cursors.** A subscriber that reconnects with its last cursor receives everything after
  it, once, in order (INV-06).
- **Identity.** Every connection is a player. Every command is checked against that
  player's seat and signed with its key before it has any effect.

The front end never reads the database or the filesystem behind `leashd`'s back.

### 4.5 Control: drivers, grades and launching

One trait, one implementation per harness.

```rust
trait HarnessDriver {
    fn descriptor(&self) -> HarnessDescriptor;            // versions, capabilities, wrap mode
    fn launch(&self, spec: &LaunchSpec) -> Result<Running>;
    fn say(&self, to: &SessionRef, message: &Message, mode: SayMode) -> Result<Delivery>;
    fn interrupt(&self, to: &SessionRef) -> Result<()>;
    fn answer(&self, to: &SessionRef, request: &PermissionRequest, answer: Answer) -> Result<()>;
    fn resume(&self, session: &SessionRef, spec: &LaunchSpec) -> Result<Running>;
    fn events(&self, of: &SessionRef) -> EventStream;     // live, when the grade allows
}
enum SayMode { Steer, Queue, Interrupt }
```

| Grade | Leash holds | Can do | Used for |
| --- | --- | --- | --- |
| **Owned** | A structured protocol to the harness (Claude Code stream-json and hooks, Codex app-server and queue, ACP for Antigravity and Gemini, OpenCode's server) and its PTY | Everything in the trait, exactly | Agents Leash launches on a harness with such a protocol |
| **Wrapped** | The agent's PTY and its wire | Type, interrupt, read the screen, see and gate the wire | Agents Leash launches on any terminal harness |
| **Observed** | Nothing but what the agent writes | Read; send by whatever resume or queue command the harness offers | Agents that were already running |

A driver reports a capability only when a test has shown it against the real harness
(ARF's rule: an unverified prompt path is `None`, and Leash refuses to guess). The matrix
of harness against capability is data, shown on the Models place and checked in CI against
recorded sessions.

A **launch spec** is the five choices of the Launch screen plus identity: harness; model
and route; host, workspace and cell; rule pack and limits; what it starts out knowing; and
the agent's name, role, pack and whom it reports to. The spec is a record. The child's
environment is built from an allow-list (`PATH HOME USER LANG TERM`) plus what the wrap
mode adds; provider credentials never reach it.

**Wrap modes** come from ARF, where each was established by measurement:

| Mode | How | For |
| --- | --- | --- |
| Base URL | Set the harness's base-URL variable to the interposer and give it a placeholder key the interposer recognises | Claude Code, Gemini CLI, OpenCode, Cline, Aider and other key-based harnesses |
| Provider configuration | Pass the harness its own provider overrides on the command line | Codex, which ignores the base-URL variable under a ChatGPT login |
| Forward proxy | Point `HTTPS_PROXY` at the interposer's CONNECT proxy, with its certificate authority trusted in the child | Antigravity and any harness with no base-URL setting |

When a launch asks for a wrap that cannot be established, Leash refuses the launch or, if
the operator allowed it, starts the agent unwrapped and marks it so on every screen.

### 4.6 Wire: any harness with any model

The interposer listens on one local port. It resolves the requested model through a route
table (prefixes and aliases to backends), captures the request under that resolution,
forwards it, captures the response, and only then releases it. Client-supplied routing
headers are ignored.

Where harness and backend speak different protocols it translates. The honest state,
carried over from ARF: request translation is lossless and tested; response and stream
translation is partly done; tool-call round trips across protocols are not finished.
Leash therefore treats "any harness with any model" as a **matrix graded by a pairing
test**, a fixed set of cases (plain turn, streamed turn, system prompt, images, one tool
call, parallel tool calls, tool result round trip, reasoning blocks) run against each
harness and backend pair. A pairing is offered for what its test passed and refused for
the rest, with the reason shown before launch. Finishing the translator is scheduled work
(M2), not an assumption.

Model names are resolved once a day to the provider's latest and pinned for the life of a
session, so a session's records always name the exact model that produced them.

### 4.7 Proof: grades, the ledger and verification

| Grade | Mark | Claim |
| --- | --- | --- |
| observed | `·` | Leash read this somewhere. It holds no original bytes |
| held | `▪` | The original bytes are in custody under this hash |
| signed | `✓` | An arfd receipt binds this record into an append-only ledger at this sequence |
| witnessed | `✓✓` | An independent arfd holds the same records and co-signed the head that covers this one |
| gap | `?` | Leash knows something is missing here, and what |
| failed | `✗` | A check was made and did not pass |

Signing is optional and per pack. Without an arfd, Leash is complete as a recorder and
browser and every record tops out at *held*. With one, a producer signs what it saw with
its own Ed25519 identity, arfd verifies the sender, assigns the sequence, binds the payload
hash and returns a signed receipt, and the record becomes *signed*. With a second arfd
enrolled as a witness that retains the same records before co-signing heads, it becomes
*witnessed*. A host can adopt a ledger later; its earlier records are then signed in
order, with their original times preserved and the late signing stated.

Verification runs on the operator's machine, offline, with ARF's read-only proof library:
signatures, sequence, lineage, and a re-hash of every original the chain names. Proof
always states its limits (section 8) and against whom it holds: a third party can detect
any change; the producing host could rewrite its own history only with the witness's
collusion.

A trace can be exported as a bundle that a third party verifies without Leash, an account
or the network.

### 4.8 Governance and the policy engine

Governance answers three questions, and the Rules place shows all three.

**What is allowed.** A rule pack is a signed, versioned set of rules. A rule has a point of
evaluation, a condition, and a disposition:

| Disposition | Effect |
| --- | --- |
| pass | Proceed, recorded |
| warn | Proceed; tell the agent and the table |
| ask | Proceed only on a quick yes from whoever holds authority for that rule |
| defer | Proceed; queue the matter for review |
| withhold | Proceed with part removed; record the original beside what was sent |
| hold | Stop the agent at this action until an operator signs a decision |
| block | Refuse; tell the agent why |

Points of evaluation: the wire (a request, a response, a tool call as it streams), a
harness hook (before a tool runs, on a permission request), the cell boundary (a write, a
connection), the table (a command from a player) and the clock (budgets and stalls). The
evaluator and its bounded rule language are ARF's; rules are data, never code.

A **hold** carries the action, the rule, what the action reaches, the choices and their
consequences, a deadline and a safe default. The operator's answer is signed with the
operator's key and is itself a record. Editing a rule is a signed act with the same weight.
A rule can be tried against history before it is adopted: Leash replays past records and
shows what would have fired.

**What is tripping.** Six breakers, each fed by a live value and each naming the agents it
pauses when open: token budget, repeated failure, stall, scope violation, file conflict,
health degradation. A breaker with no feed says so; it is never shown closed by default.

**Who may decide.** Operators hold every hold, rule edit, mandate and credential. The
chief of staff decides what its mandate lists. A guardian, a small local model, may score
requests for drift and injection and advise, and never decides. Some gates no single agent
passes alone: review by a different model before merge, tests green in CI, and optionally
two operators on a hold. The triad that builds Leash works under these same gates.

Every evaluation, answer and breaker transition is a record on the PROOF plane.

### 4.9 Multi-player: one table for people and agents

A pack has a table, and everyone at it is a player.

- **Seats.** *Operator*: decide holds, edit rules, take any con, seat others. *Reviewer*:
  read everything, comment, vote; no con. *Guest*: one pack, read only, expiring. Agents
  hold a role in place of a seat (implementer, reviewer, chief of staff and so on), which
  bounds the tools they are given.
- **Presence.** Every player has a cursor: the place it is in and the object it attends
  to. For a person that is their selection; for an agent it is the file or call it is
  working on now. Cursors are shown where the object appears. Hollow marks are people,
  solid marks are agents.
- **The con.** Exactly one player speaks to an agent through the composer at a time.
  Others watch the same feeds live, may ask for the con, and may be given it. An operator
  may take it. Queued messages from players without the con wait visibly.
- **Claims.** A player may claim a file, a branch or a hold for a period. A claim is a
  request, kept by `leashd`, visible to everyone and returned to agents that ask. Writing
  through someone's claim opens the file-conflict breaker; nothing is locked by force.
- **Votes.** A hold can require more than one operator. Each vote is signed.
- **The party line.** One room a pack, where people and agents write to each other and
  where claims, holds and briefs appear in order. Any object can carry comments; a comment
  addressed to an agent is delivered at its next turn.
- **Follow.** A player can follow another and see what they see.

Agents reach the table through MCP tools from `leash-mcp`: `leash.table` (who is here,
claims, messages for me, the rules that bind me, my budget), `leash.say`, `leash.claim`,
`leash.release`, `leash.ask` (an operator or the chief), `leash.recall`, `leash.remember`,
`leash.handoff`. They return the same records a person sees, as data. Leash injects
nothing into an agent's context that the agent did not ask for.

Operators attach from other machines over the Live API. Each operator has an enrolled key;
everything an operator does is signed with it.

### 4.10 The chief of staff

The chief of staff is an agent, on any harness and model, given a wider tool set: read any
feed, list and open holds, message and reassign agents, pause one, start bounded helpers,
build context packs and write briefs. It is how an operator runs a pack without watching
it.

It works under a **mandate**: three lists (*may*, *must ask*, *never*) and a budget, signed
by an operator. The mandate is enforced in `leashd`, not by the model's good behaviour:
each tool call from the chief is checked against it, and a call outside it becomes a hold
for an operator. The chief can never decide its own escalation, edit a rule or its
mandate, or sign as an operator (INV-17).

Everything it decides for the operator is listed on the Chief place, signed, explained on
request and reversible where the action is. A brief is a record with links to every record
it rests on. The design draws on the user-interfacing agent of an earlier project of the
operator's (classify, decompose, dispatch, collect, check scope) and its written role
definition.

### 4.11 Memory and continuity

**Pack memory** is a store every agent in the pack can recall from and add to, through the
table tools. An item has a level and evidence:

| Level | Becomes it when |
| --- | --- |
| data | Recorded |
| information | It has context: what, where, when |
| knowledge | A second, independent source corroborates it |
| wisdom | It has held across sessions and been applied |

Items strengthen with use and corroboration, fade without them, and can be challenged.
Promotion and decay are records. Recall returns items with their level and their sources,
so an agent weighs them; they are never delivered as bare instructions. The model and its
criteria come from two earlier knowledge-store projects of the operator's.

A **context pack** carries working state: the task, what was decided, what is open, what is
known, which files matter, with a token estimate. Leash builds it from the record, not from
an agent's summary of itself, and every line links back. Packs are made on request, at
handoff, and automatically when a session nears its context limit.

A **relay** continues work across a context limit: a threshold is crossed, a pack is built,
a successor session starts under the same agent identity with the pack, and the successor
confirms what it took up. Continuity is claimed only when all three are recorded (INV-20).

### 4.12 Cells

| Cell | Boundary | File capture | Where |
| --- | --- | --- | --- |
| host | none | watcher and audit, best effort | anywhere |
| worktree | a Git worktree of its own | as host, plus checkpoints with a secret gate | anywhere |
| micro-VM | a virtual machine | complete inside the VM's shared workspace | macOS (Lima), Linux |
| cell | an ARF cell: namespaces, one gateway socket, a kernel file observer | complete, with accounting | Linux |

The default for a launched agent is a worktree. A launch that names a cell kind the host
cannot provide is refused; it is never silently run on the host. Credentials reach an
agent only as vault leases: a handle that lets a command run with the secret injected and
its output withheld, never the value (ARF `arf-vaultd`).

### 4.13 Hosts

`leashd` runs on each host that runs agents. Adding a host is a guided act on the Hosts
place: name it, let Leash look (system, harnesses, kernel features), choose how much to
capture, optionally enrol its key with an arfd. Nothing is installed before the third
step, and each step prints what it will run and how to undo it. A host with no `leashd`
can still be read over SSH as today, at the *observed* grade.

---

## 5. Experience architecture

The [screens document](SCREENS.md) specifies each screen. This section gives the rules they
share. Seventeen mock screens, real Nocturne scene documents with sample data and motion,
are in [`mock/`](mock/README.md).

### 5.1 Places and sheets

Ten places, on the digit keys, each answering one question.

| Key | Place | Answers |
| --- | --- | --- |
| 1 | pack | Who is doing what, right now? |
| 2 | agent | What is this one agent thinking, doing and changing? |
| 3 | files | What changed, by whom, and what did it look like before and after? |
| 4 | git | What are the branches and proposals, and what gates them? |
| 5 | wire | What went to the model and what came back? |
| 6 | proof | What can be proven, and what cannot? |
| 7 | rules | What is allowed, what is tripping, who decides? |
| 8 | chief | What has been delegated, and what needs me? |
| 9 | memory | What does the pack know, and what is carried forward? |
| 0 | strata | All of it, in depth. |

Sheets rise over any place: the lens, the hold card, the launch sheet, search, the command
palette, the table. Hosts and Models are reached from pack and wire. A sheet never replaces
the place beneath it; closing it returns to the same selection.

### 5.2 Selection and the four verbs

There is always exactly one selected object. Four verbs apply to every kind of object.

| Verb | Key | Does |
| --- | --- | --- |
| **Open** | enter | The object's own screen or sheet |
| **Lens** | space | Everything this object did or is, in a rising sheet |
| **Pivot** | p | Its relations, by kind; choosing one selects it and extends the trail |
| **Trace** | t | The causal chain through it, from intent to proof |

The trail of pivots is the breadcrumb in the masthead and is itself navigable. This is
what makes the database circular in use: tool call → the files it changed → one file's
story → the agent that made an earlier version → that agent's turn → the prompt → the
exchange → the ledger record → back to the tool call.

### 5.3 Feeds and planes

An agent's activity is one stream of records and is never shown as one stream. It is cut
into **feeds**. A feed is data:

```toml
[feed.hands]
plane   = "hands"
kinds   = ["tool", "shell", "result"]
where   = "agent = $agent"          # any filter on any recorded field
order   = "time"
depth   = "summary"                 # one-line · summary · full
verbs   = ["lens", "rerun", "copy"]
```

The stock feeds are the five planes (INTENT: told, asked, delegated. MIND: exchanges,
thinking, prose. HANDS: tool calls and commands. WORLD: files, processes, network, git.
PROOF: ledger and decisions), plus terminal, plan, usage, party line and linked. Feeds are
placed in a deck; decks are saved by name for an agent, a pack or an operator. Feeds in one
deck scroll together by time, and a row selected in one lights its causes and effects in
the others.

### 5.4 Design language

| Channel | Carries | Rule |
| --- | --- | --- |
| **Hue** | Who | Each agent has one hue for life, at one lightness and chroma (OKLCH), so no agent is louder than another. Operators are near white. The chief of staff is white |
| **Shape** | What | One narrow glyph per kind of record, the same in every feed, list, graph and 3D plane |
| **Finish** | How sure | The evidence grade mark beside anything asserted |
| **Fill** | Human or agent | Hollow marks are people, solid marks are agents |
| **Motion** | Unsettled | A thing moves while it arrives or is undecided. A settled fact is still |

Kind marks: `❯` prompt · `¶` prose · `∴` thinking · `ƒ` tool call · `$` command ·
`↳` result · `±` file change · `⇄` exchange · `⌁` network · `⚙` process · `⚑` hold ·
`»` message · `≡` plan · `Σ` usage · `⊛` memory · `§` ledger record · `⎇` git.

The data model has more kinds of record than there are marks, so several kinds share a
shape. The mapping is one function in `leash-ui`, written so that a kind added to the model
does not compile until it has been given a mark:

| Mark | Kinds of record |
| --- | --- |
| `❯` prompt | prompt |
| `»` message | message, mandate, delegation, comment, claim, con, vote, presence |
| `¶` prose | prose |
| `∴` thinking | thinking |
| `ƒ` tool call | tool call |
| `↳` result | tool result |
| `$` command | shell, terminal |
| `±` file change | file observation |
| `⇄` exchange | exchange request, response and rewrite |
| `⌁` network | net |
| `⚙` process | process, launch, life |
| `⚑` hold | permission request, hold opened, hold answered, breaker |
| `≡` plan | plan |
| `Σ` usage | usage |
| `⊛` memory | memory item, promotion and decay, context pack, relay |
| `§` ledger record | decision, receipt, witness, verification, gap |
| `⎇` git | git |

Colour comes from one page palette with the SDK's role names (ink, deep, raised, line,
faint, dim, text, bright and accents), so a screen re-themes by swapping a table. Type has
four weights: faint for furniture, dim for labels, text for content, bright for the one
thing that matters. Space groups before frames do; frames are rounded and quiet. Lines and
curves are drawn in braille and half blocks. The tokens are in
[`mock/leashkit.py`](mock/leashkit.py) and become `leash-ui`'s token module.

### 5.5 Motion

Motion is a vocabulary with fixed meanings, built from Nocturne's stock effects. The Motion
board ([`mock/render/17-motion.png`](mock/render/17-motion.png)) shows each one running.

| Meaning | Effect |
| --- | --- |
| An agent speaking, as it streams | text transition `keystep` |
| A hash being checked | `cipher-resolve` |
| A counter that changed | `departure-board` |
| Something needs an operator | `station-board`; the hold's `plasma` stage |
| A place arriving | `static-resolve` |
| History scrolled into view | `ink-dissolve` |
| A message from another player | `weft-left` |
| A lens opening | `iris-type` |
| A verification pass | `scanline-type` |
| An agent is live | material `oklch-breathe` in its hue |
| The ground of a screen | material `pattern-aurora`, very slow |
| Bytes in transit | material `pattern-chevrons` |
| Two ledgers agreeing | material `pattern-interference` |
| A record lands in Strata | stage `concentric`, one ripple |

Three settings: full, reduced (arrivals only, no ambient motion) and still. Nothing is
conveyed by motion alone. Frame budget, measured with an optimized SDK at 160 × 48 on the
operator's machine: 2D screens 7 to 8 ms a frame, Strata 22 ms; the front end targets
60 frames a second for 2D and 30 for 3D, and drops ambient motion first when it misses.

### 5.6 Reactive layout and state

**State.** The front end holds a reactive store. Each panel declares the Live API queries
it depends on; the store subscribes once per distinct query and shares it. A change
arrives as a delta, updates the store, and re-evaluates only the bindings that read it. No
panel polls and none reads another panel's state. The same store feeds the terminal, the
web host and tests.

**Layout.** The host writes the window's size into two scene values, `/view/columns` and
`/view/rows`, on every resize. Guarded style rules in each screen document re-arrange its
boxes. One document serves every size.

| Class | Width | What changes |
| --- | --- | --- |
| compact | 80 to 119 | The rail folds to its key digits; the masthead keeps name, trail and hold flag; secondary columns fold; the lens opens only as a sheet |
| regular | 120 to 159 | The rail shows names; one secondary column |
| wide | 160 and up | Everything, including the standing lens |

| Class | Height | What changes |
| --- | --- | --- |
| short | 25 to 35 | Detail panels fold; lists lose spacer rows |
| regular | 36 to 55 | Lists lose spacer rows under 46 |
| tall | 56 and up | Feeds gain a second shelf |

Rules of folding: what the operator must answer (a hold) never folds; what only decorates
folds first; a folded panel is always one key away as a sheet. The mechanism is proven in
the mock Pack screen ([84 × 26](mock/render/01-pack@84x26.png),
[124 × 38](mock/render/01-pack@124x38.png), [160 × 48](mock/render/01-pack.png)).

### 5.7 Two projections of one model

The 2D desk and 3D Strata show the same records.

In **Strata**, three axes each mean one thing. Left to right is time, ending at the wall of
now. Front to back is who: one lane per agent, in its hue (or per file, on a key). Top to
bottom is the five planes. A cause always sits above its effect, so a causal chain is a
thread falling through the planes, a hold is a thread stopped short near the wall, and a
gap is a thread with a missing segment. Flattening one plane gives that plane's feed on
the desk; that is the whole relationship between the two.

Configurable in both: which feeds or planes show, where, with what filter, and at what
depth. In 3D "depth" is also literal: the spread between planes, the zoom of time, the
camera rig (fixed, orbit, follow the selected thread).

### 5.8 Input

Every action has a key and every key is shown. Pointer and wheel work everywhere and are
never required. A command palette (`:`) reaches every command by name; search (`/`) reaches
every record. The composer addresses a player (`@rook`), a pack (`@pack`), the chief or a
room, in one of three modes: steer (deliver now, between tool calls), queue (deliver at
the next turn) or interrupt (stop, then deliver). Sending requires the con.

### 5.9 Screens as documents

Each screen is four files under `screens/<place>/`:

- `NAME.scene.json`: the Nocturne scene document, including its reactive style rules.
- `NAME.pack.json`: the screen's templates, as a Nocturne component pack. A list on a
  screen is one template placed once a row; the Studio browses and edits a pack, and a
  template's parameter defaults are its sample content.
- `NAME.bind.toml`: the binding map. It names the Live API queries the screen depends on,
  and each entry ties an element field to a path in the reactive store, with a formatter:
  `from = "overview.ledger.seq | thousands"`.
- `NAME.golden/`: frames rendered from the sample world at fixed sizes and times, kept as
  text that reads as the screen.

The front end is a host for these documents. It has no layout code per screen. A designer
changes a screen in the Nocturne Studio and the product changes; a golden frame that
differs fails CI until someone looks and accepts it. The sample world the golden frames use
is the one the mocks use ([`mock/world.py`](mock/world.py)), kept in `leash-testkit`.

### 5.10 Accessibility

A linear, ordered text form of every screen exists for screen readers and for tests, built
from the store, not from cells. Colour is never the only carrier: hue is paired with sigil,
grade with mark, state with word. Reduced and still motion are settings and are honoured
from the first frame. The SDK's 16 and 256 colour reductions are supported and tested.

---

## 6. The command line

`leash` with no argument opens the front end. Every place has verbs that work without it,
through the same Live API, with `--json` for scripts: `ls`, `show`, `feed`, `say`,
`launch`, `hold`, `search`, `files`, `diff`, `restore`, `trace`, `verify`, `export`,
`rules`, `table`, `memory`, `hosts`, `models`, `doctor`. The legacy commands keep their
names where the meaning is unchanged.

---

## 7. Invariants

Each is a sentence a test can falsify. Milestones name the ones they establish, and CI
keeps every established one.

| Id | Invariant |
| --- | --- |
| INV-01 | Every record's `raw` hash matches the bytes in custody; a record whose bytes are missing is reported, never served |
| INV-02 | A record is immutable. A correction is a new record that refers to the old one |
| INV-03 | Dropping every projection and replaying the records reproduces the projections exactly |
| INV-04 | Importing the same source twice adds nothing |
| INV-05 | A record crosses from an edge spool to home exactly once, whatever fails in between |
| INV-06 | A subscriber that reconnects with its last cursor misses nothing and receives nothing twice |
| INV-07 | Every file effect is attributed to exactly one of: a tool call, a session without a call, or no owner; none is dropped |
| INV-08 | Inside a cell, held mutations plus named gaps equal the observer's event sequence, with no number missing |
| INV-09 | A file version shown can be restored to bytes whose hash equals the version's hash |
| INV-10 | Restore never destroys: the bytes it replaces are held as a version first |
| INV-11 | A grade is never shown higher than its evidence supports; a failed check lowers the grade at once |
| INV-12 | A launch that cannot establish the wrap, cell or capture it was asked for does not start the agent, unless the operator allowed the named downgrade, in which case the downgrade is on every screen that shows the agent |
| INV-13 | A child process's environment contains only the allow-list and the wrap's own variables; no provider credential |
| INV-14 | A pairing is offered only for the cases its pairing test passed |
| INV-15 | Where a pack requires signed capture, nothing is released to an agent before its record is durably spooled |
| INV-16 | A held action has no effect until a signed operator decision exists; on timeout the safe default applies and is recorded |
| INV-17 | A chief-of-staff tool call outside its mandate has no effect and becomes a hold |
| INV-18 | A command from a player takes effect only if the player's seat allows it and the command is signed with the player's key |
| INV-19 | At most one player holds the con of an agent at any instant |
| INV-20 | A relay is recorded as complete only when threshold, pack and successor confirmation all exist |
| INV-21 | Recall returns each item with its level and at least one source record |
| INV-22 | Every screen lays out without overlap or loss of the selected object from 80 × 25 to 240 × 70 |
| INV-23 | The same store state and time produce the same frame, cell for cell |
| INV-24 | With motion still, every screen conveys the same information as with motion full |
| INV-25 | No secret value appears in any frame, log or record body; a secret in captured bytes is shown as held and withheld |
| INV-26 | The workspace contains no `todo!()` or `unimplemented!()`: what is not built refuses, and says so |
| INV-27 | No commit reachable from a public ref, and no public change request or CI log, contains a secret, a private path, a private host name or a personal identifier; the publication check passes on every commit |

---

## 8. Honest limits

Stated here so that no screen or document implies otherwise.

- **Provider-private reasoning.** Leash holds what a provider sends: text where it is sent,
  a sealed block where it is not. The key to a sealed block is never on the machine.
- **File capture outside a cell.** A file made and removed between two scans is missed
  unless the OS audit saw it. Writes through shared memory maps are not attributed on
  macOS. Leash names these as gaps where it can detect them.
- **macOS.** No kernel file observer of the Linux cell's strength. The strongest boundary
  there is a micro-VM. Credential serving by the vault is Linux only today.
- **Cross-protocol tools.** Not finished in the donor; see 4.6.
- **Antigravity.** Signs in to its own provider. It can be watched through the forward
  proxy and not re-routed to another model.
- **Self-signing.** Without a witness, a ledger proves tampering to third parties, not
  against the host that wrote it.
- **Windows.** Not in scope for these milestones. Nocturne has a Windows console host; the
  drivers and observers do not.

---

## 9. Donors

Each is taken as files, without history, through the import procedure in
[PUBLIC](PUBLIC.md): scrubbed, scanned, and approved by the operator crate by crate before
it is published. The exact revisions are in the private donor pins. The triad confirms each
pin when it ports, and records the confirmation.

| Leash | Donor |
| --- | --- |
| Launch environment, runner descriptors, wrap modes | `arf-runners` (`launch_env.rs`, `lib.rs`) |
| Interposer, routes, capture, tool interception, forward proxy | `arf-proxy`, `arf-interposer`, `arf-interposer-protocol` |
| Lossless request translation | `arf-interpose` and the translator sources |
| Signing envelopes, identities, receipts | `arf-fswatch-protocol`, `arf-fswatch-ingest` |
| Ledger, proofs, bundles, offline verify | `arf-ledger`, `arf-ledger-proof`, `arf-export` |
| arfd, PostgreSQL record author, witness | `arf-cli` (`bin/arfd`) |
| Custody of originals | `arf-custody` |
| Policy, breakers, budgets, actions | `arf-policy`, `arf-protocol` |
| Holds and signed operator decisions | `arf-operator-control` |
| Governance: review chain, quality gates, scope analysis | `arf-governance` |
| Cells, gateway, file observer | `arf-cell-runtime`, `arf-cell-gateway`, `arf-cell-fs-observer` |
| Sandboxes, micro-VM | `arf-sandbox` |
| Worktrees, secret gate, checkpoints | `arf-cli` (`arf-worktree`) |
| Vault and broker | `arf-vaultd`, `arf-vault-mcp` |
| MCP proxy and brokered MCP | `arf-mcp-proxy`, `arf-mcp` |
| PTY | `arf-pty` |
| Chief of staff | an earlier user-interfacing agent (named in the private pins) |
| Memory levels and promotion | two earlier knowledge stores (named in the private pins) |
| Context relay | the `arf-agent-watchdog` runner relay and an earlier relay design |
| Archive and catalogue | `leash-history` |
| Harness readers, vault, audit, groups | `fleet/` |

---

## 10. Decisions the operator should confirm

Defaults are chosen so work can start; each is cheap to change before M0 ends and
expensive after.

1. **Built in public** at `arf-io/leash`, mirrored to the operator's own forge. The
   repository starts from a clean seed, not from the private history
   ([PUBLIC](PUBLIC.md)). The operator makes the first push after reading the seed.
2. **The operator is the only contributor.** Decided: every commit is authored and
   committed as the operator, who answers for the work. No pseudonyms, no co-author lines.
3. **The licence** is undecided and will be chosen when the first version is finished.
   Until then Leash is a prototype, all rights reserved, not for commercial use; the
   README says so.
4. **Which ARF crates may be published.** Vendoring a donor publishes it. Default: none
   until the operator approves it, crate by crate, after the import procedure.
5. **Home store is PostgreSQL**; edges spool to files. The legacy store is imported once,
   on the operator's machine only.
6. **The first attempt is retired at M1**, after equality tests, and stays private.
7. **The GTK window is dropped** in favour of the terminal and Nocturne's web host. Say so
   if a native window matters.
8. **Signing is optional per pack**, never required to use Leash.
9. **Milestone order** after M2 is a recommendation (see the milestones document); the
   table, chief and memory can be pulled ahead of proof and rules.
10. **The triad merges to `main` at a passed gate without waiting for the operator.**
