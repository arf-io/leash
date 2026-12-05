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

## Licence

None yet. This is a prototype, published so that it can be built in the open. Until a
licence is published here, all rights are reserved and it is **not for commercial use**.
The licence will be chosen when the first version is finished.
