# Leash milestones

Part of the [specification](SPEC.md). Ten milestones. Each delivers something an operator
can use that was not usable before, complete: built, tested at every level, reviewed by a
different model, green in CI, and demonstrated.

How the work is run (who does what, how review rotates, how a gate is passed) is in the
[triad protocol](TRIAD.md).

## What "complete" means, for every milestone

A milestone passes its gate when all of this is true and recorded in `design/gates/Mn.md`.

1. **Function.** Every item under "Delivers" works for a real operator on real data, not
   only on fixtures. The gate record contains the commands run and what was seen.
2. **Tests, at four levels.**
   - *Unit*: every public function of every crate touched.
   - *Integration*: crates together against a real PostgreSQL and a real filesystem, with
     the fake harness from `leash-testkit`.
   - *System*: the real programs (`leashd`, `leash`, and from M2 real harness CLIs in
     headless mode against recorded provider responses).
   - *End to end*: an operator's flow from [FLOWS](FLOWS.md) section 3, driven through a
     pseudo-terminal, asserted on frames and on records.
3. **Invariants.** Each invariant the milestone names has a test that fails when the
   invariant is broken (the reviewer breaks it on purpose to check). Every invariant from
   earlier milestones still passes.
4. **Regressions.** Every bug found during the milestone has a test named for it, written
   before its fix, in `tests/regress/`.
5. **Golden frames.** Every screen the milestone delivers renders the sample world to the
   accepted frames at 84 × 26, 124 × 38, 160 × 48 and 200 × 56, at motion full and still.
6. **Review.** Every change was reviewed adversarially by a different model (the rotation
   in the triad protocol), and the experience architect has accepted the screens.
7. **CI.** The full pipeline is green on macOS and Linux for the gate commit.
8. **No stubs.** No `todo!()`, no `unimplemented!()`, no silent fallback. What is not built
   refuses and says so (INV-26).
9. **Docs.** The README and the screens document describe what now exists, in the present
   tense, with nothing claimed that the gate did not show.
10. **Nothing private.** `scripts/public-check` passes over every commit of the milestone,
    with the operator's denylist (INV-27; [PUBLIC](PUBLIC.md)).
11. **One branch, no loose ends.** Every branch has come back into `main`. No worktree
    remains, and nothing is uncommitted, untracked or stashed anywhere. `triad roll`
    enforces it and starts the next milestone from `main`.

## Order and dependencies

```
M0 Spine ─▶ M1 Graph ─▶ M2 Reins ─┬▶ M3 Proof ─▶ M4 Rules ─┐
                                  ├▶ M5 Table ─▶ M6 Chief ──┼▶ M9 Surfaces
                                  └▶ M7 Reach ─▶ M8 Cells ──┘
```

The numbered order is the recommended one: see, understand, control, prove, govern, share,
delegate, reach out, contain, polish. After M2 the three branches are independent; the
operator may reorder them, and the triad may run one track ahead on the next branch when a
track finishes early. M4 needs M3 (a hold is a signed decision). M6 needs M5 (the chief
acts through the table). M8 needs M7 only for remote cells.

Three tracks run in parallel in every milestone, so no agent waits on another:

- **A · Records**: model, store, projection, import, queries.
- **B · Daemon**: capture, drivers, the Live API, integrations, CI.
- **C · Experience**: the front end, screens, bindings, golden frames. Led by the
  experience architect in M0; reviewed by the architect at every gate.

Track owners rotate each milestone so that every model works in every part of the system.

---

## M0 · Spine

**The operator can** open the new Leash and see every agent session they have ever had and
every one running now, live, on the Pack and Agent screens, at any window size.

**Delivers**
- The Rust workspace, public from its first commit. The first attempt stays private and
  keeps running for the operator; nothing is copied from it ([PUBLIC](PUBLIC.md)).
- CI before features: the publication check and `gitleaks`, format, lint, deny, build, the
  four test levels, golden frames, and a meta-test that plants defects (a secret among
  them) and requires the gates to reject them. Public, on GitHub Actions, on macOS and
  Linux; identical from `ci/run.sh` on a workstation.
- `leash-model`, `leash-store`: the record, custody, the schema, projections for sessions,
  turns, events, tool calls and usage.
- Import of an operator's whole existing history (the first attempt's store and the
  `leash-history` catalogue), idempotent, with counts reconciled per host and harness. The
  importer is public and tested on synthetic stores; the run against real history is a
  `local` test on the operator's machine whose evidence stays private.
- `leashd` with the Live API: query, subscribe with cursors, and the capture bridge that
  turns the legacy collector's output into records while the readers are ported.
- `leash-ui`: the Nocturne host in Rust, the reactive store, the binding engine, the screen
  loader, size classes; the Pack and Agent screens, read only; the token module.
