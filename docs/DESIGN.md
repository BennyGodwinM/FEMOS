# Design system

Stressfield's styling follows [Nuxt UI](https://ui.nuxt.com) (v4): colour
levels, radii, component states. Layout and behaviour stay FEMAP's. No Nuxt
logo, name or brand mark is used in the program. Every token is in
`app/src/theme/tokens.rs`; shared widgets are in `app/src/theme/widgets.rs`;
`--show components` draws all of them in every state.

## Reference values and where they come from

Read on 2026-12-23. "theme/x" means
`https://raw.githubusercontent.com/nuxt/ui/v4/src/theme/x.ts`.

| What | Value | Source |
|---|---|---|
| Default aliases | primary green, neutral slate, success green, info blue, warning yellow, error red | ui.nuxt.com/docs/getting-started/theme/design-system |
| Semantic shade | 500 on light, 400 on dark | .../theme/css-variables |
| Text dimmed, muted, toned, default, highlighted | light 400, 500, 600, 700, 900; dark 500, 400, 300, 200, white | css-variables |
| Background default, muted, elevated, accented | light white, 50, 100, 200; dark 900, 800, 800, 700 | css-variables |
| Border default, muted, accented | light 200, 200, 300; dark 800, 700, 700 | css-variables |
| Base radius | `--ui-radius` 0.25rem; xs 0.5x, sm 1x, md 1.5x, lg 2x, xl 3x | css-variables (base); the steps as Nuxt UI's stylesheet defines them |
| Colour scales | Tailwind's default palette, in OKLCH | tailwindcss.com/docs/colors |
| Button | rounded-md, medium; xs px2 py1 text-xs, sm/md px2.5 py1.5, lg/xl px3 py2; outline ring accented; soft/subtle bg 10 %; ghost hover elevated | theme/button |
| Input, select | rounded-md, ring inset accented; focus 3 px outline primary/25 and primary ring; disabled 75 % | theme/input |
| Checkbox, switch | rounded-sm ring accented, checked fill primary; switch track accented off, primary on, thumb in background colour | theme/checkbox, theme/switch |
| Tabs | pill: list bg-elevated rounded-lg, indicator primary; link: muted text, primary line | theme/tabs |
| Badge, Kbd | badge md text-xs px2 py1 rounded-md; kbd h5 text 11 px rounded-sm, outline ring accented | theme/badge, theme/kbd |
| Card, Alert | rounded-lg, padding 16 to 24; alert soft bg colour/10 | theme/card, theme/alert |
| Modal | divided header, body, footer, padding 16 to 24; overlay elevated/75 | theme/modal |
| Dropdown menu | rounded-md, ring, shadow-lg, item p 6 px text-sm, highlight elevated/50 | theme/dropdown-menu |
| Tooltip | rounded-sm, ring, shadow-sm, text-xs | theme/tooltip |
| Table, Tree | th semibold highlighted, rows divided, selected elevated/50; tree selected elevated with primary text, hover elevated/50 | theme/table, theme/tree |

## Scales

