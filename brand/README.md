# The AVA logo

<img src="logo.png" align="right" height="139" alt="AVA logo" />

AVA's logo (this version: 25 December 2026). Its three shapes spell AVA: a triangle of dots (the
questions of the interview, filled for "yes" and hollow for "no"), an inverted triangle holding an AND
gate (the method, which combines the answers), and a banded triangle whose bottom band is the leading
cause (the cause-specific mortality fractions).

**Terms of use: [LICENSE.md](LICENSE.md).** The logo is not covered by the GPL licence of the code.

| File | Use |
|---|---|
| `svg/ava-full.svg` | Master: full colour, with the tagline |
| `svg/ava-full-notext.svg` | Full colour, no tagline, mark slightly larger; for small sizes |
| `svg/ava-mono.svg`, `svg/ava-mono-notext.svg` | One colour: dark blue on white |
| `svg/ava-mono-reversed.svg`, `svg/ava-mono-reversed-notext.svg` | One colour: white on dark blue |
| `logo.png`, `logo.svg` | The logo at the top of README files (240 × 278 px) |
| `favicon/` | Website icons: 16 to 512 px, `.ico`, `.svg` and the Apple touch icon |
| `social-preview-1280x640.png` | The image GitHub shows when a link to the repository is shared |

Use the version without the tagline at small sizes: below about 100 px the words cannot be read.

## Colours

| Role | Hex |
|---|---|
| Hexagon ground, logic gate | `#0B2E83` |
| Hexagon border, question dots | `#8EC5FF` |
| Inverted triangle, tagline | `#FFFFFF` |
| Top band | `#CFE6FF` |
| Middle band | `#3D8BFF` |
| Bottom band (leading cause) | `#FF7A1A` |

## Other sizes

Make any size from the SVG masters with librsvg (`brew install librsvg`):

```sh
rsvg-convert -h 1200 svg/ava-full.svg -o ava-full-1200.png
rsvg-convert -f pdf svg/ava-full.svg -o ava-full.pdf
```

The complete pack, with the print PDFs (2 in hex stickers) and the GitHub avatars, is kept outside the repository.