- `leash-testkit`: the sample world, the fake harness, the golden-frame harness.

**Tracks** A: model, store, import. B: daemon, Live API, bridge, CI. C: front end.

**Invariants** INV-01, 02, 03, 04, 06, 22, 23, 24, 26.

**Shown at the gate** A new transcript line appears on the Agent screen within two
seconds. Killing and restarting `leashd` mid-stream loses and duplicates nothing. Dropping
the projections and replaying gives identical tables. The Pack screen at 84 × 26 and
200 × 56 matches its golden frames.

## M1 · Graph

**The operator can** go from anything to everything related to it: highlight a tool call
and see every file it changed, open a file and see every version with who made it and both
diffs, restore any version, search all history, and see the whole pack in Strata.

**Delivers**
- The nine harness readers in Rust, each tested on synthetic fixtures built from the
  format's structure, and proven equal to the first attempt's reader on real history in a
  `local` test. The first attempt's collector is retired.
- One custody store: the vault, harness file backups and the archive, joined by hash.
- The attribution engine, file identities, versions and effects, with gaps.
- Screens: Lens, File story, Git, Proof (to the *held* grade), Search, Strata (read only),
  the feeds deck with filters and depth, the second shelf, pivot and the trail.
- Restore and export of file versions.
- Text and vector search over every kind.
- The first attempt retired on the operator's machine. It stays in its private repository.

**Tracks** A: attribution, files, search. B: reader ports, custody, watcher and audit as
producers. C: the screens, pivot, Strata.

**Invariants** INV-07, 09, 10, 11.

**Shown at the gate** Using a real session recorded during development, the lens of an edit lists the
files it changed, including one the agent did not name; the file's story shows versions
from two different harnesses; a restore returns the exact earlier bytes and keeps the
replaced ones.

## M2 · Reins

**The operator can** start an agent on any supported harness with any offered model, see
exactly what will run before it does, talk to it in three modes, interrupt it, answer its
permission requests, type into its own terminal, and read every byte it exchanges with its
model.

**Delivers**
- `leash-drivers`: Claude Code, Codex and Antigravity at their best grade; Gemini CLI and
  OpenCode; a generic PTY driver for the rest. Capabilities proven against the real CLIs.
- `leash-wire`: the interposer from ARF with the three wrap modes, routes, aliases, the
  placeholder key, capture of original and forwarded bytes, tool-call interception.
- The pairing test and the matrix; cross-protocol response and tool translation finished
  for the pairings the operator uses first (Claude Code with OpenAI models, Codex with
  Anthropic models), the rest graded honestly.
- Screens: Launch, Wire, Models, Terminal; the composer with addressing and modes.
- Worktree cells with checkpoints and the secret gate.
- Cost from the wire, replacing estimates where the wire has the numbers.

**Tracks** A: exchanges, pairing results, cost. B: drivers and interposer. C: screens,
composer, the terminal surface (with the Nocturne contribution it needs).

**Invariants** INV-12, 13, 14.

**Shown at the gate** A Codex agent launched from Leash, wrapped, shows its exchanges on
Wire; a message sent in each mode arrives as that mode promises; a launch asking for a
wrap that cannot be made is refused with the reason; the child's environment contains no
provider credential.

## M3 · Proof

**The operator can** turn on signing for a pack, see every record's grade rise to signed
and witnessed, verify any chain offline, hand a bundle to someone else, and configure a
local arfd, a remote one and a witness.

**Delivers**
- `leash-proof`: producer identities, signed envelopes, the arfd client with durable
  spooling, receipt verification, offline proof, bundle export and verify.
- arfd packaged and run by Leash locally; PostgreSQL record author; a witness on a second
  host; adoption of an existing unsigned history.
- Block-on-failure release where a pack requires signed capture.
- Screens: Proof complete (verify, limits, against whom), Hosts (ledger topology,
  enrolment), grades everywhere.

**Tracks** A: receipts, verification, bundles. B: arfd, enrolment, witness. C: screens.

**Invariants** INV-11 (extended), 15, 25.

**Shown at the gate** One flipped byte in custody lowers the grade and names the record.
A bundle verifies on a machine with no Leash. With the arfd stopped, a pack that requires
signing holds its agents; one that does not carries on at *held*.

## M4 · Rules

**The operator can** write rules, see what they stop, answer holds with a signed decision,
watch breakers and budgets, and try a rule against last week before adopting it.

**Delivers**
- `leash-policy`: signed rule packs, the evaluator at every point (wire, hook, cell
  boundary, table, clock), all seven dispositions, the rewrite record.
