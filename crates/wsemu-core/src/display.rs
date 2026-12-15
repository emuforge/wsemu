//! Bandai WonderSwan and WonderSwan Color display controller (PPU).
//!
//! Renders the 224×144 LCD scanline-by-scanline across all four WonderSwan
//! video modes:
//! - Monochrome 2bpp planar (16 palettes of 4 entries indexed through the
//!   8-shade LUT in `0x1C..=0x1F`)
//! - WonderSwan Color 2bpp planar (16×4 from 512-byte palette RAM `0xFE00..=0xFFFF`)
//! - WonderSwan Color 4bpp planar (16×16 from palette RAM)
//! - WonderSwan Color 4bpp packed / chunky (16×16 from palette RAM)
//!
//! Supports two 32×32 scrolling tilemaps (Screen 1 and Screen 2), Screen 2
//! inside/outside window clipping, up to 128 hardware sprites (32 per scanline)
//! with inside/outside sprite window clipping and per-sprite priority relative
//! to Screen 2, and horizontal or 90°-CCW vertical presentation.
//!
//! Source: WSdev Wiki (<https://ws.nesdev.org/>), "Display" (`0x00..=0x3F`, `0x60`).

use crate::cartridge::Orientation;

/// Native horizontal LCD width in pixels.
pub const SCREEN_WIDTH: usize = 224;
/// Native horizontal LCD height in pixels.
pub const SCREEN_HEIGHT: usize = 144;
/// Master CPU cycles per horizontal scanline.
pub const CYCLES_PER_LINE: u32 = 256;
/// Default total scanlines per frame (lines `0..=158`, ~75.47 Hz at 3.072 MHz).
pub const DEFAULT_LINES_PER_FRAME: u8 = 159;

/// Palette/display colour depth mode decoded from port `0x60`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoMode {
    /// Monochrome 2bpp planar (ASWAN or WSC in mono mode).
    Mono2bpp,
    /// WonderSwan Color 2bpp planar (`0x60` bits `7..=6` = `10`).
    Color2bpp,
    /// WonderSwan Color 4bpp planar (`0x60` bits `7..=5` = `110`).
    Color4bppPlanar,
    /// WonderSwan Color 4bpp packed / chunky (`0x60` bits `7..=5` = `111`).
    Color4bppPacked,
}

/// Hardware display registers and rendered RGBA framebuffer.
#[derive(Clone, Debug)]
pub struct Display {
    /// `0x00`: Display control (bit 0 = Scr1, bit 1 = Scr2, bit 2 = Spr,
    /// bit 3 = SprWin, bit 4 = Scr2Win outside, bit 5 = Scr2Win enable).
    pub disp_ctrl: u8,
    /// `0x01`: Backdrop colour (mono: bits `0..=2` shade index; WSC: palette/colour).
    pub bg_color: u8,
    /// `0x02`: Current raster scanline (`0..=vtotal`).
    pub cur_line: u8,
    /// `0x03`: Scanline compare value for Line IRQ.
    pub line_compare: u8,
    /// `0x04`: Sprite attribute table base address selector.
    pub spr_base: u8,
    /// `0x05`: First active sprite index (`0..=127`).
    pub spr_first: u8,
    /// `0x06`: Active sprite count (`0..=128`).
    pub spr_count: u8,
    /// `0x07`: Screen 1 (low nibble) and Screen 2 (high nibble) tilemap base selectors.
    pub map_base: u8,
    /// `0x08..=0x0B`: Screen 2 window rectangle (`x0, y0, x1, y1`, inclusive).
    pub scr2_win: [u8; 4],
    /// `0x0C..=0x0F`: Sprite window rectangle (`x0, y0, x1, y1`, inclusive).
    pub spr_win: [u8; 4],
    /// `0x10..=0x11`: Screen 1 X and Y scroll offsets.
    pub scr1_scroll: [u8; 2],
    /// `0x12..=0x13`: Screen 2 X and Y scroll offsets.
    pub scr2_scroll: [u8; 2],
    /// `0x14`: LCD control (bit 0 = LCD display enable, bits `1..=2` = contrast).
    pub lcd_ctrl: u8,
    /// `0x15`: LCD status icon mask.
    pub lcd_icons: u8,
    /// `0x16`: Total scanlines minus 1 (`158` = 159 lines default).
    pub lcd_vtotal: u8,
    /// `0x17`: LCD VSync line.
    pub lcd_vsync: u8,
    /// `0x1A`: Static LCD segment control (WSC).
    pub lcd_seg: u8,
    /// `0x1C..=0x1F`: 8 monochrome shade LUT entries (4-bit nibbles `0..=15`).
    pub mono_shades: [u8; 4],
    /// `0x20..=0x3F`: 16 monochrome palettes × 4 entries (3-bit shade LUT indices).
    pub mono_palettes: [u8; 32],
    /// `0x60`: Video mode / colour control (`bit 7` = colour, `bit 6` = 4bpp, `bit 5` = packed).
    pub video_mode_reg: u8,
    /// Latched sprite table copied from RAM at VBlank (up to 128 × 4 bytes = 512 bytes).
    pub oam_latch: [u8; 512],
    /// Native 224×144 RGBA8888 output framebuffer.
    pub framebuffer: Vec<u8>,

    // Derived caches (rebuilt lazily when registers, OAM, or palette RAM change; not serialized).
    mono_shade_rgba_cache: [[u8; 4]; 8],
    mono_pal_rgba_cache: [[[u8; 4]; 16]; 16],
    color_pal_rgba_cache: [[[u8; 4]; 16]; 16],
    mono_pal_dirty: bool,
    color_pal_dirty: bool,
    /// Per-scanline 128-bit sprite visibility mask indexed by physical OAM slot (`0..128`).
    /// Rebuilt whenever `oam_latch` is latched or restored from a savestate.
    oam_line_mask: [u128; SCREEN_HEIGHT],
}

