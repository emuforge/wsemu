# Display Controller (PPU)

The Bandai WonderSwan, WonderSwan Color, and SwanCrystal drive a **224x144** LCD at **256 master
cycles per scanline** and **159 scanlines per frame** by default (`0x16 = 158`, giving `40,704`
cycles per frame or ~75.47 Hz at 3.072 MHz). `wsemu` implements the display engine in
`crates/wsemu-core/src/display.rs`.

## Display I/O register map (`0x00..=0x3F`, `0x60`)

| Port | Name | Bits / Purpose |
|---|---|---|
| `0x00` | `DISP_CTRL` | Bit 0 Screen 1 enable, bit 1 Screen 2 enable, bit 2 Sprites enable, bit 3 Sprite window enable, bit 4 Screen 2 window mode (`0` inside, `1` outside), bit 5 Screen 2 window enable |
| `0x01` | `BG_COLOR` | Backdrop color: mono bits `0..=2` index the 8-shade LUT; WSC bits `4..=7` select palette `0..=15` and bits `0..=3` select entry `0..=15` |
| `0x02` | `CUR_LINE` | Read-only current raster scanline (`0..=lcd_vtotal`) |
| `0x03` | `LINE_COMPARE` | Scanline number that raises `irq::LINE_COMPARE` (bit 4 of `0xB4`) when matched |
| `0x04` | `SPR_BASE` | Sprite attribute table base in internal RAM: `(val & 0x3F) << 9` on WSC, `(val & 0x1F) << 9` in mono mode |
| `0x05` | `SPR_FIRST` | First active sprite index (`0..=127`) |
| `0x06` | `SPR_COUNT` | Number of active sprites evaluated (`0..=128`) |
| `0x07` | `MAP_BASE` | Tilemap base addresses: low nibble `<< 11` for Screen 1, high nibble `<< 11` for Screen 2 (masked to `0x77` in mono mode, `0xFF` on WSC) |
| `0x08..=0x0B` | `SCR2_WIN` | Inclusive Screen 2 clipping window `(x0, y0, x1, y1)` |
| `0x0C..=0x0F` | `SPR_WIN` | Inclusive sprite clipping window `(x0, y0, x1, y1)` |
| `0x10..=0x11` | `SCR1_SCROLL` | Screen 1 X and Y pixel scroll offsets (`0..=255`, wraps across 32x32 tilemap) |
| `0x12..=0x13` | `SCR2_SCROLL` | Screen 2 X and Y pixel scroll offsets (`0..=255`) |
| `0x14` | `LCD_CTRL` | Bit 0 = LCD display enable (`0` renders uniform light-grey LCD-off background `[0xE8, 0xEC, 0xE8]`), bits `1..=2` = contrast |
| `0x15` | `LCD_ICON` | Hardware LCD bezel status icons: bit 0 Sleep, bit 1 Vertical, bit 2 Horizontal, bits `3..=5` Aux 1..3 |
| `0x16` | `LCD_VTOTAL` | Total scanlines minus 1 (clamped to `>= 144`, default `158` = 159 lines) |
| `0x17` | `LCD_VSYNC` | LCD VSync line (default `155`) |
| `0x1A` | `LCD_SEG` | Static LCD segment control (WSC) |
| `0x1C..=0x1F` | `MONO_SHADES` | 8 monochrome shade LUT entries (two 4-bit nibbles per byte, mapped to luminance `255 - val * 17`) |
| `0x20..=0x3F` | `MONO_PALETTES` | 16 monochrome palettes x 4 entries (two bytes per palette, four 3-bit indices into `MONO_SHADES`) |
| `0x60` | `VIDEO_MODE` | WSC-only mode register: bit 7 color mode (also unlocks 64 KiB RAM), bit 6 4bpp enable, bit 5 packed/chunky format |

## Video modes (`0x60`) and transparency

| `0x60` bits `7..=5` | `VideoMode` | Tile size | Tile banks | Palettes | Color 0 transparency |
|---|---|---|---|---|---|
| `0xx` | `Mono2bpp` | 16 B/tile | Bank 0 (`0x2000..=0x3FFF`) | 16x4 via `0x20..=0x3F` -> `0x1C..=0x1F` | Transparent only for palettes `4..=7` and `12..=15` (`palette & 4 != 0`) |
| `10x` | `Color2bpp` | 16 B/tile | Bank 0 (`0x2000`), Bank 1 (`0x4000`) | 16x4 from palette RAM `0xFE00..=0xFFFF` | Transparent only for palettes `4..=7` and `12..=15` (`palette & 4 != 0`) |
| `110` | `Color4bppPlanar` | 32 B/tile | Bank 0 (`0x4000`), Bank 1 (`0x8000`) | 16x16 from palette RAM `0xFE00..=0xFFFF` | Always transparent |
| `111` | `Color4bppPacked` | 32 B/tile | Bank 0 (`0x4000`), Bank 1 (`0x8000`) | 16x16 from palette RAM `0xFE00..=0xFFFF` | Always transparent |

