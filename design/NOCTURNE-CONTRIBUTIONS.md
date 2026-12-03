# What Leash needs from Nocturne, and gives back

Part of the [specification](SPEC.md). Principle P9: capability Nocturne lacks is added to
Nocturne and contributed upstream, never drawn around by hand in Leash.

Everything below was checked against the SDK at `df7cd97e` (ABI 2, 74 scene ops) while
building the mock screens. Each item says what was observed, what Leash does until the
contribution lands, and what the contribution is. Each follows the SDK's own rules for an
addition: a public header, a scene field or op with a field table, a consumer test, a
Studio starter, a paragraph in the area page, 70% coverage of what changed.

| Id | Contribution | Observed | Until then | Needed by |
| --- | --- | --- | --- | --- |
| C1 | **Terminal surface**: a component that shows a PTY's screen as cells (VT parser, scrollback, input passthrough) | No op or header for it. The legacy Leash decodes tmux captures by hand | A Rust VT crate feeding a `content` provider | M2 |
| C2 | **Virtualized table**: rows × typed columns, per-cell ink and ground, selection, sort, virtual scrolling over a row source | No table op; lists are `choice` (one string a row). The mocks build tables as padded rich text | Rich text with fixed columns, one page at a time | M1 |
| C3 | **Diff surface**: unified and side-by-side, gutters, intra-line marks, linked scrolling, hunk folding | None. The mocks colour whole lines by spans | Rich text with line grounds | M1 |
| C4 | **Timeline lanes**: lanes × time with glyph marks, a cursor column, zoom and pan, hit-testing per mark | None. The Score is rich text, one glyph a tick | As mocked | M9 (works without from M0) |
| C5 | **Dim shade**: a stock shade that darkens what is beneath and keeps its glyphs | `shade.glass` tints but blanks the text beneath; a modal's backdrop takes only a registered callback | A registered shade callback in the Leash host | M1 |
| C6 | **`leash` page palette** and an **identity palette** helper (n hues at one OKLCH lightness and chroma, golden-angle spaced) | Eight page palettes; none with this story. No helper for evenly weighted identity hues | Tokens in `leash-ui` | M0 |
| C7 | **Labels anchored in 3D**: text pinned to a world point in `model-view` and `graph-scene`, following the camera | `model-view` draws meshes, lines and points only. The Strata mock projects anchors itself and so must hold its camera still | Fixed camera with projected labels | M1 |
| C8 | **Graph edge emphasis**: per-edge colour, weight, label and a travelling pulse | `graph-scene` has one `edgeTag` style | Selected chain drawn as extra lines | M9 |
| C9 | **Studio projects that keep values and style rules** | `nocturne-studio --import` reports "a define command, which a project holds no place for; left out" and the same for `style-rule`, so a reactive screen loses its size rules in the Studio | Reactive rules kept in the scene document; the Studio edits the design size | M0 |
| C10 | **Linearization query**: the visible scene as an ordered tree of text with roles | Not present | Built from Leash's own store | M9 |
| C11 | **Spans under stock text transitions** | A `text-effect` with `spans` and a named `transition` draws in the transition's own ink; spans apply only with the data-form `effect` | Named transitions for single-ink text; the data form for coloured lines | M1 |

## Notes for whoever builds them

- **C2 and C4 share a need**: a row or tick source the component pulls from, so a million
  rows cost what is on screen. Design the source interface once.
- **C1** should own nothing about the PTY. It takes bytes in and gives key bytes out; the
  host owns the descriptor. That keeps it usable from every binding.
- **C7** makes camera rigs usable in Strata (orbit, follow). Without it the 3D view is a
  fixed picture; with it, it is a place.
- **C9** matters to the Studio's own users as much as to Leash: reactive layout is a
  property of the document and should survive a round trip.

## Found while building the mocks, not gaps

- An SDK installed from the default configuration is a debug build. With an optimized build the
  mock screens take 7 to 8 ms a frame in 2D and 22 ms for Strata at 160 × 48
  (`design/mock/play` builds one into `design/mock/.build`).
- `scene_json` without `--dump` writes plain text, no colour. `design/mock/play.py` turns
  a cell dump into terminal colour.
- A `box` gives a child with no bounded rows whatever its neighbours leave; text effects
  ask for everything. Bound them, or a label beside one is squeezed to nothing.
