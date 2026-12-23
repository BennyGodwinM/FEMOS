# FEMOS logo assets

The mark is a loaded plate with a hole: stress rises from blue, through pale blue, to a warm
peak at the two sides of the hole.

## Files

| File | What it is |
| --- | --- |
| `logo.svg` | App tile (rounded square). About box, readme, installer. |
| `logo-mark.svg` | Mark without a tile, transparent, hole cut through. For dark or light backgrounds. |
| `wordmark-dark.svg`, `.png` | Mark and name for **dark** backgrounds (light lettering). PNG is 128 px high. |
| `wordmark-light.svg`, `.png` | Mark and name for **light** backgrounds (dark lettering). PNG is 128 px high. |
| `icon-{16,24,32,48,64,128,256,512}.png` | App tile renders, transparent outside the tile. |
| `femos.ico` | Windows icon: 16, 24, 32, 48, 64 (BMP) and 256 (PNG). |
| `src/logo-{16,24,32}.svg` | Drawings on the pixel grid for the small sizes. Edit these too if the mark changes. |
| `concepts/` | The three concepts (A recommended and used; B deformed mesh; C "S" trajectories) and `sheet.png`. |

The wordmark reads FEMOS ("Finite Element Modelling for Open Solvers"). The
lettering is drawn as SVG strokes, so no font is needed.

## Palette

| Colour | Hex | Use |
| --- | --- | --- |
| Accent blue | `#4C9AFF` | Low-stress field, the main shape |
| Pale blue | `#B7D6FF` | Rising stress |
| Warm orange | `#FF8A3D` | Peak stress. Used only for this |
| Tile | `#0E1116` | Tile fill, dark lettering on light |
| Tile edge | `#2A3442` | Border that separates the tile from true black |
| Ink | `#F2F5F9` | Lettering on dark |

Concept B also uses `#2D6BD0`.

## Clear space and minimum size

- Keep clear space of at least the hole's radius (about 1/5 of the mark's width) on all sides of the
  mark or wordmark.
- Tile: 16 px minimum. Use the `.ico` or `icon-16/24/32.png`; do not scale `logo.svg` down to these.
- Mark without tile: 24 px wide minimum. Wordmark: 24 px high minimum.
- Do not recolour, rotate (the hot spots belong at the sides) or add effects.

## Regenerate

From the repository root, in PowerShell:

```powershell
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
cargo run --release --manifest-path tools\logo\Cargo.toml
```

This rewrites every PNG (icons, wordmarks, concept renders, contact sheet) and `femos.ico`
from the SVG files, then reads the `.ico` back and fails if a size is missing. Add
`-- --preview <folder>` to get enlarged pixel views for checking.
