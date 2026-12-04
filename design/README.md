# Leash design

The plan for what Leash becomes: one place to see, steer and hold to account any agent, on
any harness, with any model, on any host. Written 2026-12-03 by the experience architect.

Start with the pictures, then the specification.

| Read | For |
| --- | --- |
| [**The screens, moving**](book/index.html) | Seventeen mock screens in a browser. `design/mock/play` runs them live in a terminal |
| [**SPEC**](SPEC.md) | What Leash is, the principles, the architecture, the experience rules, the invariants, the donors |
| [SCREENS](SCREENS.md) | Each screen: what it is for, what is on it, what can be done, how it folds |
| [DATA-MODEL](DATA-MODEL.md) | Records, entities, attribution, storage, bringing the existing history in |
| [FLOWS](FLOWS.md) | Data flow, screen flow and user flows, as diagrams |
| [MILESTONES](MILESTONES.md) | Ten milestones, each complete, with what must be shown at its gate |
| [TRIAD](TRIAD.md) | How the three agents build it: seats, rotation, review, escalation, gates |
| [REMOTE-AGENTS](REMOTE-AGENTS.md) | Launch the team or an individual agent, broadcast, hand off a branch and manage idle seats |
| [PUBLIC](PUBLIC.md) | Building in public with nothing private in it: the seed, the checks, what to do when something gets out |
| [NOCTURNE-CONTRIBUTIONS](NOCTURNE-CONTRIBUTIONS.md) | What Leash needs from the SDK and gives back |
| [ARCHITECT-NOTES](ARCHITECT-NOTES.md) | For the experience architect's seat: hosting Nocturne from Rust, the binding engine, golden frames, what the mocks taught |
| [mock/](mock/README.md) | The scene documents, the tokens, the sample world, the player |

## In one page

- **One graph.** Everything Leash captures is a record that keeps its original bytes.
  Sessions, tool calls, file versions and decisions are derived from records and point at
  each other in every direction. Any object leads to every related object.
- **Five planes.** A record sits at one distance from intent: INTENT, MIND, HANDS, WORLD,
  PROOF. On the 2D desk a plane is a feed. In 3D Strata the planes are stacked, and a
  causal chain is a thread falling through them.
- **Four channels.** Hue is who, shape is what, finish is how sure, motion is unsettled.
- **Three grades of control.** Owned, wrapped, observed; named on every screen.
- **Six grades of evidence.** Observed, held, signed, witnessed; gap and failed.
- **One table.** Operators and agents are players with seats, cursors, claims and a voice.
- **Rules.** Signed rule packs, seven dispositions, holds answered with a signed decision,
  six breakers, and a chief of staff bound by a mandate the daemon enforces.
- **Reactive.** State arrives by subscription; layout follows the window from 80 × 25 up.
- **Rust**, on the Nocturne SDK, reusing the interposer, ledger, policy, cells and vault
  from ARF as code.

## Starting the build

Leash is built in public. The public repository starts from a seed: one commit holding
only what was written to be public, checked before it exists.

```sh
scripts/triad seed ~/leash     # from the private checkout: make the seed; pushes nothing
#   read it; choose a licence; create the public repository; push; set up the mirror
cd ~/leash
scripts/triad up --dry-run     # the models, the worktrees, the exact commands; starts nothing
scripts/triad up               # Claude (Opus), Codex (Sol), Antigravity (Gemini), high effort
scripts/triad up --architect   # the same, with the experience architect (Fable) as a fourth seat
scripts/triad attach           # watch; scripts/triad status for a summary
```

Every commit is the operator's, made through hooks that refuse anything private.
Each milestone ends with one branch, no worktrees and nothing untracked; `triad roll`
enforces it and starts the next.

## Status of this package

| Part | State |
| --- | --- |
| Specification, data model, screens, flows, milestones, protocol | Draft 1, for the operator's review |
| Mock screens | Built and rendered; open in the Studio; play live |
| `scripts/triad` | Written and exercised without starting agents: model resolution, the dry run, the board (tasks, messages, reviews, rotation, gate checks), the seed, and a whole milestone rolled in a throwaway repository. A live start has not been run |
| `scripts/public-check` | Written and exercised: the seed passes it; a planted home path and host name were refused by the commit hook |
| Decisions for the operator | [SPEC section 10](SPEC.md#10-decisions-the-operator-should-confirm) |
