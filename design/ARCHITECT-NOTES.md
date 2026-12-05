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
documents" holds. A screen is four files:

```
screens/pack/pack.scene.json     the document: layout, look, reactive rules
screens/pack/pack.pack.json      its templates, as a Nocturne component pack
screens/pack/pack.bind.toml      the map: which queries, and what reads them
screens/pack/pack.golden/        its accepted frames
```

```toml
# screens/pack/pack.bind.toml
[query.overview]                 # the Live API queries this screen depends on, by name
ask = "PackOverview"

[query.lanes]
ask    = "PackLanes"
window = "$view.lanes"           # a view variable: the lane list's window

[[bind]]                         # a scalar: one store path to one element field
element = "mast-ledger-seq"
field   = "text"
from    = "overview.ledger.seq | thousands"
arrive  = "departure-board"      # the motion vocabulary, by meaning (SPEC 5.5)

[[repeat]]                       # a list: one template a slot
template = "lane"                # a component of pack.pack.json
into     = "lanes"               # the box whose children are the slots
over     = "lanes"               # a keyed, ordered collection in the store
  [[repeat.bind]]
  part  = "who"                  # the template's element "$id-who"
  field = "text"
  from  = ". | lane_ident"       # the row itself, through a named formatter

[[text]]                         # a block of coloured lines, virtualized
element = "hands-list"
from    = "hands"
rows    = "visible"              # send only what fits; scroll moves the window
format  = "feed_row"             # a named formatter in Rust: row -> coloured segments
```

Rules to hold to:

1. **The document owns layout and look; the map owns data; Rust owns formatting.** No
   colour, glyph or width in Rust outside the design tokens and the formatters.
2. **A repeat fills slots; it does not make an element a key.** The template is placed once
   a slot (`lane-0`, `lane-1`, …) and each slot shows the row at that position of the
   window. Only the fields that differ from what the slot last showed are sent, so a row
   that stays put sends nothing and a list is never rebuilt to change one row. A repeat
   lies down when the document makes the slots' box a row — the Agent screen's session
   strip — and capacity then counts slot widths; the direction is the document's, never
   the map's (rule 1).
3. **Arrival is state, not history.** When a row arrived is kept by key in the store's view
   state and written as the effect's start time. A row that only changed slot is written
   settled. The frame is then a function of store state and scene time (INV-23), and a
   golden taken in mid-arrival is reproducible.
4. **A formatter is pure**: row in, segments out. That makes it a unit test and makes
   frames deterministic.
5. **Text blocks are virtualized by the engine** until the table and timeline components
   exist (contributions C2 and C4). Send the visible window; keep the selection's row
   stable across updates.
6. **The store never blocks a frame.** Deltas queue; a frame applies the whole deltas that
   have arrived, each all or nothing.
7. Everything the engine sends is a plain scene command (a template is expanded to its
   commands, not placed), so a recording of commands replays a session exactly. Golden
   frames and bug reports both use that.
8. **The scene's own value store carries view state only**: `/view/columns`, `/view/rows`,
   `/view/motion`, written by the host. Data goes in as element commands.
9. **Selection and scroll live in the store's view state**, never in the scene, so a
   reloaded document is rebuilt from (document, store, view, time).
10. **What the daemon does not record yet is shown as that.** The store holds "not
    recorded" as its own kind of entry, and a panel bound to one says so; it is never
    drawn as empty. Where several text bindings read one unrecorded query, one carries
    the phrase and the rest are marked `gap = "quiet"`, so it stands once a query; the
    loader refuses a map that leaves a query with no voice at all.
11. **A formatter reads its value and the view, and nothing else.** The view is the single
    values the front end keeps in the store under names that begin with `$` (what is
    selected, where the cursor stands, the window a list was asked for), and how many rows
    each list shows. Whatever is formatted is formatted again when the view changes, which
    is as rare as the operator's keys. Through the view a formatter may also read one row
    of another collection by its key — the lane an agent id names, for a hold or a Moment
    entry — and a binding whose formatter does so lists that collection in `reads`, scalar
    bindings and text blocks alike, so it is formatted again when that collection changes.
