# Leash

One place to see, steer and hold to account any coding agent: on any harness, with any
model, on any host. Built in the open, by agents, from a written design.

- [The design](design/README.md): specification, screens, data model, flows, milestones.
- [The screens, moving](design/book/index.html), and `design/mock/play` to run them live.
- [How it is being built](design/TRIAD.md), and [what is never published](design/PUBLIC.md).

M0 opens the Pack and Agent screens in your terminal. Run `leash` to connect to
the local daemon or open the labeled sample world if the daemon is absent.
Use `leash --sample` to choose the sample world explicitly.
The milestones say what comes next, and in what order.

## Building

From the repository root, run the build script for the full workspace.

```sh
scripts/build --release -j 16
```

The script installs and caches the pinned Release Nocturne SDK, finds libclang,
and runs Cargo with the options you pass in. Leave `NOCTURNE_SDK_PREFIX` unset
for automatic setup. Use `scripts/build` for a debug build or
`scripts/build --release -p leash-cli` to build only the terminal app.
Use `ci/run.sh build --release` to build the workspace with all features as CI does.

On macOS or Linux, install Rust, Git, Python 3, CMake, Clang and libclang.
Use `brew install cmake llvm rust` on macOS or install `cmake`, `clang` and
`libclang-dev` alongside Rust on Debian or Ubuntu.

Run `./target/release/leash --sample` to open the sample world after a release build.
If you set `CARGO_TARGET_DIR`, look under that directory for the binary.
Press `1` for Pack, `2` for Agent and `q` to quit. The screens adapt to
the terminal's size and colour. `design/mock/play` opens the full set of
designed screens.

Set `LEASH_BUILD_ROOT` to choose the SDK cache location. If you already installed
a Release SDK, `NOCTURNE_SDK_PREFIX` can point to its installation directory,
the directory containing `include/nocturne` and `lib` or `lib64`. To bypass an
old setting, run `env -u NOCTURNE_SDK_PREFIX scripts/build --release`.

If you need to invoke Cargo directly, run it through the SDK setup command.

```sh
scripts/nocturne-sdk.sh exec cargo build --release -j 16
```

## Local daemon

Run `./target/release/leashd` with `LEASH_DATABASE_URL` pointing to an existing
PostgreSQL database and `LEASH_CUSTODY_DIR` pointing to the custody directory.
Both programs find `live.sock` in `$XDG_RUNTIME_DIR/leash` or, when XDG is unset,
in `/tmp/leash-<uid>`. Set `LEASH_RUNTIME_DIR` on both to use another private
directory on a local filesystem. `LEASH_PACK_NAME` sets the name shown for the
daemon's pack and defaults to `history`.

To enable legacy capture, set `LEASH_COLLECTOR` to the installed collector executable
and `LEASH_COLLECTOR_READ_HOST` to the original read-host name used for imports.
`LEASH_COLLECTOR_OPTIONS` accepts a JSON object for collector options such as `harness`
and `budget`. The daemon supplies the source positions from PostgreSQL.

## Working with recorded history

With the daemon running, `leash search WORDS` returns matching record IDs.
Use `leash links RECORD` to follow the record's stored references in either
direction. `leash effects TOOL_CALL_ID` lists file observations and the records
that connect them to the call. `leash file FILE_ID` lists versions in capture-time
order and shows the basis for attributing each one. A unique, completed tool
window can connect an audited write to its recorded session even when the call
never named the file. Overlapping candidates remain ambiguous.

For vector search, install pgvector on the database server and choose a local
word2vec text model (`.vec`, up to 2,000 dimensions). Run
`leash index-vectors MODEL.vec` with `LEASH_DATABASE_URL` set. Rerun it after
importing more history. Then `leash search --vector MODEL.vec WORDS` ranks the
eligible records by cosine similarity. Leash averages the model's word vectors
locally. A digest identifies the model, so results from different vocabularies
stay separate. Withheld records and raw bytes stay out of the vector index.
To include meaning matches in the terminal, start `leashd` with
`LEASH_EMBEDDING_MODEL` pointing to the indexed model. Press `/` and enter a
phrase. Text matches appear first. Additional meaning matches show a preview,
and Enter opens the record. Search reports when only text results are available.
If you replace the model file at that path, index the new model. The daemon
loads the replacement on the next meaning search.