Computed from the tokens (Tailwind's OKLCH values as sRGB).

| Scale | 50 | 100 | 200 | 300 | 400 | 500 | 600 | 700 | 800 | 900 | 950 |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Slate | #F8FAFC | #F1F5F9 | #E2E8F0 | #CAD5E2 | #90A1B9 | #62748E | #45556C | #314158 | #1D293D | #0F172B | #020618 |
| Gray | #F9FAFB | #F3F4F6 | #E5E7EB | #D1D5DC | #99A1AF | #6A7282 | #4A5565 | #364153 | #1E2939 | #101828 | #030712 |
| Zinc | #FAFAFA | #F4F4F5 | #E4E4E7 | #D4D4D8 | #9F9FA9 | #71717B | #52525C | #3F3F46 | #27272A | #18181B | #09090B |
| Neutral | #FAFAFA | #F5F5F5 | #E5E5E5 | #D4D4D4 | #A1A1A1 | #737373 | #525252 | #404040 | #262626 | #171717 | #0A0A0A |
| Stone | #FAFAF9 | #F5F5F4 | #E7E5E4 | #D6D3D1 | #A6A09B | #79716B | #57534D | #44403B | #292524 | #1C1917 | #0C0A09 |
| Stressfield blue | #EEF5FE | #D9E8FD | #BAD6FC | #89BEFE | #4C9AFF | #2A76FF | #1A53F6 | #1A3DE2 | #1C35B6 | #1C348C | #162254 |

Type: the font size setting (12.5) is the base; small text is 1.5 smaller,
monospace 0.5 smaller, dialog titles 3.5 larger.

## Mapping in Stressfield

* **Dark (OLED).** Every background sits one step below Nuxt's: ground (panes,
  inputs, table ground, graphics floor) is true black; bars, toolbars, caption
  bars, popups, dialogs and cards are neutral 900 (Nuxt's ground); hover and
  category bands 800; rails and control borders 700; borders 800.
* **Light.** Nuxt's levels as they are: white, muted 50, elevated 100, borders
  200 and 300.
* **Primary.** The default is the owner's blue `#4C9AFF`, not Nuxt's green: a
  50 to 950 scale is built from Tailwind's blue with step 400 exactly `#4C9AFF`.
  Nuxt UI's green and other colours are choices.
* **Contrast over fidelity.** Where Nuxt's step misses WCAG AA (4.5:1), the
  next darker (light) or lighter (dark) step is used; muted text in the light
  theme is 600. A test checks every primary and neutral in both themes; the
  lowest pair measured is 4.50 (light) and 5.59 (dark). Changed colours and the
  graphics window's own colours are not covered by it.
* **Density.** Compact (default) keeps FEMAP's rows: controls are font size
  plus 10 points high. Comfortable is near Nuxt's md size.
* **Icons and data colours** (entities, loads, contour maps) are not themed.

## Font

Public Sans (Nuxt UI's default), built into the program, with Consolas for
numbers and logs. Body and small text are Regular; buttons, menu items, badges
and key chips Medium; dialog titles, card and alert titles and table headers
SemiBold; the program's name in About Bold. No italics are used, so the italic
file is not built in. Glyphs Public Sans lacks come from Segoe UI, then Segoe UI Symbol, then
egui's own fonts; a test checks that every non-ASCII character in the
interface's strings has a glyph. Preferences > Appearance also offers Segoe UI
(the system font) and egui's built-in fonts.

The files are in `assets/fonts/public-sans/` (its `README.md` records the same),
taken on 2026-12-23 from the official repository's release `v2.001`:
<https://github.com/uswds/public-sans/releases/download/v2.001/public-sans-v2.001.zip>
(4,686,651 bytes, SHA-256
`88cacdf7cd03b31af8f1f83e1f51e0eb5a6052565a6c014c90c385f1ff2d13a5`; the release
publishes no checksum to compare it with).

| File | Path in the zip | Bytes | SHA-256 |
|---|---|---|---|
| `PublicSans[wght].ttf` | `fonts/variable/` | 103316 | `d75a7dc1a27eb9e336d5b33f55489d2ecb5621bf694d5c43b2415bce2ca830a8` |
| `PublicSans-Italic[wght].ttf` (not built in) | `fonts/variable/` | 107940 | `6ce292b05aa8c66bc644bedff834b4d0ddee9af75c55f98dcb28faa32a81056f` |
| `OFL.txt` | zip root | 4390 | `157a9e77f7580246e97c769490e2e977ae94399f9d30f4556015c41fe8c28bac` |

The upright file is variable, one `wght` axis of 100 to 900 whose default is 100
(Thin). Each weight is one registration of it with the axis set
(`FontTweak::coords`); a test checks that the four differ.
