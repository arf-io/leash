# Notes for the experience architect's seat

For the fourth seat in M0 (Fable), who leads track C with the seat that owns it. These are
the things learned while making the mock screens that the other documents do not hold,
and a starting design for the front end. Read after [TRIAD](TRIAD.md) and
[SPEC section 5](SPEC.md#5-experience-architecture).

## 1. What you own in M0

- The front-end shell: `leash-ui` hosting Nocturne from Rust, the reactive store, the
  binding engine, the screen loader, size classes.
- `screens/`: the scene documents, their binding maps and their golden frames.
- The token module (palette, sigils, marks, grades) and the sample world in `leash-testkit`.
- Accepting or refusing every screen at the gate (`design/gates/m0.experience.md`).
- The Nocturne contributions M0 needs (C6, C9), offered upstream.

The seat that owns track C implements with you. You design, you review its changes, and
you write code where the design is not yet settled. You do not go quiet between reviews:
`triad next` applies to you.

## 2. Hosting Nocturne from Rust

- The crate is `nocturne` 2.0.0 in the SDK's `bindings/rust`. It builds against an
  installed SDK named by `NOCTURNE_SDK_PREFIX` and generates its `raw` module from the
  installed headers (needs CMake and libclang). Features: `posix-host`, `graph`,
  `spatial`, `simulation`. Leash needs all four.
- **Use an optimized SDK.** The default configuration installs a debug build, several
  times slower. Measured at 160 × 48 with an optimized build: 7 to 8 ms a frame for the 2D
  screens, 22 ms for Strata; 34 ms for Strata at 240 × 70.
- One scene stays alive per screen. Per frame: apply the store's pending commands, advance
  the scene clock, render, present. `design/mock/player/leash_play.c` is the same loop in
  C in 200 lines; port its shape, not its code.
- The app kit (`apps/kit`, `nk_app`) is C and is not installed. Do not depend on it. The
  host loop in Rust uses the binding's POSIX host; the web host comes in M9.
- Input goes to the scene as events; the scene returns intents. Leash maps intents to
  actions; no screen-specific input code.

## 3. The binding engine

A scene document is a static tree. Leash's screens are mostly lists that change. The
binding engine is the layer between, and its design decides whether "screens are
documents" holds. A starting design:

```toml
# screens/pack/pack.bind.toml
[[bind]]                         # a scalar: one store path to one element field
element = "mast-ledger-seq"
field   = "text"
from    = "ledger.head.seq | thousands"
arrive  = "departure-board"      # the motion vocabulary, by meaning (SPEC 5.5)

[[repeat]]                       # a list: one template subtree a row
template = "lane"                # elements in the document carrying role "template:lane"
over     = "pack.agents"         # a keyed list in the store
key      = "id"
into     = ["lane-bars", "lane-ids", "lane-tracks", "lane-toks"]

[[text]]                         # a block of coloured lines, virtualized
element = "hands-list"
from    = "agent.$selected.feed.hands"
rows    = "visible"              # send only what fits; scroll moves the window
format  = "feed_row"             # a named formatter in Rust: record -> coloured segments
```

Rules to hold to:

1. **The document owns layout and look; the map owns data; Rust owns formatting.** No
   colour, glyph or width in Rust outside the token module and the formatters.
2. **Repeats reconcile by key.** A new key instantiates the template with ids suffixed by
   the key; a gone key removes its elements; an unchanged key sends only changed fields.
   Never rebuild a list to change one row: an element that is re-created loses its motion.
3. **A formatter is pure**: record in, segments out. That makes it a unit test and makes
   frames deterministic (INV-23).
4. **Text blocks are virtualized by the engine** until the table and timeline components
   exist (contributions C2 and C4). Send the visible window; keep the selection's row
   stable across updates.
5. **The store never blocks a frame.** Deltas queue; a frame applies what has arrived.
6. Everything the engine sends is a scene command, so a recording of commands replays a
   session exactly. Golden frames and bug reports both use that.

Open questions to settle in the first week, by `triad escalate design` if the seats
disagree: whether `repeat` templates live in the scene document (the Studio can edit
them) or beside it; how selection and scroll state survive a document reload; the path
language for `from`.

## 4. Golden frames

- Compare **cell dumps**, not pictures: `x y scalar fg bg` a cell. A PNG is for people.
- A golden is `(screen, sample-world state, size, scene time, motion setting)`. Sizes:
  84 × 26, 124 × 38, 160 × 48, 200 × 56. Times: 0, one mid-arrival, settled. Motion: full
  and still.
- A difference fails CI and writes both frames and a picture of each. Accepting a new
  golden is a reviewed change with the picture in the change request.
- The first golden is the Pack screen from `design/mock`, produced by `leash-ui` from the
  sample world through the binding engine, cell for cell equal to the mock's settled
  frame. That is task T0.5 and the proof that the shell works.

## 5. What carries over from the mocks

| Mock | Becomes |
| --- | --- |
| `design/mock/leashkit.py` (palette, sigils, marks, grades, size classes) | the token module in `leash-ui` |
| `design/mock/world.py` | the sample world in `leash-testkit`, with a generator for records, not screens |
| `design/mock/scenes/*.json` | `screens/<place>/<name>.scene.json`, with their data stripped out into templates and bindings |
| `Scene.react`, `COMPACT`, `SHORT`, `TIGHT` | the same guarded style rules, kept in the documents |
| `design/mock/build.py` rendering | the golden-frame harness |

The Python that writes the mocks does not carry over.

## 6. Things that cost time while making the mocks

- **Bound every text effect's rows.** A `text-effect` asks for all the space it is given;
  an unbounded one squeezes a neighbouring label to nothing.
- **Inner width is the column minus the frame minus the padding.** A framed panel with
  padding 2 and 1 in a 46-column slot has 41 columns. Most clipping in the mocks was this.
- **Spans and named transitions do not mix** (contribution C11). Coloured lines use the
  data-form `effect`; a named transition draws in its own ink.
- **`shade.glass` blanks the text beneath it.** For a dimmed page under a sheet, register
  a shade callback in the host until C5 lands.
- **Element ids are global to a scene.** The shared frame owns `screen`, `layers`, `page`,
  `mast`, `body`, `rail`, `stage`, `composer`, `keys`. Namespace everything else by panel.
- **A box's `items` replaces `item`.** Give every child its own record or none.
- **Glyphs**: check coverage in the fonts a terminal is likely to have before choosing a
  mark. The mocks' marks and sigils were chosen from what common monospace fonts carry.
- **Labels in 3D** are projected by hand with the scene's own camera
  (`design/mock/s16_strata.py`), so the camera stands still. Contribution C7 removes that.
- **The Studio drops scene values and style rules on import** (C9). Edit the design size
  there; keep the reactive rules in the document.
- **Reveal timing**: a reveal of n glyphs at s microseconds each takes n × s. Long feeds
  with slow staggers are still arriving seconds later. Arrival should finish within about
  a second; stagger by line, not by glyph, for long blocks.

## 7. First tasks for track C, in order

1. An optimized SDK build and the `nocturne` crate building in CI on both systems.
2. The host loop: one scene, the clock, render, present, resize writes `/view/columns`
   and `/view/rows`.
3. The token module and the sample world.
4. The binding engine: scalars, then `repeat`, then virtualized text.
5. The Pack screen from the store through the engine; its first golden (T0.5).
6. The Agent screen; feeds as virtualized text; the deck's two shelves.
7. Size classes on both screens; goldens at all four sizes.
8. Motion settings (full, reduced, still), with INV-24 as a test.
9. Contributions C6 and C9 offered upstream.
