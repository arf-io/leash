# Leash screens

Part of the [specification](SPEC.md). One section per screen: what it is for, what is on
it, what can be done there, and how it folds when the window is small. Each has a mock: a
real Nocturne scene document with sample data and motion, under [`mock/`](mock/README.md).

See them: open [`book/index.html`](book/index.html) for every screen moving, run
`design/mock/play` to use them live in a terminal, or `design/mock/"Open in Studio.command"`
to open one in the Nocturne Studio.

All sample data is invented. The pack is *tidewatch*, working the repository *ledger-core*
on three hosts.

## The frame every screen shares

| Part | Holds |
| --- | --- |
| Masthead | The name; the trail of pivots; agents, live count and open holds; spend today; the ledger head and its grade; the clock |
| Rail | The ten places with their keys; the place in use is lit |
| Stage | The screen |
| Composer | Whom it addresses, the draft, the mode (steer, queue, interrupt). Absent on screens with nothing to say to |
| Key line | Every key that does something here |

Compact (under 120 columns): the rail shows digits only, the masthead keeps name, trail and
hold flag, the composer keeps its mode word only.

---

## 01 · Pack

![Pack](mock/render/01-pack.png)

**For.** Who is doing what, right now, across every host.

**On it.** The **Score**: one lane per agent, time left to right, newest at the right. A
mark's shape is the kind of record and the lane's hue is the agent. Under each lane, a
ribbon of activity. Left of each lane: sigil, name, state, control grade, harness and
model. Right: tokens and host. The **cursor column** is one moment across the whole pack;
the **Moment** panel reads that column out in full, with what came just before and after.
The **Hold** strip names anything waiting on the operator. The **Lens** stands at the right
for the selected record.

**Do.** Move by agent (`j k`) and by moment (`← →`); open the agent; open the lens; answer
a hold; start an agent; search; address the composer to any player.

**Folds.** Under 150 columns the lens leaves and opens as a sheet. Under 120 the lane
identity shrinks to sigil and name. Under 46 rows lanes lose their spacer row; under 36 the
Moment panel folds. The Hold strip never folds.
[84 × 26](mock/render/01-pack@84x26.png) · [124 × 38](mock/render/01-pack@124x38.png)

## 02 · Agent

![Agent](mock/render/02-agent.png)

**For.** One agent's firehose, split into feeds.

**On it.** A header: identity, harness, model and effort; host, cell and control grade;
context used against its limit and the relay threshold; spend; what is captured at what
grade; its span of ledger records. Three feeds side by side, scrolling together by time:
**MIND** (told, thought, said), **HANDS** (called, ran), **WORLD** (changed). Each has its
own filter line and depth. A second shelf holds more feeds: the agent's own **terminal**,
live; its **plan**; and **linked**, the selected row's causes and effects in every other
feed.

**Do.** Move between feeds and rows; filter a feed; change its depth; add, remove and
place feeds; open the lens on a row; speak to the agent; interrupt it; enter its terminal.

**Folds.** Compact: feeds become tabs, one at a time, with counts on the others. Short:
the second shelf folds into tabs of the first.

## 03 · Lens

![Lens](mock/render/03-lens.png)

**For.** Highlight a tool call and see every file it changed.

**On it.** What was asked for against what happened ("asked for 1 file · 3 files changed").
A table of **every file the call created, modified, renamed or removed**, including ones
the agent never mentioned and ones that no longer exist: what happened, version before and
after, which producers saw it, and how sure. The diff of the selected file. Beside it: the
file's whole history in brief, what later calls did to it, and whether what is on disk now
still matches. Below: the processes the call started and the connections they made.

**Do.** Choose a file; open its story; diff this call against before or against now;
trace; restore the version before; copy the record id.

**Kinds.** The lens exists for every kind of object. A lens on a file version shows the
call behind it; on an exchange, the bytes; on a hold, the card; on a player, their
activity.

## 04 · File story

![File story](mock/render/04-file.png)

**For.** One file, every version, every author.

**On it.** Identity: path, repository, host, count of versions and authors, what is on
disk now. **Versions**, newest first: version, time, author (sigil and hue; a hollow mark
for a person), the tool or command that did it, lines changed, grade, and a note. A version
no tool call accounts for says so. **Before → this** and **this → next**: both diffs of the
selected version, so a change is always seen with what it replaced and what replaced it.
**Now on disk**: a ribbon of the current file's lines coloured by who wrote each, with
shares.

