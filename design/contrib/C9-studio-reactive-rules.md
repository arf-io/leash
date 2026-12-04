# C9 · Studio projects that keep scene values and style rules

An upstream contribution brief for the Nocturne SDK's Studio, prepared under
[NOCTURNE-CONTRIBUTIONS](../NOCTURNE-CONTRIBUTIONS.md) (checked against the SDK at
`df7cd97e`, ABI 2).

## 1. What was observed

`nocturne-studio --import` on any of Leash's screen documents reports, verbatim:

> a define command, which a project holds no place for; left out

and the same for every `style-rule`. The project format holds elements only, so a
reactive document loses its scene values (`define`) and its guarded style rules on the
way in, and an export after editing returns a screen stripped of its size classes.

## 2. Why this matters beyond Leash

Reactive layout is a property of the document (SPEC P7/P8: one document serves every
window size through `/view/columns` and `/view/rows` guards). Any Studio user building a
screen that adapts — which is any terminal screen — authors `define` and `style-rule`
commands. A round trip through the Studio must not be lossy, or the Studio is only a
first-draft tool and every reactive screen is hand-maintained afterward, which is the
state Leash is in today.

Leash's concrete exhibit: `screens/pack/pack.scene.json` carries 2 defines and 15 style
rules (the size classes of SPEC 5.6, the fold rules of m0-26..31); `screens/agent/
agent.scene.json` carries 2 and 14, among them order-dependent pairs (an under-150 rule
standing before an under-120 rule of the same selector). All of it is dropped on import.

## 3. The contribution

1. **Project format**: two new sections beside the element tree — `values` (the document's
   `define` commands, path → initial value) and `rules` (the `style-rule` commands, in
   document order). Order is meaning: later rules override, and Leash's documents depend
   on it (the exhibit above), so the sections are ordered lists, never maps.
2. **Import**: `define` and `style-rule` land in those sections instead of the
   "left out" report. Unknown guard expressions survive as data; the Studio need not
   evaluate them to keep them.
3. **Export**: the sections serialize back to their commands in their held order, before
   (values) and among (rules, by held position) the element commands, byte-stable over an
   import→export with no edits.
4. **Editing surface (minimum honest)**: the Studio shows both sections read-only with a
   count in the project sidebar ("2 values · 15 rules"), so a designer sees they are
   carried; editing them visually is its own later work. The design size stays editable
   as today.

## 4. What the SDK's addition rules require

| Requirement | Plan |
| --- | --- |
| Field table | the two sections, as in §3.1 |
| Consumer test | round-trip: every Leash screen document imports and exports byte-equal modulo element edits; the "left out" report gone; rule order preserved (assert the agent document's 40-before-1 mast pair survives) |
| Studio starter | the Pack screen document as a sample project with its rules intact |
| Area-page paragraph | §2, condensed |
| 70% coverage | the round-trip test over both sections |

## 5. Until it lands

Leash keeps the reactive rules in the scene documents (the repository's `screens/` are
the single source of truth) and treats the Studio as a layout sketchpad at the design
size only; every reactive rule is authored and reviewed as JSON. The golden-frame
harness, not the Studio, is what holds a screen's folds to the design.
