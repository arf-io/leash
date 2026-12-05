# C6 · The `leash` page palette, and an identity-palette helper

An upstream contribution brief for the Nocturne SDK, prepared under
[NOCTURNE-CONTRIBUTIONS](../NOCTURNE-CONTRIBUTIONS.md) (checked against the SDK at
`df7cd97e`, ABI 2). Everything here ships and is tested in Leash today — the token module
`crates/leash-ui/src/tokens.rs` and its unit tests against the mock kit's values — so the
contribution is a port with the SDK's own shape, not a design to finish.

## 1. The `leash` page palette

The SDK carries eight page palettes; none tells this story: a deep blue-black ground for
long watching, four text weights (faint for furniture, dim for labels, text for content,
bright for the one thing that matters), quiet accents with fixed meanings, and grounds
for diff, selection and hold. One new entry among the stock page palettes, under the
SDK's role names:

| Role | sRGB | Carries |
| --- | --- | --- |
| ink | `#0a0d14` | the ground |
| deep | `#0e121b` | panels |
| raised | `#151a26` | what stands above a panel |
| line | `#252c3d` | frames and rules |
| faint | `#394258` | furniture |
| dim | `#68748f` | labels |
| text | `#b4bfd6` | content |
| bright | `#eef2fb` | the one thing that matters |
| accent mint | `#7fe0c0` | live, working |
| accent lilac | `#b9a3f5` | tool calls, memory |
| accent amber | `#e8b86d` | shell, git, warnings' kin |
| accent rose | `#e88a9a` | holds, what stops |
| accent sky | `#6fb7e9` | the wire |
| good | `#7fd1a6` | signed, passing |
| warn | `#e2b46a` | gaps |
| bad | `#e07a86` | failed |
| ground add | `#10261f` | diff additions |
| ground del | `#2a151b` | diff removals |
| ground sel | `#1b2233` | selection |
| ground hold | `#2a1820` | the hold strip |
| glass | `#0e121b` at α `0xd9` | sheets |

## 2. The identity-palette helper

No SDK helper yields n evenly weighted identity hues. Leash needs "hue is who": each
agent one hue for life, all at one perceptual lightness and chroma so no agent is louder
than another (SPEC P4, 5.4). The algorithm, proven in `tokens.rs`:

- The first eight hues are hand-spaced for maximum pairwise distinction:
  `165°, 75°, 235°, 320°, 25°, 130°, 280°, 200°` (seeded at 165°).
- From the ninth on: `(seed + ordinal × 137.508°) mod 360°` — the golden angle, so any
  prefix stays evenly spread.
- Each hue is rendered at three fixed OKLCH tiers, gamut-clipped to sRGB:
  `hue` (L 0.80, C 0.115), `dim` (L 0.52, C 0.075), `ground` (L 0.24, C 0.035).

Proposed SDK surface (C, after the SDK's own naming):

```c
/* n identity colours at one OKLCH lightness and chroma, golden-angle spaced from
 * seed_hue_deg after the first eight hand-spaced hues. Each colour in three tiers. */
NtResult nt_identity_palette(size_t n, double seed_hue_deg,
                             NtIdentityColor *out /* n × {hue, dim, ground} */);
```

## 3. What the SDK's addition rules require, and where each piece comes from

| Requirement | Source |
| --- | --- |
| Public header | `page_palette.h` entry + `nt_identity_palette` declaration |
| Field table | the two tables above |
| Consumer test | port of `tokens.rs` tests: tier constancy across hues; golden-angle spread (min pairwise distance over any prefix); the palette's 21 values byte-exact |
| Studio starter | a sample scene on the `leash` palette (the Pack mock reduces to one) |
| Area-page paragraph | section 1's opening paragraph, condensed |
| 70% coverage | the consumer test covers both functions wholly |

## 4. Until it lands

Leash keeps the tokens in `leash-ui` (`LEASH_PALETTE`, `agent_identity_with_seed`) and
re-themes by swapping the table, so adopting the SDK palette later is a constant swap,
not a redesign.