impl Default for Display {
    fn default() -> Self {
        Self::new()
    }
}

impl Display {
    /// Create a fresh PPU with power-on defaults.
    pub fn new() -> Self {
        let mut disp = Self {
            disp_ctrl: 0,
            bg_color: 0,
            cur_line: 0,
            line_compare: 0,
            spr_base: 0,
            spr_first: 0,
            spr_count: 0,
            map_base: 0,
            scr2_win: [0; 4],
            spr_win: [0; 4],
            scr1_scroll: [0; 2],
            scr2_scroll: [0; 2],
            lcd_ctrl: 0x01,
            lcd_icons: 0,
            lcd_vtotal: DEFAULT_LINES_PER_FRAME - 1,
            lcd_vsync: 155,
            lcd_seg: 0,
            mono_shades: [0x20, 0x64, 0xA8, 0xEC],
            mono_palettes: [0; 32],
            video_mode_reg: 0,
            oam_latch: [0; 512],
            framebuffer: vec![0xFF; SCREEN_WIDTH * SCREEN_HEIGHT * 4],
            mono_shade_rgba_cache: [[0; 4]; 8],
            mono_pal_rgba_cache: [[[0; 4]; 16]; 16],
            color_pal_rgba_cache: [[[0; 4]; 16]; 16],
            mono_pal_dirty: true,
            color_pal_dirty: true,
            oam_line_mask: [0; SCREEN_HEIGHT],
        };
        disp.rebuild_oam_cache();
        disp
    }

    /// Reset display registers to power-on state.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Mark both palette caches dirty (called after savestate load or RAM reset).
    #[inline]
    pub fn invalidate_palettes(&mut self) {
        self.mono_pal_dirty = true;
        self.color_pal_dirty = true;
    }

    /// Mark WSC colour palette RAM (`0xFE00..=0xFFFF`) dirty on write.
    #[inline]
    pub fn mark_color_palette_dirty(&mut self) {
        self.color_pal_dirty = true;
    }

    /// True if WSC colour mode (`0x60` bit 7) is enabled.
    #[inline]
    pub const fn is_color_mode(&self) -> bool {
        self.video_mode_reg & 0x80 != 0
    }

    /// Decode the active [`VideoMode`] from `0x60`.
    #[inline]
    pub const fn video_mode(&self) -> VideoMode {
        match self.video_mode_reg & 0xE0 {
            0xE0 => VideoMode::Color4bppPacked,
            0xC0 => VideoMode::Color4bppPlanar,
            0x80 | 0xA0 => VideoMode::Color2bpp,
            _ => VideoMode::Mono2bpp,
        }
    }

    /// Read a PPU I/O register (`0x00..=0x3F`, `0x60`).
    pub fn read_port(&self, port: u8) -> u8 {
        match port {
            0x00 => self.disp_ctrl,
            0x01 => self.bg_color,
            0x02 => self.cur_line,
            0x03 => self.line_compare,
            0x04 => self.spr_base,
            0x05 => self.spr_first,
            0x06 => self.spr_count,
            0x07 => self.map_base,
            0x08..=0x0B => self.scr2_win[usize::from(port - 0x08)],
            0x0C..=0x0F => self.spr_win[usize::from(port - 0x0C)],
            0x10 => self.scr1_scroll[0],
            0x11 => self.scr1_scroll[1],
            0x12 => self.scr2_scroll[0],
            0x13 => self.scr2_scroll[1],
            0x14 => self.lcd_ctrl,
            0x15 => self.lcd_icons,
            0x16 => self.lcd_vtotal,
            0x17 => self.lcd_vsync,
            0x1A => self.lcd_seg,
            0x1C..=0x1F => self.mono_shades[usize::from(port - 0x1C)],
            0x20..=0x3F => self.mono_palettes[usize::from(port - 0x20)],
            0x60 => self.video_mode_reg,
            _ => 0,
        }
    }

    /// Write a PPU I/O register (`0x00..=0x3F`, `0x60`).
    pub fn write_port(&mut self, port: u8, val: u8, is_wsc_hardware: bool) {
        match port {
            0x00 => self.disp_ctrl = val,
            0x01 => self.bg_color = val,
            0x02 => {} // read-only current scanline
            0x03 => self.line_compare = val,
            0x04 => self.spr_base = val & if is_wsc_hardware { 0x3F } else { 0x1F },
            0x05 => self.spr_first = val & 0x7F,
            0x06 => self.spr_count = val,
            0x07 => self.map_base = val & if is_wsc_hardware { 0xFF } else { 0x77 },
            0x08..=0x0B => self.scr2_win[usize::from(port - 0x08)] = val,
            0x0C..=0x0F => self.spr_win[usize::from(port - 0x0C)] = val,
            0x10 => self.scr1_scroll[0] = val,
            0x11 => self.scr1_scroll[1] = val,
            0x12 => self.scr2_scroll[0] = val,
            0x13 => self.scr2_scroll[1] = val,
            0x14 => self.lcd_ctrl = val,
            0x15 => self.lcd_icons = val,
            0x16 => self.lcd_vtotal = val.max(144),
            0x17 => self.lcd_vsync = val,
            0x1A => self.lcd_seg = val,
            0x1C..=0x1F => {
                self.mono_shades[usize::from(port - 0x1C)] = val;
                self.mono_pal_dirty = true;
            }
            0x20..=0x3F => {
                self.mono_palettes[usize::from(port - 0x20)] = val;
                self.mono_pal_dirty = true;
            }
            0x60 if is_wsc_hardware => {
                let next = val & 0xE0;
                if next != self.video_mode_reg {
                    self.video_mode_reg = next;
                    self.color_pal_dirty = true;
                }
            }
            _ => {}
        }
    }