In the Pack, use `j` and `k` to choose an agent and press `2` to see its current
session. The Agent screen subscribes to its Mind, Hands and World feeds. Use
`[` and `]` to change feeds and `j` and `k` to select a record. The Linked shelf
shows the selected record's incoming and outgoing references.

Press `f` on Agent to open the active feed. Inside the feed, `f` toggles a
filter for the selected record's kind, `d` switches between a one-line entry and
its summary, and `x` opens the record's displayable text. Protected content
shows its withheld byte count. The Terminal shelf shows recorded terminal events.

Press Space on a selected record to open its Lens, or `6` to inspect its proof.
Use `3` to browse files, `4` to browse recorded Git events, and `/` to search
recorded text. In these views `j` and `k` select a row, Enter follows its link,
and `b` returns to the previous selection. A file's story includes links to
version comparisons when it has multiple held versions.

`leash import-git WORKTREE [REVISION]` adds a local commit to the Git view.
It records the commit, tree, parents, and paths changed against the first parent.
It also records local branches pointing at the commit when the import runs.
For each changed regular file whose latest watched version is at most 8 MiB,
Leash hashes those held bytes with Git and links the matching observation.
Open the commit's Lens to follow those links, or press `x` for its changed paths.

Press `0` in the terminal to open Strata. Time runs left to right, agent lanes
front to back, and the five planes top to bottom. Use `j` and `k` to select a
record and `[` and `]` to filter by plane. Below 100 columns or 30 rows the
same records appear as a flat feed. Press `1` to return to the Pack.

To record versions of selected local files, set `LEASH_WATCH_FILES` to a
colon-separated list of absolute file paths and set `LEASH_HOST_ID` to the
host's Leash ID before starting `leashd`. The watcher records its observations
and names the gap when it cannot identify the writer.

In File story, a held version names its harness when the matching write has
session evidence. Select the writer to open its feed. When the audit also
identifies a specific tool call, select “Files changed by this tool call” to
see its other writes, including paths absent from the tool arguments.
Select a file's story in that list to see its other writers. Each observation
keeps its own Lens and recorded operation.

Use `leash export RECORD DESTINATION` to write a held version to a new file.
`leash restore RECORD DESTINATION` holds the current bytes before replacing the
file. Both commands use the daemon's local `LEASH_CUSTODY_DIR`.

Use `leash import-transcript HARNESS SOURCE` to import a native transcript. For
live capture, set `LEASH_TRANSCRIPTS` before starting `leashd`, for example
`[{"harness":"hermes","path":"/data/hermes/state.db"}]`. Both modes use
`LEASH_DATABASE_URL`, `LEASH_CUSTODY_DIR`, and `LEASH_HOST_ID`. The daemon
checks configured sources for changes and retries failed reads. Restarting it
reconciles the same sources against the records already in the database.

| Harness | Source |
| --- | --- |
| `codex`, `claude` | Session JSONL file |
| `hermes`, `opencode` | SQLite database |
| `fx` | Directory containing `sessions` and `history.jsonl` |
| `cline` | Session manifest alongside its `.messages.json` file |
| `gemini` | Session JSON or JSONL file |
| `aider` | Markdown chat history |
| `agy` | Directory containing the conversation databases |

Use `leash import-audit JOURNAL.jsonl` to import normalized OS audit records.
The journal supplies the operation, event time, process and session information.
Records with both a device and inode link to that file's identity. The journal
line remains in custody as evidence of the operation.

Use `leash import-backups TRANSCRIPT FILE_HISTORY_ROOT` to import Claude's
before-edit file versions. Each backup stays linked to its session. The backup
name resolves within that session's directory, and an absent file before
creation is recorded separately from a missing backup.

Use `leash import-vault ROOT` to read a previous vault's SQLite version history
and chunk directory. Set the same three variables as for a transcript import.
Leash checks each reconstructed version against the original whole-file digest.
The file story links versions the vault observed at the same path and inode.
A gap records missing bytes or an unknown writer.

To join an existing `leash-history` archive to custody, set
`LEASH_CUSTODY_DIR` and run `leash import-archive SOURCE_ROOT MANIFEST_SHA256`.
The command checks each file against the original manifest, reuses chunks
already held, and prints the blob ID and historical path for each file.

## Licence

None yet. This is a prototype, published so that it can be built in the open. Until a
licence is published here, all rights are reserved and it is **not for commercial use**.
The licence will be chosen when the first version is finished.
