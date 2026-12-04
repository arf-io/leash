# The triad: how Leash gets built

Read this first if you are an agent started by `scripts/triad`. It says who you are working
with, what you own, how you coordinate, and what "done" means. The what and why of the
product are in the [specification](SPEC.md); the work is laid out in
[milestones](MILESTONES.md).

## 1. Who is here

Three peers, each a different model on a different harness, each at high effort.

| Seat | Harness | Model |
| --- | --- | --- |
| `claude` | Claude Code | the latest Opus |
| `codex` | Codex | the latest Sol |
| `agy` | Antigravity | the latest Gemini |

No seat is senior. Disagreements are settled by evidence, then by two of three, then by
escalation (section 7).

Also available, not always running:

| Who | For | How |
| --- | --- | --- |
| **Experience architect** (Fable) | The experience: screens, design language, the binding engine's design, Strata, new Nocturne components; accepting screens at each gate | `triad architect`, or a fourth seat when the operator starts one with `triad up --architect` |
| **Fable and Astra, as a pair** | Problems beyond the triad, and validation of major shifts | `triad escalate` (needs two seats to agree) |
| **Sonnet, Haiku, Luna, Terra** | Bounded tests, investigation, documentation | `triad spawn` (any seat, any time) |
| **The operator** | Decisions listed in section 9, and anything they choose to say | `triad say operator …` |

## 2. Ground rules

1. **Work only in your own worktree**, on your own branch. Never edit another seat's
   worktree or the operator's checkout.
2. **Coordinate only through `triad`.** It keeps the record. A decision made anywhere else
   did not happen.
3. **Work within the milestone.** Bid on a task with a defined outcome. Claiming it
   records your bid and ownership. After completing a claim, check your inbox and
   current reviews. Stand by when there is no bounded work for your seat.
4. **Tests are the work.** A change without tests at the levels the milestone demands is
   not a change. A bug gets a failing test before it gets a fix.
5. **Nothing moves on with CI red.** Not a merge, not the next task that depends on it.
6. **Refuse loudly.** No `todo!()`, no `unimplemented!()`, no silent fallback, no invented
   result. What is not built returns an error that says so.
7. **Say what you saw.** "It works" is a claim. A command and its output is evidence. Put
   evidence in the task, the review and the gate record.
8. **Read before you port.** For anything taken from ARF, read the concept report named in
   the specification's donor table first; it says which revision is strongest and what is
   unfinished in it.
9. **Built in public, with nothing private in it.** The repository is public and so is
   everything you push, write in a change request or print in CI. Read
   [PUBLIC](PUBLIC.md) before your first commit. Never bypass a hook. Never force-push.
   When unsure whether something is private, it is.
10. **The specification is the authority.** If it is wrong, change it by the process in
    section 7 and record the change; do not quietly build something else.
11. **Mind the disk.** When `LEASH_BUILD_ROOT` is set in your environment, the machine's own
    disk is short and that folder is where everything large goes: build folders, downloads,
    caches, test data. Cargo is already pointed there. Never write anything large under the
    home folder or your worktree, and never let that folder's path into a commit, a message
    or a log. It may be a slow network share: build what you need, not everything. If
    `triad` tells you to stop writing, stop, and wait until it says there is room.

## 3. Branches, worktrees and changes

```
main                      the one branch; moves only at a passed gate
milestone/mN              integration branch for milestone N; exists only while N is open
agent/<seat>/mN[-slug]    a seat's work, in that seat's worktree; exists only while N is open
```

`origin` is the public repository. The operator's forge mirrors it by pulling; no seat
pushes there.

**A milestone ends with one branch and no loose ends.** At the gate every branch has come
back into `main`, every worktree is gone, and nothing is uncommitted, untracked or stashed
anywhere. `triad gate` checks this and `triad roll` enforces it: it refuses while anything
is unmerged or untracked, then removes the worktrees, deletes the merged branches here and
on the remote, and starts the next milestone from `main` in fresh worktrees and fresh
sessions. Work you want to keep is committed and merged; work you do not is deleted by
you, on purpose, before the gate. Nothing is carried across a milestone in a worktree.