Each WSC palette entry at `0xFE00..=0xFFFF` is a 16-bit little-endian 12-bit RGB word
(`0000 RRRR GGGG BBBB`), expanded to 8-bit channels by multiplying each 4-bit nibble by `17`.

## Tilemap and sprite attribute formats

### Tilemap entries (32x32 tiles, 2 bytes each = 2 KiB per map)

| Bits | Field | Notes |
|---|---|---|
| `0..=8` | Tile index (`0..=511`) | Selects tile within bank |
| `9..=12` | Palette (`0..=15`) | Full 16 palettes available for backgrounds |
| `13` | Tile bank (`0` or `1`) | Ignored (forced `0`) in mono mode |
| `14` | Horizontal flip | Reverses the 8 pixels of the row |
| `15` | Vertical flip | Inverts `fine_y` as `7 - fine_y` |

### Sprite attributes (128 sprites, 4 bytes each = 512 bytes in `oam_latch`)

| Byte / Bits | Field | Notes |
|---|---|---|
| Bytes `0..=1`, bits `0..=8` | Tile index (`0..=511`) | Sprites always read from tile bank 0 |
| Bytes `0..=1`, bits `9..=11` | Palette (`0..=7`) | Biased by `+8` to select palettes `8..=15` |
| Bytes `0..=1`, bit `12` | Sprite window polarity | `0` = draw inside `SPR_WIN`, `1` = draw outside `SPR_WIN` (matching Screen 2 window bit 4) |
| Bytes `0..=1`, bit `13` | Priority vs Screen 2 | `1` = in front of Screen 2, `0` = behind opaque Screen 2 pixels |
| Bytes `0..=1`, bit `14` | Horizontal flip | Reverses the 8 pixels of the sprite row |
| Bytes `0..=1`, bit `15` | Vertical flip | Inverts `row` as `7 - row` |
| Byte `2` | Y coordinate (`0..=255`) | Wraps modulo 256 (`(y - sy) & 0xFF < 8`) |
| Byte `3` | X coordinate (`0..=255`) | Wraps modulo 256 |

## Step-by-step: rendering a scanline and presenting a frame

1. **VBlank OAM latch (line `144`):** At the start of VBlank (`cur_line == 144`),
   `Display::latch_oam` copies 512 bytes from `(spr_base << 9)` in internal RAM into `oam_latch`.
   Subsequent sprite rendering during lines `0..=143` reads strictly from `oam_latch`, so
   software can update sprite tables in RAM during active display without tearing.
2. **Palette cache refresh:** Before drawing scanline `y`, `ensure_palettes` rebuilds either the
   monochrome RGBA cache or the WSC 16x16 RGBA cache if any palette register or `0xFE00..=0xFFFF`
   was modified.
3. **Backdrop fill:** If `LCD_CTRL` bit 0 is clear, the scanline fills with light grey and returns.
   Otherwise `line_rgba[0..224]` fills with the backdrop color from `BG_COLOR` (`0x01`), and
   `scr2_opaque[0..224]` clears to `false`.
4. **Screen 1 (`DISP_CTRL` bit 0):** Walks 28 or 29 tiles across the scanline using `SCR1_SCROLL`,
   decodes each 8-pixel tile row via `decode_tile_row`, skips transparent zero rows, and writes
   non-transparent pixels to `line_rgba`.
5. **Screen 2 (`DISP_CTRL` bit 1):** Same tile walk using `SCR2_SCROLL`, applying the inclusive
   `SCR2_WIN` inside/outside clip when `DISP_CTRL` bit 5 is set. Every drawn Screen 2 pixel also
   sets `scr2_opaque[x] = true`.
6. **Sprites (`DISP_CTRL` bit 2):** Scans up to `min(spr_count, 128)` entries starting from
   `spr_first` in `oam_latch`, collecting the first **32 sprites** that intersect `y`. Draws them
   in reverse order (so lower-index sprites win priority over higher-index sprites), applying
   `SPR_WIN` clipping (bit 12 polarity) when `DISP_CTRL` bit 3 is set and skipping pixels where
   `scr2_opaque[x]` is true and sprite priority bit 13 is `0`.
7. **Orientation and presentation:** `WonderSwan::orientation()` checks `LCD_ICON` (`0x15` bits 1
   and 2) when exclusively set and falls back to cartridge footer byte `0x0C` bit 0. Horizontal
   mode copies `224x144` directly; vertical mode rotates 90 degrees counter-clockwise into
   `144x224` (`dst(x_v, y_v) = src(223 - y_v, x_v)`).

## Sources and known simplifications

- **Sources:** WSdev Wiki (`ws.nesdev.org`, "Display", "I/O port 0x15 (LCD_ICON)").
- **Known simplifications:**
  - Scanlines render once per line at `end_scanline()` rather than dot-by-dot mid-scanline;
    mid-scanline register writes take effect on the scanline currently ending rather than at a
    sub-scanline horizontal dot coordinate.
  - Reflective FSTN/TFT color curves, frame blending, monochrome tinting, and the `0x15` LCD
    status icon strip are implemented as optional default-built app extras (`apps/wsemu`) rather
    than baked into the base core framebuffer.