    /// Rebuild the per-scanline 128-bit sprite visibility bitmask from `oam_latch`.
    /// Must be called whenever `oam_latch` changes (VBlank latch, reset, or savestate load).
    pub fn rebuild_oam_cache(&mut self) {
        self.oam_line_mask.fill(0);
        for idx in 0..128usize {
            let sy = self.oam_latch[idx * 4 + 2];
            let bit = 1u128 << idx;
            for dy in 0..8u8 {
                let y = usize::from(sy.wrapping_add(dy));
                if y < SCREEN_HEIGHT {
                    self.oam_line_mask[y] |= bit;
                }
            }
        }
    }

    /// Latch the active sprite attribute table from internal RAM into `oam_latch`
    /// at the start of VBlank (hardware fetches OAM once per frame).
    pub fn latch_oam(&mut self, ram: &[u8; 65_536]) {
        let base = if self.is_color_mode() {
            usize::from(self.spr_base & 0x3F) << 9
        } else {
            usize::from(self.spr_base & 0x1F) << 9
        };
        let ram_mask = if self.is_color_mode() { 0xFFFF } else { 0x3FFF };
        if (base & ram_mask) + 512 <= ram_mask + 1 {
            let start = base & ram_mask;
            self.oam_latch.copy_from_slice(&ram[start..start + 512]);
        } else {
            for i in 0..512 {
                self.oam_latch[i] = ram[(base + i) & ram_mask];
            }
        }
        self.rebuild_oam_cache();
    }

    #[inline]
    fn ensure_palettes(&mut self, ram: &[u8; 65_536], mode: VideoMode) {
        match mode {
            VideoMode::Mono2bpp => {
                if self.mono_pal_dirty {
                    for s in 0..8usize {
                        let reg = self.mono_shades[s >> 1];
                        let val = if s & 1 == 0 { reg & 0x0F } else { reg >> 4 };
                        let lum = 255u8 - val * 17;
                        self.mono_shade_rgba_cache[s] = [lum, lum, lum, 0xFF];
                    }
                    for pal in 0..16usize {
                        let b0 = self.mono_palettes[pal * 2];
                        let b1 = self.mono_palettes[pal * 2 + 1];
                        self.mono_pal_rgba_cache[pal][0] =
                            self.mono_shade_rgba_cache[usize::from(b0 & 0x07)];
                        self.mono_pal_rgba_cache[pal][1] =
                            self.mono_shade_rgba_cache[usize::from((b0 >> 4) & 0x07)];
                        self.mono_pal_rgba_cache[pal][2] =
                            self.mono_shade_rgba_cache[usize::from(b1 & 0x07)];
                        self.mono_pal_rgba_cache[pal][3] =
                            self.mono_shade_rgba_cache[usize::from((b1 >> 4) & 0x07)];
                    }
                    self.mono_pal_dirty = false;
                }
            }
            VideoMode::Color2bpp | VideoMode::Color4bppPlanar | VideoMode::Color4bppPacked => {
                if self.color_pal_dirty {
                    let pal_ram = &ram[0xFE00..0x1_0000];
                    for (i, pair) in pal_ram.as_chunks::<2>().0.iter().enumerate() {
                        let entry = u16::from_le_bytes(*pair);
                        let r = ((entry >> 8) & 0x0F) as u8 * 17;
                        let g = ((entry >> 4) & 0x0F) as u8 * 17;
                        let b = (entry & 0x0F) as u8 * 17;
                        self.color_pal_rgba_cache[i >> 4][i & 0x0F] = [r, g, b, 0xFF];
                    }
                    self.color_pal_dirty = false;
                }
            }
        }
    }