12. **A row formatter is told the width of its block.** The width of a panel is layout,
    which the document owns; without it a formatter can neither wrap prose nor fit a path,
    and the text is cut mid-word at the panel's edge. A width is cells by the SDK's own
    measure, never a count of characters: an ideograph is two cells, a combining mark none
    of its own, and a cluster of many scalars one glyph (`host::text_cells`).
13. **A path that leads nowhere is an error, not a blank.** A value that has arrived has
    every field its row type has; one that is absent is null. So a `from` that finds
    nothing in it is a mistake in the map, and drawing it blank would hide the mistake.
14. **A frame settles in passes.** How many slots a list has depends on the layout, and the
    layout on what the list holds. The runtime lays out, evaluates, sends, and lays out
    again at one moment of scene time until a pass sends nothing; only that last pass is
    the frame. A screen that does not settle is an error with a name, not a flicker.
15. **A list shows whole rows, and says when it shows fewer than there are.** A slot is
    made only if it fits; the title of a list that is cut says how many of how many.

### Why it is this way: what the SDK does

Measured against the pinned SDK through the Rust crate, before any of the engine was
written. Each line becomes a test in `leash-ui` once the host exists.

| Observed | So |
| --- | --- |
| A command for an existing element that names only some fields keeps the others | "Send only what changed" is a plain element command |
| A box's children are in creation order; nothing reorders them; an element removed and made again goes last | A repeat cannot be one element a key and stay ordered: hence slots (rule 2). An ordering op would be a contribution, and is not needed |
| A text effect's reveal is a function of its fields and scene time: a text-only update in mid-reveal does not restart it | No motion state lives in an element, so a row changing slot loses nothing (rule 3) |
| A text set before an element's authored reveal has begun replays the entrance from that frame; one set after the window draws settled at once | Live content landing early makes its authored entrance and landing late is whole on the next frame; replaying commands at their times reproduces the frames, so rule 3 and the goldens hold |
| A pack component takes parameters of any JSON type, its parts are updated by id, a style rule that selects by `role` restyles every instance, and `expand` returns its commands | Templates are pack components: the Studio edits them, their parameter defaults are their sample content, and rule 7 holds |
| The SDK's motion policy is full or reduced, and reduced draws an arriving text settled at once | Leash's *still* is the SDK's reduced. Leash's *reduced* (arrivals, no ambient motion) is the SDK's full with `/view/motion` guarding the ambient materials in the document |
| The scene's description of an element gives its authored and resolved fields, not its rectangle | The host reads an element's rectangle from the tree after a render, and the number of slots a repeat makes is how many of the template's rows fit the container |

The path language for `from` is deliberately small: a query's name, then field names (or
`.` for the row a repeat is on), `$name` for a view variable, and at most one
`| formatter`. No expressions and no arithmetic: anything more is a formatter, in Rust,
with a test.

## 4. Golden frames

- Compare **cells**, not pictures: a glyph, its ink and its ground. A picture is for people.
- A frame has two text forms, both in `leash-testkit`. The SDK's dump (`x y scalar fg bg` a
  cell) is read so a Leash frame can be held against a reference frame from the scene
  runner. The golden form is what the repository keeps: the screen's text as rows, then
  ink and ground as runs. It is an eighth the size of a dump, and a change to it reads as
  a change to the screen in review. One frame has exactly one golden text.
- A golden is `(screen, sample-world state, size, scene time, motion setting)`, at
  `screens/<place>/<name>.golden/<world>.<columns>x<rows>.t<ms>.<motion>.frame`. Sizes:
  84 × 26, 124 × 38, 160 × 48, 200 × 56. Times: 0, one mid-arrival, settled. Motion: full
  and still; a still golden keeps one time, t0, because stillness means t0 equals settled
  and the INV-24 test holds that — three copies of one frame would say nothing more.
- A difference fails CI and leaves both frames, a picture of each and the new frame with
  the changed cells boxed. Accepting a new golden is a reviewed change with the picture in
  the change request. A golden that no run checks is reported, and so is any other file
  in a golden folder.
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
  a second; stagger by line, not by glyph, for long blocks. The Pack lens and Moment
  staggers were tightened to hold this once their content was bound (their mock values
  were tuned to sample text, not to a live panel's entrance).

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
