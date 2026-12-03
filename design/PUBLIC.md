# Building in public, with nothing private in it

Part of the [specification](SPEC.md) (principle P11, invariant INV-27). Leash is built in
the open: every commit is public as it is made, with public CI. This document says what
that requires, because the agents building it work on a machine full of things that must
never be published.

## 1. Where things live

| Place | What | Who can see |
| --- | --- | --- |
| The public repository, `arf-io/leash` | The design, the code, the tests, CI, every commit and change request | Everyone |
| A mirror on the operator's own forge | The same commits, as a pull mirror of the public repository | The operator's choice |
| The private repository | The first attempt, its history and fixtures, the donor pins (`design/private/`) | The operator |
| The operator's machines | Real agent history, the stores, the denylist, the triad's board and logs | The operator |

Work flows one way: from private to public only through the procedures in section 4, and
never the other way round by accident. The public repository is not a fork or a filtered
copy of the private one. It starts from a **seed**: one commit holding only what was
written to be public.

```sh
scripts/triad seed ~/leash     # makes the seed in a new folder; checks it; pushes nothing
```

The operator reads the seed, chooses a licence, creates the public repository, pushes, and
sets up the mirror. Only then does `triad up` run, from the new folder.

## 2. What must never be published

| Kind | Examples |
| --- | --- |
| Secrets | Keys, tokens, passwords, cookies, session files, anything from a vault or a harness's login store |
| The operator's systems | Host names, internal domains and addresses, volume and folder names, user names, home paths, forge and tracker addresses |
| Personal information | Names, email addresses, account names, locations, anything about a person. The one exception is deliberate: the operator's public commit identity, on the commits |
| Real agent history | Transcripts, prompts, tool output, file contents, counts and samples from the operator's stores |
| Other people's material | Anything from a private repository that the operator has not approved for publication |

It must not appear in a file, a file name, a commit message, an author or committer field,
a branch or tag name, a change request's title, description or comments, an issue, a CI
log, or a build artifact. "It is only in a test" and "it is only in a log" are the two
usual ways it gets out.

## 3. The controls

No single one is trusted. Each catches what another misses.

| Control | Where | Catches |
| --- | --- | --- |
| **The seed** | Once | The private history and everything in the working tree that was never meant to be public |
| **`scripts/public-check`** as `pre-commit`, `commit-msg` and `pre-push` hooks | Every seat's worktree, before a commit exists and again before it leaves | Secrets, home and volume paths, private addresses, unlisted email addresses, risky file names, large binaries, and every term on the private denylist |
| **The private denylist** | `~/.config/leash/public-denylist`, on the operator's machines only | Whatever is specific to this operator: names, hosts, domains. A finding names the line number of the term, never the term |
| **One contributor** | `.public-identities` in the repository; the `commit-msg` hook | A commit whose author or committer is anyone but the operator, and any co-author or attribution line. The operator answers for this work and is its only contributor: every seat commits as the operator, under the operator's own public commit identity, with no pseudonym. Which seat did the work shows in the branch name and the change request |
| **`gitleaks`** | In the hooks when installed, and always in CI | Secret patterns the built-in rules do not know |
| **CI** | Every push and change request | The generic checks again, over the whole range, on a machine that has no denylist and no secrets to leak |
| **Synthetic fixtures only** | `leash-testkit` | Real history entering as test data |
| **Quiet tests** | CI | Tests that print the environment, absolute paths or host names fail the lint |
| **No secrets in CI** | The repository's settings | CI needs none. Nothing is deployed from it. Change requests from forks get no token with write access |
| **Review** | Every change | The reviewer checks the diff, the message and the description for anything in section 2, as a named step |

`triad up` refuses to start in the public repository when the denylist is missing or the
hooks are not installed. A hook is never bypassed (`--no-verify` is forbidden); a false
finding is fixed by an entry in `.public-allow`, which is public and reviewed.

## 4. Bringing something across

### 4.1 Code from a private donor

Vendoring a crate publishes it. So each import is deliberate:

1. The operator approves the crate by name. Until then it is referenced, not copied.
2. Copy the files at the pinned revision, **without history**, into `vendor/`.
3. Run `scripts/public-check` on them with the denylist. Doc comments and tests in donor
   code often hold dated observations with paths, hosts and account names: remove them.
4. Record in `vendor/DONORS.lock` the crate, a content hash and the date. Not the private
   repository's address, and not the revision if the operator prefers that private.
5. The import is one change request, reviewed like any other, with the check's output.

### 4.2 Behaviour from the first attempt

The readers, the vault and the audit recorder are rebuilt in the public repository from
their behaviour, not copied. A seat may read the private code to learn what a harness's
files look like. It may not paste from it, and it may not copy a fixture.

### 4.3 Fixtures

Every fixture is made by a generator in `leash-testkit` from the sample world, or written
by hand with invented content. A fixture that reproduces a harness's file format is built
from that format's structure, never from a real file with the text replaced: replaced text
leaves real ids, times, paths and sizes behind.

### 4.4 Tests against real history

Some gates need the real thing: the import must reconcile with what the operator actually
has. Those tests are marked `local`, run only on the operator's machine, never in CI, and
write their evidence to a private note beside the board, not to `design/gates/`. The
public gate record says that the local checks passed and on what date, and nothing else
about them.

## 5. When something gets out anyway

Assume it will, once. Then, in this order:

1. **Stop.** Every seat stops pushing. `triad say all` says why, without repeating the
   thing itself.
2. **Tell the operator at once**, with where it is (commit, file, line) and not what it is.
3. **A secret is rotated first**, before any history is rewritten. Rewriting does not
   un-publish; forks, caches and mirrors keep copies.
4. The operator decides whether to rewrite public history. If so it is done once, by the
   operator, and every seat re-clones.
5. The mirror on the operator's forge is corrected the same way.
6. **A regression test** goes into `public-check` for that kind of thing, and the term
   goes onto the denylist.
7. The decision record says what class of thing it was and what changed, not the thing.

## 6. What the seats must do differently because of this

- Write commit messages and change-request text as if on the front page. No paths outside
  the repository, no host names, no "on my machine at …", no pasted tool output that has
  not been read line by line.
- Refer to the operator as "the operator". Refer to hosts by role: home, build, bench.
- Every commit is the operator's. The repository's Git identity is theirs; leave it alone.
  Set no other author or committer, and add no co-author or attribution line: the operator
  answers for this work and is its only contributor. The hooks refuse anything else.
- Keep the board, the logs, helper results and escalation answers where they are: on the
  operator's machine. A decision record that goes into the repository is written fresh,
  for the public, from them.
- When unsure whether something is private, it is. Ask the operator; do other work
  meanwhile.
