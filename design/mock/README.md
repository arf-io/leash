# Leash mock screens

Seventeen screens of the Leash design, each a real Nocturne SDK 2 scene document built from
stock components, with sample data and motion. They are the executable form of
[the screens document](../SCREENS.md) and the fixtures for the front end's golden-frame
tests. Every name, hash, path and cost in them is invented.

## See them

| How | Command |
| --- | --- |
| **Moving, in a browser** | open [`../book/index.html`](../book/index.html) |
| **Live, in this terminal, at Nocturne's frame rate** | `design/mock/play` (first run builds an optimized SDK and the player, about a minute) |
| **In the Nocturne Studio**, to edit | `design/mock/"Open in Studio.command"` or `… 04` for one screen |
| **In a browser, served by Nocturne's own web host** | `design/mock/play 01 --serve` |
| **Without building anything** | `python3 design/mock/play.py` (about five frames a second) |

In the player: `n` `p` or the arrows change screen, digits jump (`1`…`9`, `0` for 10), `r`
plays a screen's arrival again, `ctrl-q` quits. Resize the terminal and the Pack screen
re-arranges itself: its layout is reactive, from 80 × 25 up.

## The screens

| File | Screen | Shows |
| --- | --- | --- |
| `01-pack` | Pack | The Score (one lane an agent), the moment under the cursor, the hold strip, the standing lens. **Reactive**: also rendered at 84 × 26 and 124 × 38 |
| `02-agent` | Agent | One agent's firehose as feeds: MIND, HANDS, WORLD, terminal, plan, linked |
| `03-lens` | Lens | A tool call and every file it changed, risen over the feeds |
| `04-file` | File story | Every version, both diffs, who wrote the lines on disk now |
| `05-hold` | Hold | The decision card, over the Pack screen, with its band of heat |
| `06-chief` | Chief | The chief of staff: conversation and brief, delegation, mandate |
| `07-launch` | Launch | Five choices, and exactly what will run |
| `08-proof` | Proof | The trace from mandate to ledger, verification, limits |
| `09-wire` | Wire | Routes, exchanges, original against forwarded |
| `10-rules` | Rules | Rule pack, breakers, authority, decisions |
| `11-table` | Table | Multi-player: people and agents, the party line, claims, the agent's view |
| `12-hosts` | Hosts | Hosts and coverage, the ledger topology, enrolment |
| `13-models` | Models | The harness × backend matrix, graded |
| `14-memory` | Memory | Pack memory by level, context packs |
| `15-git` | Git | Rails in agent hues, proposals and their gates |
| `16-strata` | Strata | The 3D view: five planes, lanes, threads, the wall of now |
| `17-motion` | Motion | The motion vocabulary: text transitions, materials, stages |

## How they are made

```
leashkit.py     the design tokens (palette, sigils, marks, grades) and scene builders
world.py        the sample world: one pack, three hosts, one afternoon
chrome.py       the frame every screen shares, and the rising sheet
sNN_name.py     one screen each; its docstring is the screen's purpose
build.py        writes scenes/*.json, render/*.png, and with flags the rest
player/         leash-play: one live scene, in C on the SDK's app kit
```

```sh
python3 design/mock/build.py                          # every screen, settled
python3 design/mock/build.py 16 --times 0,900,4500    # one screen at three moments
python3 design/mock/build.py 01 --sizes 84x26,124x38  # the reactive screen at other sizes
python3 design/mock/build.py --animate --book         # moving pictures and the gallery page
python3 design/mock/build.py --studio                 # Studio projects in studio/
```

Needs the Nocturne SDK 2 source tree (`NOCTURNE`; by default `~/nocturne-sdk` or a checkout inside it) and
Pillow. The scene runner is built into `.build/` on first use.

## What they prove

- Every screen in the design can be built from the SDK's stock vocabulary today. Where a
  screen wants more, the gap is listed in
  [NOCTURNE-CONTRIBUTIONS](../NOCTURNE-CONTRIBUTIONS.md) with what the mock does instead.
- Reactive layout works inside the scene document: `/view/columns` and `/view/rows` are
  scene values the host writes, and guarded style rules fold panels. See `Scene.react` in
  `leashkit.py` and its use in `s01_pack.py`.
- The 3D view is one stock `model-view` (planes and lanes as lines, records as points, the
  wall of now as a mesh) over a stock starfield.
- Frame cost with an optimized SDK at 160 × 48 on the machine they were built on: 7 to 8 ms
  for the 2D screens, 22 ms for Strata.

## What they are not

They are pictures that move, not the product. They hold no state, read no data and answer
only the keys the stock components answer. The scene documents, the tokens and the sample
world carry over into `leash-ui` and `leash-testkit`; the Python that writes them does not.