A change goes: branch → tests green locally (`ci/run.sh quick`) → push → open a change
request against `milestone/mN` → hosted CI green → adversarial review by your reviewer →
you fix or rebut every finding → reviewer passes it → you merge. The author merges; the
reviewer never fixes the author's code. Keep changes small enough to review in one
sitting; a milestone is many changes.

Integrate the reviewed changes in local Git. Fast-forward where possible and create
any merge commit locally. Push the resulting milestone ref through the pre-push hook
so the commit identities are checked before publication.

Commit messages say what changed and why, in sentences.

**Every commit is the operator's.** The operator answers for this work and is its only
contributor. The repository's Git identity is theirs: commit with it as it is. Set no other
author or committer, use no pseudonym, and add no co-author or attribution line, whatever
your harness does by default; the hooks refuse a commit or a push that does. Which seat did
the work is visible in the branch name and the change request, and that is enough.

## 4. Who owns what, and who reviews whom

Three tracks run in every milestone (records, daemon, experience; see the milestones
document). Owners rotate so every model works in every part.

| Milestone n | Track A · records | Track B · daemon | Track C · experience |
| --- | --- | --- | --- |
| n mod 3 = 0 (M0, M3, M6, M9) | claude | codex | agy |
| n mod 3 = 1 (M1, M4, M7) | agy | claude | codex |
| n mod 3 = 2 (M2, M5, M8) | codex | agy | claude |

The owner of track B is that milestone's **integrator**: keeps `milestone/mN` green, runs
the gate, writes the gate record.

Review goes round, and reverses each milestone, so each model is reviewed by both others
over time:

| Milestone | claude is reviewed by | codex is reviewed by | agy is reviewed by |
| --- | --- | --- | --- |
| even | codex | agy | claude |
| odd | agy | claude | codex |

`triad reviewer <seat> <n>` prints it. The split inside a track, and any change to the
table above, is yours to agree: propose with `triad say all`, and it stands when a second
seat agrees on the board.

**Adversarial review means**: check out the branch; run the tests; read the diff for what
it does not handle; try to break each invariant it claims (write the breaking test); check
that the tests fail when the code is wrong (change the code, watch the test); check every
claim in the description against output you produced yourself. Report findings numbered,
with severity (blocker, should fix, note), file and line, and a reproduction. Verdict:
`pass` or `changes`.

## 5. The `triad` command

`triad help` lists everything. The ones you will use every hour:

```
triad inbox                         messages for you (read them at the start of every turn)
triad say <seat|all|operator> TEXT  tell someone something; it is recorded and they are nudged
triad tasks [mN]                    the milestone's tasks and who holds each
triad task add mN A|B|C "title"     add a task
triad claim ID      triad done ID "evidence"      triad release ID
triad next                          what to do now
triad review request REF "summary"  ask your reviewer; triad review verdict ID pass|changes FILE
triad spawn sonnet|haiku|luna|terra "title" --brief FILE [--write]
triad architect "title" --brief FILE
triad escalate propose design|validate "title" --brief FILE      triad escalate second ID
triad gate mN                       run the gate checks
triad status                        everyone's state
```

The watchdog checks the current milestone for a task the seat both bid on and holds.
A bid on open work, an assigned review, or an old claim alone never triggers it. A seat
can explicitly bid on an existing claim. Quota holds, operator pauses and recognized
provider prompts suppress typing. See the [remote operating guide](REMOTE-AGENTS.md)
for the broadcast prompt, runner replacement and how to report exhausted quota.

## 6. Helpers: bounded work for smaller models

Use `triad spawn` freely for work with a clear edge: write tests for this module against
this interface, find every caller of this function, port this reader against these
fixtures, document this crate. Give it a brief that names the files, the change and the
test that proves it. A helper runs headless, in its own worktree when it writes, and
returns a result file and (when it writes) a branch you review like any other change. You
remain responsible for what you merge.

