# The AVA logo

<img src="logo.png" align="right" height="139" alt="AVA logo" />

AVA's logo, the "gates" design (chosen 2026-12-10). Its three shapes spell AVA: a triangle of
answer dots (the interview), an inverted triangle holding a logic circuit (the algorithm), and a
banded triangle whose bottom band is the leading cause (the cause distribution).

**Terms of use: [LICENSE.md](LICENSE.md).** The logo is not covered by the GPL licence of the code.

| File | Use |
|---|---|
| `svg/ava-gates-full.svg` | Master: full colour, with the tagline |
| `svg/ava-gates-mark.svg` | Full colour, no tagline, mark slightly larger; for small sizes |
| `svg/ava-gates-mono.svg` | One colour: dark blue on white |
| `svg/ava-gates-mono-reversed.svg` | One colour: white on dark blue |
| `logo.png`, `logo.svg` | The logo at the top of README files (240 × 278 px) |
| `favicon/` | Website icons: 16 to 512 px, `.ico`, `.svg` and the Apple touch icon |
| `social-preview-1280x640.png` | The image GitHub shows when a link to the repository is shared |

At 30–50 px the circuit becomes texture, and under 30 px the logo reads as a white triangle on a
blue hexagon.

## Colours

| Role | Hex |
|---|---|
| Hexagon ground, circuit | `#0B2E83` |
| Hexagon border, answer dots | `#8EC5FF` |
| Inverted triangle, tagline | `#FFFFFF` |
| Top band | `#CFE6FF` |
| Middle band | `#3D8BFF` |
| Bottom band (leading cause) | `#FF7A1A` |

## Other sizes

Make any size from the SVG masters with librsvg (`brew install librsvg`):

```sh
rsvg-convert -h 1200 svg/ava-gates-full.svg -o ava-gates-full-1200.png
rsvg-convert -f pdf svg/ava-gates-full.svg -o ava-gates-full.pdf
```

The complete pack, with the print PDFs (2 in hex stickers), the GitHub avatars and the alternative
"gears" design, is kept outside the repository.
