# Display Controller (PPU)

The WonderSwan and WonderSwan Color share a 224×144 reflective LCD driven at
256 master cycles per scanline and 159 scanlines per frame (lines `0..=158`,
`40,704` cycles at 3.072 MHz, ~75.47 Hz).

## Video modes (`0x60`)

| `0x60` bits `7..=5` | Mode | Tile size | Tile banks | Palettes |
|---|---|---|---|---|
| `0xx` | Monochrome 2bpp planar | 16 B/tile | Bank 0 (`0x2000..=0x3FFF`) | 16×4 in `0x20..=0x3F` → 8-shade LUT `0x1C..=0x1F` |
| `10x` | WSC 2bpp planar | 16 B/tile | Bank 0 (`0x2000`), Bank 1 (`0x4000`) | 16×4 from palette RAM `0xFE00..=0xFFFF` |
| `110` | WSC 4bpp planar | 32 B/tile | Bank 0 (`0x4000`), Bank 1 (`0x8000`) | 16×16 from palette RAM `0xFE00..=0xFFFF` |
| `111` | WSC 4bpp packed (chunky) | 32 B/tile | Bank 0 (`0x4000`), Bank 1 (`0x8000`) | 16×16 from palette RAM `0xFE00..=0xFFFF` |

Each colour palette entry at `0xFE00..=0xFFFF` is 12-bit RGB (`0000 RRRR GGGG BBBB`).
In 2bpp modes (both monochrome and WSC 2bpp), colour index `0` is transparent
only for palettes `4..=7` and `12..=15` (`palette & 4 != 0`) and opaque for
palettes `0..=3` and `8..=11`. In 4bpp modes, colour index `0` is always
transparent.

## Layers, windows, and sprites

- **Screen 1 (`0x00` bit 0) and Screen 2 (`0x00` bit 1):** 32×32 tilemaps with
  per-layer scroll (`0x10..=0x13`). Screen 2 supports an inclusive clipping
  window (`0x08..=0x0B`) controlled by `0x00` bit 5 (enable) and bit 4
  (`0` = draw inside window, `1` = draw outside window).
- **Sprites (`0x00` bit 2):** Up to 128 sprites (`0x04..=0x06`, latched into
  internal OAM at VBlank), 32 evaluated per scanline. Sprites always use tile
  bank 0 and palettes `8..=15`, support per-sprite priority relative to Screen 2
  (bit 13: `1` in front of Screen 2, `0` behind Screen 2), and sprite window
  clipping (`0x0C..=0x0F`, bit 12: `0` draw inside window, `1` draw outside
  window — matching Screen 2 window bit 4).
- **Orientation:** Cartridges in vertical orientation rotate the rendered
  `224×144` framebuffer 90° counter-clockwise to `144×224` at presentation time.
  In `Auto` mode, orientation follows the `LCD_ICON` (`0x15`) vertical (bit 1)
  and horizontal (bit 2) indicators when exclusively set, falling back to the
  cartridge footer orientation bit (`0x0C` bit 0) otherwise.

## Sources and known simplifications

- **Sources:** WSdev Wiki (`ws.nesdev.org`), "Display".
- **Known simplifications:** Scanlines render once per line rather than
  dot-by-dot mid-scanline; reflective LCD ghosting/colour-curve filters are
  omitted from the base core (they belong in optional extras).