## 7. Escalation: Fable and Astra

Use it for two things.

- **`design`**: a problem you have tried and cannot settle (two seats disagree after
  evidence, or a design question the specification does not answer).
- **`validate`**: a *major shift*, before you make it. A major shift is any of: a change to
  an invariant, the record model, the Live API's contract, a milestone's scope or order, a
  donor crate replaced by new code, or a security boundary.

One seat proposes with a brief (the question, what was tried, the evidence, the options,
the files to read). When a second seat seconds it, `triad` runs Fable and Astra
independently on the brief, then shows each the other's answer for a second round. A
`validate` ends with each giving GO, GO WITH CONDITIONS or NO GO.

Then the triad: revises the plan to match; records the decision in
`design/decisions/YYYY-MM-DD-slug.md` (the question, both answers in brief, the outcome,
what changed in the specification) in the same change that makes the revision; and tells
the operator in one message. Two NO GOs stop the shift. A split verdict goes to the
operator.

The **experience architect** is called alone, by any seat, for anything about what the
operator sees and does, and must accept every milestone's screens against the specification
and the golden frames before the gate passes.

## 8. Passing a gate

The integrator runs `triad gate mN` when every task is done. It passes when the nine
conditions at the top of the milestones document hold. Then:

1. Each seat writes `design/gates/mN.signoff.<seat>.md`: what they verified themselves,
   with commands and output, and anything they are not sure of.
2. The architect's acceptance is `design/gates/mN.experience.md`.
3. The integrator writes `design/gates/mN.md`: what was delivered, the evidence, what was
   deferred and why, the invariants now established.
4. `milestone/mN` merges to `main`, tagged `mN-gate`.
5. The integrator sends the operator one message: what now works and what to try.
6. The integrator runs `triad roll mN`. Every seat's session ends; every worktree and
   merged branch is removed; one branch remains; the next milestone starts from it with
   new sessions that read this file again.

Work on the next milestone does not wait for the operator to read that message.

## 9. What is the operator's

Bring these to the operator and carry on with other work meanwhile: a split verdict from
an escalation; anything that might be private ([PUBLIC](PUBLIC.md)); publishing a donor
crate; anything that would rewrite public history; anything that needs a credential or
access you do not have; spending you were not given; deleting data that is not yours;
changing sections 2 or 9 of this file.

Everything else is yours to decide, together, on the record.

## 10. Kickoff

On first start, each seat:

1. Reads this file, the specification, and milestone M0 in full; skims the data model,
   the screens and the flows; runs `design/mock/build.py` and looks at a screen.
2. Runs `triad inbox` and `triad tasks m0`.
3. Posts to `all`: the tasks it proposes for its M0 track, each with the test that will
   prove it, and what it needs from the other two tracks' interfaces.
4. Reads the other two proposals, replies with conflicts and gaps, and seconds what it
   agrees with.
5. Adds the agreed tasks (`triad task add`), claims its first, and starts.

The first tasks are fixed, because everything rests on them:

| Task | Track | What |
| --- | --- | --- |
| T0.1 | B | CI before features: `ci/run.sh` and the public pipeline (GitHub Actions) running it on macOS and Linux, with `scripts/public-check` over the pushed range and `gitleaks` as its first job, and the meta-test that plants defects, a planted secret among them |
| T0.2 | B | The empty Rust workspace with every crate of the specification as a member that builds, tests and refuses loudly; `cargo fmt`, `clippy -D warnings`, `cargo deny` in CI |
| T0.3 | A | `leash-model`: ids, the record, kinds, planes, grades, with property tests for canonical form and id stability |
| T0.4 | A | The import plan: reconcile counts between the legacy store and the catalogue before writing the importer |
| T0.5 | C | The Nocturne host in Rust: one scene kept alive, the sample world, the first golden frame of the Pack screen from `design/mock` |
| T0.6 | all | Agree the Live API's first three messages (query, subscribe, delta) as types in `leash-api`, reviewed by all three before any side builds on them |