- Holds end to end on every driver grade that can stop an action; the hold card.
- The six breakers with real feeds; budgets; authority and gates.
- Replay of a rule over history.
- Screens: Rules, Hold; holds on every screen.

**Tracks** A: decisions, replay. B: evaluation points and enforcement. C: screens.

**Invariants** INV-16.

**Shown at the gate** A force-push by a wrapped agent is stopped before it runs, denied by
the operator, and the agent is told why; the timeout path applies the default; a breaker
with no feed says so.

## M5 · Table

**The operator can** share a pack with another operator and with reviewers, see where
everyone is, pass the con, vote on holds, and talk in one room with people and agents; and
agents can see the same table and use it.

**Delivers**
- `leash-play`: players, seats, presence, the con, claims, votes, comments, follow.
- Operator keys and attaching from another machine.
- The party line as records; delivery of messages to agents by their drivers.
- `leash-mcp`: `leash.table`, `say`, `claim`, `release`, `ask`, installed into each
  harness Leash launches.
- Screens: Table; presence on every screen; the con in the composer.

**Tracks** A: the table's records and queries. B: attach, auth, MCP. C: screens.

**Invariants** INV-18, 19.

**Shown at the gate** Two operators on two machines: one holds the con, the other's
message waits visibly; a claim made by an agent appears to both; a reviewer cannot send.

## M6 · Chief

**The operator can** declare a pack in a file, start it with one command, hand it to a
chief of staff under a mandate, be briefed, and trust that agents remember across sessions
and continue across context limits.

**Delivers**
- The pack file: hosts, backends, roles, agents, groups, rules, the chief.
- `leash-chief`: the chief's tools and mandate enforcement in the daemon.
- `leash-memory`: items, levels, promotion, decay, recall, sources; context packs built
  from the record; relays.
- `leash.recall`, `remember`, `handoff` in `leash-mcp`.
- Screens: Chief, Memory.

**Tracks** A: memory and packs. B: chief tools, relays. C: screens.

**Invariants** INV-17, 20, 21.

**Shown at the gate** The chief pauses an agent within its mandate and is refused a hold
outside it; a relayed agent's successor confirms what it took up; a recalled item arrives
with its sources.

## M7 · Reach

**The operator can** add a host from the Hosts screen and run, watch and steer agents on it
exactly as on the home machine.

**Delivers** `leashd` on other hosts, the guided install and its undo, edge spools and
exactly-once transfer, remote launch and control through the same drivers, clock offsets,
daemon upgrade, the doctor.

**Tracks** A: spool and transfer. B: remote daemon and install. C: Hosts screen, host on
every row.

**Invariants** INV-05.

**Shown at the gate** A network cut during transfer loses and duplicates nothing; an agent
launched on a remote Linux host appears, wrapped, within seconds.

## M8 · Cells

**The operator can** run an agent in a boundary and get an account of every file it
touched, with nothing missing that is not named.

**Delivers** Linux cells with the kernel file observer and the gateway; micro-VMs on
macOS; completeness accounting against the kernel's sequence; the brokered MCP endpoint
and the MCP proxy; vault leases; the Cells and Vault screens.

**Tracks** A: accounting, completeness. B: cells, observer, vault. C: screens.

**Invariants** INV-08, 25 (extended).

**Shown at the gate** In a cell, a script that makes and removes ten thousand files leaves
ten thousand held versions and no gap; an unreadable file leaves one named gap; a launch
asking for a cell on a host that cannot make one is refused.

## M9 · Surfaces

**The operator can** arrange Leash as they like, in two and three dimensions, in a
terminal or a browser, with motion or without.

**Delivers** The deck editor; saved decks per agent, pack and operator; themes and
palettes; Strata's full controls (spread, zoom, rigs, lanes by file); the web host at
parity; the accessible linear form; colour reductions; the first-run flow; packaging.

**Tracks** by surface.

**Invariants** INV-22, 23, 24 across every screen.

**Shown at the gate** Every screen in the browser equals the terminal frame for frame; a
screen reader reads the Pack screen in a sensible order; an operator's saved deck returns
after a restart.

---

## Nocturne contributions, by milestone

From [NOCTURNE-CONTRIBUTIONS](NOCTURNE-CONTRIBUTIONS.md). Each is built in the SDK, with
its tests, and offered upstream; Leash uses a stock-component fallback until it lands.

| Needed by | Contribution |
| --- | --- |
| M0 | Studio projects that keep values and style rules (C9); the `leash` page palette (C6) |
| M1 | Virtualized table (C2); diff surface (C3); a dim shade (C5); labels anchored in 3D (C7) |
| M2 | Terminal surface (C1) |
| M9 | Timeline lanes (C4); graph edge emphasis (C8); linearization query (C10) |