    /// Render visible scanline `y` (`0..144`) into `self.framebuffer`.
    pub fn render_scanline(&mut self, y: usize, ram: &[u8; 65_536]) {
        if y >= SCREEN_HEIGHT {
            return;
        }
        let row_off = y * SCREEN_WIDTH * 4;
        if self.lcd_ctrl & 0x01 == 0 {
            let row = self.framebuffer[row_off..row_off + SCREEN_WIDTH * 4].as_chunks_mut::<4>().0;
            row.fill([0xE8, 0xEC, 0xE8, 0xFF]);
            return;
        }

        let mode = self.video_mode();
        self.ensure_palettes(ram, mode);

        let color_mode = self.is_color_mode();
        let ram_mask = if color_mode { 0xFFFF } else { 0x3FFF };
        let disp_ctrl = self.disp_ctrl;
        let map_base_reg = self.map_base;
        let scr1_scroll = self.scr1_scroll;
        let scr2_scroll = self.scr2_scroll;
        let scr2_win = self.scr2_win;
        let spr_win = self.spr_win;
        let spr_first = self.spr_first;
        let spr_count = self.spr_count;

        let sprite_hits = if disp_ctrl & 0x04 != 0 && spr_count > 0 {
            let count = usize::from(spr_count).min(128);
            let first = u32::from(spr_first & 0x7F);
            let rotated = self.oam_line_mask[y].rotate_right(first);
            let range_mask = if count >= 128 { u128::MAX } else { (1u128 << count) - 1 };
            rotated & range_mask
        } else {
            0
        };

        let bg_rgba = match mode {
            VideoMode::Mono2bpp => self.mono_shade_rgba_cache[usize::from(self.bg_color & 0x07)],
            VideoMode::Color2bpp | VideoMode::Color4bppPlanar | VideoMode::Color4bppPacked => {
                let bg = usize::from(self.bg_color);
                self.color_pal_rgba_cache[bg >> 4][bg & 0x0F]
            }
        };
        let pal_table = match mode {
            VideoMode::Mono2bpp => &self.mono_pal_rgba_cache,
            VideoMode::Color2bpp | VideoMode::Color4bppPlanar | VideoMode::Color4bppPacked => {
                &self.color_pal_rgba_cache
            }
        };

        let line_rgba: &mut [[u8; 4]; SCREEN_WIDTH] = self.framebuffer
            [row_off..row_off + SCREEN_WIDTH * 4]
            .as_chunks_mut::<4>()
            .0
            .try_into()
            .expect("scanline width");
        line_rgba.fill(bg_rgba);

        // 1. Screen 1 (Background)
        if disp_ctrl & 0x01 != 0 {
            let map_base = if color_mode {
                usize::from(map_base_reg & 0x0F) << 11
            } else {
                usize::from(map_base_reg & 0x07) << 11
            };
            draw_tilemap_line(
                y,
                ram,
                ram_mask,
                color_mode,
                mode,
                disp_ctrl,
                scr2_win,
                pal_table,
                map_base,
                scr1_scroll[0],
                scr1_scroll[1],
                false,
                line_rgba,
                None,
            );
        }

        let mut scr2_opaque = [false; SCREEN_WIDTH];

        // 2. Screen 2 (Foreground, with optional inside/outside window)
        if disp_ctrl & 0x02 != 0 {
            let map_base = if color_mode {
                usize::from((map_base_reg >> 4) & 0x0F) << 11
            } else {
                usize::from((map_base_reg >> 4) & 0x07) << 11
            };
            draw_tilemap_line(
                y,
                ram,
                ram_mask,
                color_mode,
                mode,
                disp_ctrl,
                scr2_win,
                pal_table,
                map_base,
                scr2_scroll[0],
                scr2_scroll[1],
                true,
                line_rgba,
                if sprite_hits != 0 { Some(&mut scr2_opaque) } else { None },
            );
        }

        // 3. Sprites (up to 32 active sprites on this scanline)
        if sprite_hits != 0 {
            draw_sprites_line(
                y,
                ram,
                ram_mask,
                mode,
                disp_ctrl,
                spr_win,
                spr_first,
                sprite_hits,
                &self.oam_latch,
                pal_table,
                &scr2_opaque,
                line_rgba,
            );
        }
    }

