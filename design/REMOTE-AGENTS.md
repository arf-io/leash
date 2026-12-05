# Running Leash agents over SSH

A workstation supplies the keyboard and display. One Linux VM runs the harnesses and
builds. Its project disk holds the working copies. Reconnecting from another terminal
reaches the same processes through SSH and tmux. The commands below assume the
operator's SSH client tools are installed. The repository entry point on the team host
is `scripts/triad`. The private deployment runbook is beside the team board, at
`$TRIAD_HOME/deployment.md` (the default state directory is `~/.local/state/leash-triad`).

## Run the team

Run `leash-triad` on a configured client. It starts the session if needed and attaches.
Window 0 is the operator console. The upper pane shows board events and replies. Type
a line at the lower `all>` prompt and press Enter to broadcast. Type `/inbox` to read
full replies. From another shell, use the following commands.

```sh
leash-triad status
leash-triad say all "Report your current claim and the next test."
leash-triad say codex "Please review the build change."
leash-triad inbox --peek
```

A broadcast writes a separate inbox entry for each participating seat. Recognition of
a trust, sign-in or quota screen suppresses keyboard notifications while preserving
the message. An agent can read it later with `triad inbox`. An inbox entry confirms
delivery to the board. A reply from the seat confirms the agent read it.

Press **Ctrl-B**, then **W** to select a window. Press **Ctrl-B**, then **D** to detach.
The three working seats are named `claude`, `codex` and `agy`. The optional fourth
seat, `fable`, runs the Claude architect. The team shares one Unix account and one Git
object database. Each seat has its own linked worktree, branch, build target and inbox.
For a handoff, commit in your worktree and send the branch, commit and test command
through the board. The recipient can inspect it with `git show`, then merge or
cherry-pick after review. Uncommitted edits are local to their worktree.

## Work, quota and runner changes

Use `triad bid ID` from a seat to express interest in a current task.
`triad claim ID` both bids and takes an open task. The watchdog can remind a seat
only while it owns a claimed task in the current milestone and has bid on that task.
A seat with a claim carried over from an older board can opt in with `triad bid ID`.
A completed or released task stops qualifying.

Provider CLIs expose different quota screens. The watchdog recognizes common limit
messages on the visible pane. For a limit reported elsewhere, record a hold explicitly.
It persists until the operator or seat clears it, or the operator replaces the runner.

```sh
leash-triad availability codex quota
leash-triad availability codex ready
leash-triad availability agy paused
```

To switch the program in one working seat, use its **seat name** first and the
**replacement harness** second. The optional third argument selects a model.

```sh
leash-triad replace codex claude sonnet
leash-triad replace codex agy
leash-triad replace codex codex
```

Replacement terminates the program currently in that seat's pane and starts a fresh
conversation in the same worktree. Save any in-flight operation first. Files, branch,
claims and inbox follow the seat. The incoming runner bids on inherited claims before reminders resume. Provider chat history stays with the provider. The
choice persists across restarts. Fable stays on its dedicated Claude architect runner.
For another installed CLI, use `leash-triad replace SEAT --exec /absolute/path` with
an executable launcher in the VM. It receives the seat's working directory and the
variables `TRIAD_SEAT`, `TRIAD_HOME`, and `TRIAD_KICKOFF` (the brief file).
A custom launcher should consume its board inbox. Automatic keystrokes are limited
to the built-in harnesses.

`scripts/triad-hermes` starts an installed Hermes CLI on an OpenAI-compatible provider.
A host-local wrapper exports `TRIAD_HERMES_BASE_URL` and `TRIAD_HERMES_MODEL` and then
executes the launcher. Register the wrapper's absolute path with `replace --exec`.
Set `TRIAD_HERMES_REPO` to use the source checkout's `scripts/run-in-hermes-env hermes`
entry point, or `TRIAD_HERMES_BIN` for a standalone executable. Set
`TRIAD_HERMES_CONTEXT_TOKENS` if the endpoint's context limit needs an override.
The launcher seeds the session from `TRIAD_KICKOFF` and writes its provider
configuration to the `hermes` directory under `LEASH_BUILD_ROOT`. Set
`TRIAD_HERMES_HOME` to use a different dedicated Hermes home. To use an existing
named custom provider in that home, set `TRIAD_HERMES_PROVIDER=custom:NAME`. This
mode keeps the existing configuration.
Set `TRIAD_HERMES_MODE=run` for a one-turn smoke test. `TRIAD_HERMES_TOOLSETS` can
select the toolsets for that deployment. `TRIAD_HERMES_TIMEOUT_SECONDS` defaults to
1,800 seconds for a provider request and for the one-turn smoke test.

## Run one agent

In a configured interactive workstation shell, run `codex`, `claude` or `agy` from the
project directory. Each harness has its own guest account, home, login and tmux server.
The first launch imports that checkout's reachable branch history, index, working files
and nonignored untracked files. Later launches reuse the imported copy. Use Git to
exchange subsequent changes. Submodules and unresolved merges need an explicit guest
checkout. Outside a Git checkout the agent opens its default workspace.

```sh
agentvm codex start example
agentvm codex attach example
agentvm codex run example git status
agentvm claude shell review
agentvm agy list
```

Using the same account and named project on either client reaches the same remote
directory. An individual agent has its own clone and cannot see uncommitted changes
in the team's worktrees. Exchange commits through an approved Git remote or a Git
bundle. The team login helper is `leash-triad-auth` on a signed-in client. For an
individual account, complete provider sign-in inside that account's remote session.

## Storage and recovery

Keep project trees, board data and build output on guest storage. Detaching leaves
the work running. The workstation offload worker handles older local checkouts once
their writers close and the quiet period elapses. It verifies contents and metadata,
rechecks open handles and records the cutover before reclaiming local space. Use
`tank-projects list` on the originating workstation to see a deferred tree and its
reason. Stateful history collectors and databases require a coordinated backup and
restore check. Host inventory, mount paths and exclusions belong in the private runbook.

## Bonsai collaboration

Set `TRIAD_HERMES_BASE_URL` to the deployment’s OpenAI-compatible API base, including
`/v1`. The default Bonsai model is `bonsai-2.5-27b-long`. Set `TRIAD_BONSAI_MODEL`
to select another registered ID.

For a bounded design or code question, run
`triad spawn bonsai "title" --brief FILE --wait`. The helper receives the brief as text.
Its answer is saved in the private board job directory. Omit `--wait` for an inbox
notification from a persistent shell. For an interactive seat with local tools, the
operator can run `triad replace agy bonsai` with the Hermes runtime configured as above.
