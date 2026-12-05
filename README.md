# Leash

One place to see, steer and hold to account any coding agent: on any harness, with any
model, on any host. Built in the open, by agents, from a written design.

- [The design](design/README.md): specification, screens, data model, flows, milestones.
- [The screens, moving](design/book/index.html), and `design/mock/play` to run them live.
- [How it is being built](design/TRIAD.md), and [what is never published](design/PUBLIC.md).

M0 opens the Pack and Agent screens in your terminal. Run `leash --sample` for the
sample world, or run `leash` with the daemon configured for live records.
The milestones say what comes next, and in what order.

## Building

On macOS or Linux, install Rust, Git, Python 3, CMake, Clang and libclang.
Use `brew install cmake llvm rust` on macOS or install `cmake`, `clang` and
`libclang-dev` alongside Rust on Debian or Ubuntu.

```sh
scripts/build
./target/debug/leash --sample
```

Use `scripts/build --release` for an optimized binary under `target/release`.
If you set `CARGO_TARGET_DIR`, look under that directory for the binary.
Press `1` for Pack, `2` for Agent and `Ctrl-Q` to quit. The screens adapt to
the terminal's size and colour. `design/mock/play` opens the full set of
designed screens.

Use `ci/run.sh build --release` to build the full workspace. Both build scripts
install and reuse the pinned Release Nocturne SDK and locate libclang. Set
`LEASH_BUILD_ROOT` to select its cache location, or set `NOCTURNE_SDK_PREFIX`
to use an installed Release SDK. For a direct Cargo build, set the prefix first.

```sh
export NOCTURNE_SDK_PREFIX="$(scripts/nocturne-sdk.sh resolve)"
```

## Local daemon

Run `cargo run -p leashd` with `LEASH_DATABASE_URL` pointing to an existing PostgreSQL
database, `LEASH_CUSTODY_DIR` pointing to the custody directory, and `LEASH_RUNTIME_DIR`
pointing to a private directory on a local filesystem. The Live API socket is
`live.sock` in the runtime directory. `LEASH_PACK_NAME` sets the name shown for the
daemon's pack and defaults to `history`.

To enable legacy capture, set `LEASH_COLLECTOR` to the installed collector executable
and `LEASH_COLLECTOR_READ_HOST` to the original read-host name used for imports.
`LEASH_COLLECTOR_OPTIONS` accepts a JSON object for collector options such as `harness`
and `budget`. The daemon supplies the source positions from PostgreSQL.

## Licence

None yet. This is a prototype, published so that it can be built in the open. Until a
licence is published here, all rights are reserved and it is **not for commercial use**.
The licence will be chosen when the first version is finished.