    /// Write the framebuffer into `dst` (RGBA8888) in either horizontal
    /// (`224×144`) or 90°-CCW vertical (`144×224`) orientation.
    pub fn write_picture_rgba(&self, orientation: Orientation, dst: &mut [u8]) {
        match orientation {
            Orientation::Horizontal => {
                let n = dst.len().min(self.framebuffer.len());
                dst[..n].copy_from_slice(&self.framebuffer[..n]);
            }
            Orientation::Vertical => {
                // Rotate 90° counter-clockwise: (x, y) -> (y, SCREEN_WIDTH - 1 - x)
                // Output dimensions: width = SCREEN_HEIGHT (144), height = SCREEN_WIDTH (224).
                let out_w = SCREEN_HEIGHT;
                let src_px = self.framebuffer.as_chunks::<4>().0;
                let dst_px = dst.as_chunks_mut::<4>().0;
                for y in 0..SCREEN_HEIGHT {
                    let row = &src_px[y * SCREEN_WIDTH..(y + 1) * SCREEN_WIDTH];
                    for (x, &rgba) in row.iter().enumerate() {
                        let dst_idx = (SCREEN_WIDTH - 1 - x) * out_w + y;
                        if dst_idx < dst_px.len() {
                            dst_px[dst_idx] = rgba;
                        }
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_tilemap_line(
    y: usize,
    ram: &[u8; 65_536],
    ram_mask: usize,
    color_mode: bool,
    mode: VideoMode,
    disp_ctrl: u8,
    scr2_win: [u8; 4],
    pal_table: &[[[u8; 4]; 16]; 16],
    map_base: usize,
    scroll_x: u8,
    scroll_y: u8,
    is_scr2: bool,
    line_rgba: &mut [[u8; 4]; SCREEN_WIDTH],
    mut scr2_opaque: Option<&mut [bool; SCREEN_WIDTH]>,
) {
    let win_en = is_scr2 && (disp_ctrl & 0x20 != 0);
    let win_out = disp_ctrl & 0x10 != 0;
    let wy = y as u8;
    let in_win_y = wy >= scr2_win[1] && wy <= scr2_win[3];
    if win_en && !win_out && !in_win_y {
        // Inside-only window does not intersect this scanline: skip entire layer.
        return;
    }
    // When `win_out` is set and `!in_win_y`, every pixel on this scanline is
    // outside the window, so no per-pixel window check is needed.
    let effective_win = win_en && in_win_y;
    let win_x0 = scr2_win[0];
    let win_x1 = scr2_win[2];

    let map_y = y.wrapping_add(usize::from(scroll_y)) & 0xFF;
    let tile_row_base = map_base + (map_y >> 3) * 64;
    let fine_y = map_y & 7;
    let is_4bpp = matches!(mode, VideoMode::Color4bppPlanar | VideoMode::Color4bppPacked);

    // Walk the scanline tile-by-tile (28 or 29 tiles per 224-pixel line).
    let mut screen_x = 0usize;
    let mut map_x = usize::from(scroll_x);

    while screen_x < SCREEN_WIDTH {
        let tile_x = (map_x >> 3) & 31;
        let start_fine_x = map_x & 7;
        let span = (8 - start_fine_x).min(SCREEN_WIDTH - screen_x);

        let entry_addr = (tile_row_base + tile_x * 2) & ram_mask & !1;
        let attr = u16::from_le_bytes([ram[entry_addr], ram[entry_addr + 1]]);

        let tile_idx = usize::from(attr & 0x01FF);
        let palette = usize::from((attr >> 9) & 0x0F);
        let bank = if color_mode { usize::from((attr >> 13) & 1) } else { 0 };
        let hflip = attr & 0x4000 != 0;
        let vflip = attr & 0x8000 != 0;
        let py = if vflip { 7 - fine_y } else { fine_y };

        let zero_transparent = is_4bpp || (palette & 4) != 0;

        let pixels = decode_tile_row(ram, ram_mask, mode, bank, tile_idx, py, hflip);
        if zero_transparent && u64::from_ne_bytes(pixels) == 0 {
            screen_x += span;
            map_x = (map_x + span) & 0xFF;
            continue;
        }

        let pal = &pal_table[palette];
        let dst = &mut line_rgba[screen_x..screen_x + span];
        let src = &pixels[start_fine_x..start_fine_x + span];

        if !effective_win {
            if !zero_transparent {
                if let Some(ref mut mask) = scr2_opaque {
                    let dst_mask = &mut mask[screen_x..screen_x + span];
                    for ((out_px, out_m), &c) in
                        dst.iter_mut().zip(dst_mask.iter_mut()).zip(src.iter())
                    {
                        *out_px = pal[usize::from(c & 0x0F)];
                        *out_m = true;
                    }
                } else if span == 8 {
                    let out: &mut [[u8; 4]; 8] = dst.try_into().unwrap();
                    for i in 0..8 {
                        out[i] = pal[usize::from(pixels[i] & 0x0F)];
                    }
                } else {
                    for (out_px, &c) in dst.iter_mut().zip(src.iter()) {
                        *out_px = pal[usize::from(c & 0x0F)];
                    }
                }
            } else if let Some(ref mut mask) = scr2_opaque {
                let dst_mask = &mut mask[screen_x..screen_x + span];
                if span == 8 {
                    let out: &mut [[u8; 4]; 8] = dst.try_into().unwrap();
                    let out_m: &mut [bool; 8] = dst_mask.try_into().unwrap();
                    for i in 0..8 {
                        let c = pixels[i];
                        if c != 0 {
                            out[i] = pal[usize::from(c & 0x0F)];
                            out_m[i] = true;
                        }
                    }
                } else {
                    for ((out_px, out_m), &c) in
                        dst.iter_mut().zip(dst_mask.iter_mut()).zip(src.iter())
                    {
                        if c != 0 {
                            *out_px = pal[usize::from(c & 0x0F)];
                            *out_m = true;
                        }
                    }
                }
            } else if span == 8 {
                let out: &mut [[u8; 4]; 8] = dst.try_into().unwrap();
                for i in 0..8 {
                    let c = pixels[i];
                    if c != 0 {
                        out[i] = pal[usize::from(c & 0x0F)];
                    }
                }
            } else {
                for (out_px, &c) in dst.iter_mut().zip(src.iter()) {
                    if c != 0 {
                        *out_px = pal[usize::from(c & 0x0F)];
                    }
                }
            }
        } else {
            for (i, &c) in src.iter().enumerate() {
                let sx = screen_x + i;
                let wx = sx as u8;
                let inside = wx >= win_x0 && wx <= win_x1;
                if (!win_out && !inside) || (win_out && inside) {
                    continue;
                }
                if zero_transparent && c == 0 {
                    continue;
                }
                dst[i] = pal[usize::from(c & 0x0F)];
                if let Some(ref mut mask) = scr2_opaque {
                    mask[sx] = true;
                }
            }
        }

        screen_x += span;
        map_x = (map_x + span) & 0xFF;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_sprites_line(
    y: usize,
    ram: &[u8; 65_536],
    ram_mask: usize,
    mode: VideoMode,
    disp_ctrl: u8,
    spr_win: [u8; 4],
    spr_first: u8,
    mut sprite_hits: u128,
    oam_latch: &[u8; 512],
    pal_table: &[[[u8; 4]; 16]; 16],
    scr2_opaque: &[bool; SCREEN_WIDTH],
    line_rgba: &mut [[u8; 4]; SCREEN_WIDTH],
) {
    let spr_win_en = disp_ctrl & 0x08 != 0;
    let wy = y as u8;
    let in_win_y = wy >= spr_win[1] && wy <= spr_win[3];
    let win_x0 = spr_win[0];
    let win_x1 = spr_win[2];

    // Collect up to 32 active sprites intersecting scanline `y` in order from `spr_first`.
    let mut active: [usize; 32] = [0; 32];
    let mut active_len = 0usize;
    let first = usize::from(spr_first);
    while sprite_hits != 0 && active_len < 32 {
        let i = sprite_hits.trailing_zeros() as usize;
        sprite_hits &= sprite_hits - 1;
        active[active_len] = (first + i) & 0x7F;
        active_len += 1;
    }

    // Draw back-to-front so earlier sprites (lower index) take priority over later ones.
    for &idx in active[..active_len].iter().rev() {
        let base = idx * 4;
        let attr = u16::from_le_bytes([oam_latch[base], oam_latch[base + 1]]);
        let sy = oam_latch[base + 2];
        let sx = oam_latch[base + 3];

        let tile_idx = usize::from(attr & 0x01FF);
        // Sprites always use palettes 8..=15 and tile bank 0.
        let palette = 8 + usize::from((attr >> 9) & 0x07);
        let clip_outside = attr & 0x1000 != 0;
        let front_of_scr2 = attr & 0x2000 != 0;
        let hflip = attr & 0x4000 != 0;
        let vflip = attr & 0x8000 != 0;

        let dy = usize::from(wy.wrapping_sub(sy));
        let py = if vflip { 7 - dy } else { dy };

        let pixels = decode_tile_row(ram, ram_mask, mode, 0, tile_idx, py, hflip);
        let zero_transparent = match mode {
            VideoMode::Mono2bpp | VideoMode::Color2bpp => (palette & 4) != 0,
            VideoMode::Color4bppPlanar | VideoMode::Color4bppPacked => true,
        };
        if zero_transparent && u64::from_ne_bytes(pixels) == 0 {
            continue;
        }
        let pal = &pal_table[palette];

        for (dx, &color_idx) in pixels.iter().enumerate() {
            if zero_transparent && color_idx == 0 {
                continue;
            }
            let screen_x = usize::from(sx.wrapping_add(dx as u8));
            if screen_x >= SCREEN_WIDTH {
                continue;
            }
            if !front_of_scr2 && scr2_opaque[screen_x] {
                continue;
            }
            if spr_win_en {
                let wx = screen_x as u8;
                let inside = in_win_y && wx >= win_x0 && wx <= win_x1;
                // Bit 12 matches Screen 2 window bit 4:
                // 0 = draw only inside window, 1 = draw only outside window.
                if (clip_outside && inside) || (!clip_outside && !inside) {
                    continue;
                }
            }
            line_rgba[screen_x] = pal[usize::from(color_idx & 0x0F)];
        }
    }
}

/// Precomputed 8-pixel planar bit-spreading table (normal order: bit 7 -> byte 0).
const PLANAR_LUT: [u64; 256] = build_planar_lut(false);
/// Precomputed 8-pixel planar bit-spreading table (horizontal flip: bit 0 -> byte 0).
const PLANAR_LUT_FLIP: [u64; 256] = build_planar_lut(true);

const fn build_planar_lut(flip: bool) -> [u64; 256] {
    let mut table = [0u64; 256];
    let mut b = 0usize;
    while b < 256 {
        let mut word = 0u64;
        let mut i = 0usize;
        while i < 8 {
            let shift = if flip { i } else { 7 - i };
            let bit = ((b >> shift) & 1) as u64;
            word |= bit << (i * 8);
            i += 1;
        }
        table[b] = word;
        b += 1;
    }
    table
}

/// Decode all 8 colour indices of one tile row at once (applying `hflip` when set).
#[inline(always)]
fn decode_tile_row(
    ram: &[u8; 65_536],
    ram_mask: usize,
    mode: VideoMode,
    bank: usize,
    tile_idx: usize,
    py: usize,
    hflip: bool,
) -> [u8; 8] {
    match mode {
        VideoMode::Mono2bpp | VideoMode::Color2bpp => {
            let base = if bank == 0 { 0x2000 } else { 0x4000 };
            let off = (base + tile_idx * 16 + py * 2) & ram_mask & !1;
            let p0 = ram[off];
            let p1 = ram[off + 1];
            if (p0 | p1) == 0 {
                return [0; 8];
            }
            let tbl = if hflip { &PLANAR_LUT_FLIP } else { &PLANAR_LUT };
            let word = tbl[usize::from(p0)] | (tbl[usize::from(p1)] << 1);
            word.to_le_bytes()
        }
        VideoMode::Color4bppPlanar => {
            let base = if bank == 0 { 0x4000 } else { 0x8000 };
            let off = (base + tile_idx * 32 + py * 4) & ram_mask & !3;
            let p0 = ram[off];
            let p1 = ram[off + 1];
            let p2 = ram[off + 2];
            let p3 = ram[off + 3];
            if (p0 | p1 | p2 | p3) == 0 {
                return [0; 8];
            }
            let tbl = if hflip { &PLANAR_LUT_FLIP } else { &PLANAR_LUT };
            let word = tbl[usize::from(p0)]
                | (tbl[usize::from(p1)] << 1)
                | (tbl[usize::from(p2)] << 2)
                | (tbl[usize::from(p3)] << 3);
            word.to_le_bytes()
        }
        VideoMode::Color4bppPacked => {
            let base = if bank == 0 { 0x4000 } else { 0x8000 };
            let off = (base + tile_idx * 32 + py * 4) & ram_mask & !3;
            let b0 = ram[off];
            let b1 = ram[off + 1];
            let b2 = ram[off + 2];
            let b3 = ram[off + 3];
            if (b0 | b1 | b2 | b3) == 0 {
                return [0; 8];
            }
            if !hflip {
                [b0 >> 4, b0 & 0x0F, b1 >> 4, b1 & 0x0F, b2 >> 4, b2 & 0x0F, b3 >> 4, b3 & 0x0F]
            } else {
                [b3 & 0x0F, b3 >> 4, b2 & 0x0F, b2 >> 4, b1 & 0x0F, b1 >> 4, b0 & 0x0F, b0 >> 4]
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_4bpp_packed_tile_and_sprite_render_expected_pixels() {
        let mut ram = Box::new([0u8; 65_536]);
        let mut disp = Display::new();
        disp.write_port(0x60, 0xE0, true); // 4bpp packed colour mode
        disp.write_port(0x00, 0x05, true); // Screen 1 + Sprites enabled
        disp.write_port(0x07, 0x02, true); // Screen 1 tilemap at 0x1000
        disp.write_port(0x04, 0x06, true); // Sprite table at 0x0C00
        disp.write_port(0x05, 0, true);
        disp.write_port(0x06, 1, true);

        // Palette 0 colour 1 = pure red (0x0F00), Palette 8 colour 2 = pure blue (0x000F)
        ram[0xFE00 + 2] = 0x00;
        ram[0xFE00 + 3] = 0x0F;
        ram[0xFE00 + 8 * 32 + 4] = 0x0F;
        ram[0xFE00 + 8 * 32 + 5] = 0x00;
        disp.mark_color_palette_dirty();

        // Tile 1 at 0x4000 + 32: row 0 pixels 0..1 = 0x11 (colour 1)
        ram[0x4000 + 32] = 0x11;
        // Tile 2 at 0x4000 + 64: row 0 pixel 0 = 2, pixel 1 = 0 (transparent)
        ram[0x4000 + 64] = 0x20;

        // Screen 1 entry (0, 0) = tile 1, palette 0
        ram[0x1000] = 1;
        ram[0x1001] = 0;

        // Sprite 0 at (0, 0): tile 2, palette 0 (-> pal 8), priority front
        ram[0x0C00] = 2;
        ram[0x0C01] = 0x20;
        ram[0x0C02] = 0; // Y
        ram[0x0C03] = 0; // X

        disp.latch_oam(&ram);
        disp.render_scanline(0, &ram);

        // Pixel (0, 0) = sprite blue, Pixel (1, 0) = screen 1 red (sprite pixel 1 transparent)
        assert_eq!(&disp.framebuffer[0..4], &[0x00, 0x00, 0xFF, 0xFF]);
        assert_eq!(&disp.framebuffer[4..8], &[0xFF, 0x00, 0x00, 0xFF]);
    }

    #[test]
    fn screen2_window_clips_inside_or_outside_per_bits_4_and_5() {
        let mut ram = Box::new([0u8; 65_536]);
        let mut disp = Display::new();
        disp.write_port(0x60, 0xE0, true);
        disp.write_port(0x07, 0x20, true); // Screen 2 at 0x1000
        disp.write_port(0x08, 2, true); // x0 = 2
        disp.write_port(0x09, 0, true); // y0 = 0
        disp.write_port(0x0A, 3, true); // x1 = 3
        disp.write_port(0x0B, 0, true); // y1 = 0
        // Palette 0 colour 1 = green (0x00F0), backdrop = black (0x0000)
        ram[0xFE00 + 2] = 0xF0;
        ram[0xFE00 + 3] = 0x00;
        disp.mark_color_palette_dirty();
        // Tile 1 row 0 = all colour 1
        ram[0x4000 + 32..0x4000 + 36].fill(0x11);
        ram[0x1000] = 1;

        // Draw Screen 2 INSIDE window only (bit 5 = 1, bit 4 = 0 -> 0x22)
        disp.write_port(0x00, 0x22, true);
        disp.render_scanline(0, &ram);
        assert_eq!(&disp.framebuffer[4..8], &[0x00, 0x00, 0x00, 0xFF]); // x=1 outside
        assert_eq!(&disp.framebuffer[8..12], &[0x00, 0xFF, 0x00, 0xFF]); // x=2 inside

        // Draw Screen 2 OUTSIDE window only (bit 5 = 1, bit 4 = 1 -> 0x32)
        disp.write_port(0x00, 0x32, true);
        disp.render_scanline(0, &ram);
        assert_eq!(&disp.framebuffer[4..8], &[0x00, 0xFF, 0x00, 0xFF]); // x=1 outside
        assert_eq!(&disp.framebuffer[8..12], &[0x00, 0x00, 0x00, 0xFF]); // x=2 inside
    }

    #[test]
    fn sprite_window_bit12_clips_inside_when_0_and_outside_when_1() {
        let mut ram = Box::new([0u8; 65_536]);
        let mut disp = Display::new();
        disp.write_port(0x60, 0xE0, true); // 4bpp packed
        disp.write_port(0x00, 0x0C, true); // Sprites + Sprite window enabled
        disp.write_port(0x04, 0x06, true); // OAM at 0x0C00
        disp.write_port(0x05, 0, true);
        disp.write_port(0x06, 2, true);
        // Sprite window covers x = 0..=7, y = 0..=7
        disp.write_port(0x0C, 0, true);
        disp.write_port(0x0D, 0, true);
        disp.write_port(0x0E, 7, true);
        disp.write_port(0x0F, 7, true);

        // Palette 8 colour 1 = red, colour 2 = green
        ram[0xFE00 + 8 * 32 + 2] = 0x00;
        ram[0xFE00 + 8 * 32 + 3] = 0x0F;
        ram[0xFE00 + 8 * 32 + 4] = 0xF0;
        ram[0xFE00 + 8 * 32 + 5] = 0x00;
        disp.mark_color_palette_dirty();

        // Tile 1 = all colour 1, Tile 2 = all colour 2
        ram[0x4000 + 32..0x4000 + 36].fill(0x11);
        ram[0x4000 + 64..0x4000 + 68].fill(0x22);

        // Sprite 0 at x=4..11: tile 1, bit 12 = 0 (draw INSIDE window x=4..7 only)
        ram[0x0C00] = 1;
        ram[0x0C01] = 0x20;
        ram[0x0C02] = 0;
        ram[0x0C03] = 4;

        // Sprite 1 at x=4..11: tile 2, bit 12 = 1 (draw OUTSIDE window x=8..11 only)
        ram[0x0C04] = 2;
        ram[0x0C05] = 0x30;
        ram[0x0C06] = 0;
        ram[0x0C07] = 4;

        disp.latch_oam(&ram);
        disp.render_scanline(0, &ram);

        // x=4 (inside window): sprite 0 (red) visible, sprite 1 (green) clipped
        assert_eq!(&disp.framebuffer[4 * 4..4 * 4 + 4], &[0xFF, 0x00, 0x00, 0xFF]);
        // x=8 (outside window): sprite 0 (red) clipped, sprite 1 (green) visible
        assert_eq!(&disp.framebuffer[8 * 4..8 * 4 + 4], &[0x00, 0xFF, 0x00, 0xFF]);
    }

    #[test]
    fn planar_lut_matches_reference_bit_extraction() {
        let mut ram = Box::new([0u8; 65_536]);
        let mut seed = 0xCAFE_BABE_1234_5678u64;
        for b in &mut ram[0x2000..0xC000] {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            *b = (seed >> 32) as u8;
        }
        for mode in [
            VideoMode::Mono2bpp,
            VideoMode::Color2bpp,
            VideoMode::Color4bppPlanar,
            VideoMode::Color4bppPacked,
        ] {
            let ram_mask = if matches!(mode, VideoMode::Mono2bpp) { 0x3FFF } else { 0xFFFF };
            for bank in 0..=1usize {
                if matches!(mode, VideoMode::Mono2bpp) && bank == 1 {
                    continue;
                }
                for tile in [0usize, 1, 17, 255, 511] {
                    for py in 0..8usize {
                        for hflip in [false, true] {
                            let got = decode_tile_row(&ram, ram_mask, mode, bank, tile, py, hflip);
                            let mut want = [0u8; 8];
                            for (i, slot) in want.iter_mut().enumerate() {
                                let px = if hflip { 7 - i } else { i };
                                *slot = match mode {
                                    VideoMode::Mono2bpp | VideoMode::Color2bpp => {
                                        let base = if bank == 0 { 0x2000 } else { 0x4000 };
                                        let off = (base + tile * 16 + py * 2) & ram_mask;
                                        let shift = 7 - px;
                                        ((ram[off] >> shift) & 1)
                                            | (((ram[(off + 1) & ram_mask] >> shift) & 1) << 1)
                                    }
                                    VideoMode::Color4bppPlanar => {
                                        let base = if bank == 0 { 0x4000 } else { 0x8000 };
                                        let off = (base + tile * 32 + py * 4) & ram_mask;
                                        let shift = 7 - px;
                                        ((ram[off] >> shift) & 1)
                                            | (((ram[(off + 1) & ram_mask] >> shift) & 1) << 1)
                                            | (((ram[(off + 2) & ram_mask] >> shift) & 1) << 2)
                                            | (((ram[(off + 3) & ram_mask] >> shift) & 1) << 3)
                                    }
                                    VideoMode::Color4bppPacked => {
                                        let base = if bank == 0 { 0x4000 } else { 0x8000 };
                                        let off =
                                            (base + tile * 32 + py * 4 + (px >> 1)) & ram_mask;
                                        let byte = ram[off];
                                        if px & 1 == 0 { byte >> 4 } else { byte & 0x0F }
                                    }
                                };
                            }
                            assert_eq!(
                                got, want,
                                "mode={mode:?} bank={bank} tile={tile} py={py} hflip={hflip}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn oam_line_mask_cache_matches_full_scan_for_wrapping_spr_first_and_y_wrap() {
        let mut ram = Box::new([0u8; 65_536]);
        let mut disp = Display::new();
        disp.write_port(0x60, 0xE0, true);
        disp.write_port(0x04, 0x06, true); // OAM at 0x0C00

        // Fill all 128 OAM slots with deterministic Y positions including wraparound (249..=255)
        // and >32 sprites stacked on scanline 10.
        let mut seed = 0xDEAD_BEEF_1357_2468u64;
        for idx in 0..128usize {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let sy = if idx % 3 == 0 {
                10
            } else if idx % 7 == 0 {
                252 + (idx % 4) as u8
            } else {
                (seed >> 32) as u8
            };
            ram[0x0C00 + idx * 4 + 2] = sy;
        }
        disp.latch_oam(&ram);

        for spr_first in [0u8, 1, 63, 100, 127] {
            for spr_count in [0u8, 1, 17, 64, 128, 200] {
                let count = usize::from(spr_count).min(128);
                let first = u32::from(spr_first & 0x7F);
                let range_mask = if count >= 128 { u128::MAX } else { (1u128 << count) - 1 };

                for y in 0..SCREEN_HEIGHT {
                    let wy = y as u8;
                    let mut ref_active = Vec::new();
                    for i in 0..count {
                        let idx = (usize::from(spr_first) + i) & 0x7F;
                        if wy.wrapping_sub(disp.oam_latch[idx * 4 + 2]) < 8 {
                            ref_active.push(idx);
                            if ref_active.len() == 32 {
                                break;
                            }
                        }
                    }

                    let mut hits = disp.oam_line_mask[y].rotate_right(first) & range_mask;
                    let mut got_active = Vec::new();
                    while hits != 0 && got_active.len() < 32 {
                        let i = hits.trailing_zeros() as usize;
                        hits &= hits - 1;
                        got_active.push((usize::from(spr_first) + i) & 0x7F);
                    }
                    assert_eq!(
                        got_active, ref_active,
                        "mismatch at y={y} spr_first={spr_first} spr_count={spr_count}"
                    );
                }
            }
        }
    }
}
