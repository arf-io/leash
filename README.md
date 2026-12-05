# Leash

One place to see, steer and hold to account any coding agent: on any harness, with any
model, on any host. Built in the open, by agents, from a written design.

- [The design](design/README.md): specification, screens, data model, flows, milestones.
- [The screens, moving](design/book/index.html), and `design/mock/play` to run them live.
- [How it is being built](design/TRIAD.md), and [what is never published](design/PUBLIC.md).

M0 is the spine: `leash --sample` opens the Pack and Agent screens on your terminal,
drawn from a sample world; the live path exists and waits on the daemon's first release.
The milestones say what comes next, and in what order.

## Building

macOS or Linux, in a terminal, in order:

```sh
brew install cmake llvm rust        # macOS; on Linux: cmake, clang/libclang, rustup
git clone https://github.com/arf-io/leash.git && cd leash
scripts/nocturne-sdk.sh install ~/nocturne-prefix
export NOCTURNE_SDK_PREFIX=~/nocturne-prefix
export LIBCLANG_PATH="$(brew --prefix llvm)/lib"   # or your libclang directory
cargo build -p leash-cli
./target/debug/leash --sample
```

Keys: `1` pack · `2` agent · `ctrl-q` quit. The screens adapt to the terminal's size and
colour. `design/mock/play` shows the full set of designed screens the same way.

## Licence

None yet. This is a prototype, published so that it can be built in the open. Until a
licence is published here, all rights are reserved and it is **not for commercial use**.
The licence will be chosen when the first version is finished.