**Do.** Step through versions; diff any two; open the call behind a version; restore
(the replaced bytes are kept as a version first); export versions under their own names.

**Folds.** Compact: the ownership ribbon folds; the two diffs become one with a toggle.

## 05 · Hold

![Hold](mock/render/05-hold.png)

**For.** An agent is stopped at a rule and the decision is an operator's.

**On it.** A band of heat while it is undecided. What the agent **wants to run**, where,
and the clock with its safe default. **Why it stopped**: the rule, the pack, the evaluator,
the matched text, in plain words. **What it reaches**: remotes, branches, commits and their
authors, secrets by lease, the boundary of the cell. **Your choices**, each with its
consequence, the safe one preselected. Who else is looking and how they voted. The key the
answer will be signed with and the record it becomes.

**Do.** Choose; add words for the agent; see the wire bytes; hand to the chief (which
returns it if outside its mandate); change the rule; decide later while the clock runs.

**Never folds.** At any size the card shows action, rule, choices and clock.

## 06 · Chief

![Chief](mock/render/06-chief.png)

**For.** Delegating to, and being briefed by, the chief of staff.

**On it.** The conversation, with briefs as numbered items that each link to their records,
and asks that take one key. What the chief used to say it: tools called, memory recalled,
the exchange. **Delegated**: every task with its agent, progress, state and what it waits
on, and the dependencies between them. **Mandate**: may, must ask, never; budget; and what
it decided for the operator today, each signed and each reversible.

**Do.** Answer an ask; send an instruction; ask for a brief now; undo its last decision;
open and edit the mandate (a signed act); see the task graph.

## 07 · Launch

![Launch](mock/render/07-launch.png)

**For.** Starting an agent on any harness, with any model, on any host, on a leash from the
first byte.

**On it.** Five choices, left to right. **Harness**: what was found on the pack's hosts,
with the control grade each allows. **Model**: routes through the interposer, each marked
native, translated, designed or refused, and the effort. **Where**: host, workspace, cell.
**May do**: rule pack, limits, secrets, the reviewer. **Starts out knowing**: context pack,
pack memory, the room, the first words. Below: **Will run**: the exact command, the wrap,
the control grade, what will be captured at what grade, the ledger and witness, the
environment, and any known gap. Nothing starts until enter.

**Do.** Choose; launch; save as a template; start a whole pack from a file.

**Refuses.** A choice Leash cannot honour is greyed with the reason one key away.

## 08 · Proof

![Proof](mock/render/08-proof.png)

**For.** From any object, the chain that explains it and how far it can be proven.

**On it.** The **trace**: mandate, delegation, prompt, exchange, policy, tool call, file
effect, ledger; each link with the bytes held, their hashes, its sequence and grade.
**Verified**: the result of re-checking signatures, sequence, lineage and original bytes,
just now, offline; what the chain **does not prove**; and **against whom** it holds. The
**ledger** tail.

**Do.** Open any link's bytes; verify again; export a bundle; see witnesses; view the same
chain as a graph or in Strata.

## 09 · Wire

![Wire](mock/render/09-wire.png)

**For.** Every byte between an agent and its model.

**On it.** **Routes**: backends, what each takes and speaks, volume, latency, state.
**Exchanges**, newest first: agent, model, tokens, time, verdict, and a note where
something was translated, held or rewritten. One exchange opened: **original** as the
harness sent it and **forwarded** as the provider received it, side by side with the
difference marked, the rule that caused it, and what the agent was told.

**Do.** Open the bytes; group by agent or model; search the wire; go to the rule.

## 10 · Rules

![Rules](mock/render/10-rules.png)

**For.** Governance and the policy engine.

**On it.** The **rule pack**: each rule with its disposition, how often it fired and when,
and the selected rule as written. **Breakers**: the six, each with its state, live value
against its limit, what feeds it and whom it paused. **Authority**: what operators, the
chief and the guardian may each decide, and the gates no agent passes alone.
**Decisions**: every evaluation, with who resolved it and its record.

**Do.** Open or edit a rule (signed); try a rule against history; reset a breaker; change
authority; open a decision's trace.

## 11 · Table

![Table](mock/render/11-table.png)

**For.** Multi-player, for people and for agents.

**On it.** **Players**: people and agents in one list, with seat or role, what each is
attending to, and who holds the con of each agent. **Party line**: the pack's room, where
messages between any two players, claims, holds, votes and comments appear in order.
**Claims**. And **as an agent sees it**: the same table as the `leash.table` tool returns
it, to make plain that agents and people read the same records.

