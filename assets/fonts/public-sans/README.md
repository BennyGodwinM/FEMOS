# Public Sans (bundled font)

- Source repository: https://github.com/uswds/public-sans (official)
- Release tag: v2.001
- Download URL: https://github.com/uswds/public-sans/releases/download/v2.001/public-sans-v2.001.zip
- Downloaded: 2026-12-23
- Release zip: 4,686,651 bytes, SHA-256 `88CACDF7CD03B31AF8F1F83E1F51E0EB5A6052565A6C014C90C385F1FF2D13A5`
  (the release publishes no checksum, so there was nothing to compare it with)

## Files

| File | From (path in zip) | Bytes | SHA-256 |
|---|---|---|---|
| `PublicSans[wght].ttf` | `fonts/variable/` | 103316 | `D75A7DC1A27EB9E336D5B33F55489D2ECB5621BF694D5C43B2415BCE2CA830A8` |
| `PublicSans-Italic[wght].ttf` | `fonts/variable/` | 107940 | `6CE292B05AA8C66BC644BEDFF834B4D0DDEE9AF75C55F98DCB28FAA32A81056F` |
| `OFL.txt` | zip root | 4390 | `157A9E77F7580246E97C769490E2E977AE94399F9D30F4556015C41FE8C28BAC` |

## Using the variable fonts

Both have one `wght` axis, 100 to 900, and **the default is 100 (Thin)**. Set the weight
explicitly (in egui 0.38: `FontTweak::coords`, e.g. `wght` 400), or text renders Thin.

## Licence

SIL Open Font License 1.1 (`OFL.txt`).

Reserved Font Name / OFL: the fonts may be bundled and redistributed with the licence file;
they must not be sold on their own. (The copyright line in `OFL.txt` declares no Reserved Font Name.)