**Do.** Follow a player; go where they are; ask for, give or take the con; vote; invite;
change seats; claim and release.

## 12 · Hosts

![Hosts](mock/render/12-hosts.png)

**For.** Every machine the pack runs on, and the ledger that binds them.

**On it.** One row per host: how it is reached, daemon version, lag, agents, and capture
coverage by surface, each graded. The **ledger**: primary, witnesses, heads, and which
producers speak to it. **Enrolled** identities and their last record. **Add a host**, as
four steps.

**Do.** Add a host; enrol or revoke a key; add a witness; point a pack at a remote arfd;
upgrade a daemon; run the doctor.

## 13 · Models

![Models](mock/render/13-models.png)

**For.** Any harness with any model, and the truth about each pairing.

**On it.** The **matrix** of harness against backend: native, proven, request only,
designed or refused, each from a pairing test that ran. The selected cell explained: what
is translated, which test cases pass, what Leash will and will not launch as a result.
**Names**: what each model alias resolves to. **Keys**: how a child never holds one.

**Do.** Run a pairing test; open a failing exchange; set an alias; edit a backend.

## 14 · Memory

![Memory](mock/render/14-memory.png)

**For.** What the pack knows and what is carried forward.

**On it.** **Pack memory** by level, each item with its sources, corroboration, use and
strength. **Context packs**: handoffs, checkpoints, relays, manual packs, with size and
what became of each. One pack opened: task, decided, open, knows, files; every line linked
to its record.

**Do.** Open an item's sources; corroborate or challenge; pin; hide; recall by question;
build a pack; start a relay.

## 15 · Git

![Git](mock/render/15-git.png)

**For.** The repository as the pack is changing it.

**On it.** **Rails**: every agent branch in its agent's hue against the line they left
from, with test and hold marks on commits; branch tips; shared paths and their claims.
**Proposals**: each with tests, reviewer (always another model), rule state and what merge
waits on. The selected **commit**: its files with the calls that made each, what changed
but is not in the commit, and a check that the commit's tree equals the files Leash watched
being written.

**Do.** Diff; compare with base; request review; merge through the gates; see shared
paths; manage accounts.

## 16 · Strata

![Strata](mock/render/16-strata.png)

**For.** All of it, in depth.

**On it.** Five planes stacked top to bottom (INTENT, MIND, HANDS, WORLD, PROOF), time
left to right ending at the wall of now, one lane per agent front to back. Each dot is a
record in its agent's hue. Threads join cause above to effect below; the selected thread
is bright; a hold is a thread stopped short at the wall. A slow field of stars behind, so
depth reads as space. Beside it, the selected thread read out plane by plane.

**Do.** Move in time, plane and lane; spread the planes; zoom time; orbit; switch lanes
from agents to files; flatten the current plane to its feed on the desk; open the lens.

**Folds.** Compact: the thread readout becomes a sheet. Strata needs 100 × 30 to be
useful; below that it offers the flattened plane instead and says why.

## 17 · Motion

![Motion](mock/render/17-motion.png)

**For.** The motion vocabulary: what moves, and what each movement means.

**On it.** Twelve stock text transitions, nine stock materials and six stage backgrounds,
each running and each bound to one meaning. This board is the specification of
[section 5.5](SPEC.md#55-motion) in executable form, and the test fixture for the three
motion settings.

---

## Screens specified without a mock

| Screen | For | Notes |
| --- | --- | --- |
| Search | Find any record | A sheet. Text and meaning together; results grouped by kind with their marks; every filter field of the legacy `find` is a facet; a result is selected like anything else |
| Command palette | Reach any command by name | A sheet. Shows the key for next time |
| Terminal | An agent's own screen, full size | The harness's native interface, live, typed into while holding the con. Needs the terminal surface component (Nocturne contribution C1) |
| Cells | Execution environments | Each cell's boundary, observer state and accounting: held, gaps, sequence |
| Vault | Leases | References only: which lease, for which agent, used when, by which command. Never a value |
| Board | Dashboards | The existing dashboards, moved onto the new store unchanged |
| Deck editor | Place feeds | Choose feeds, place them, set filter and depth, save by name |
| First run | Set up | Find harnesses; choose a store; optionally start an arfd; import existing history; start or adopt agents |
