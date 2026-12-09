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
}

impl Default for Display {
    fn default() -> Self {
        Self::new()
    }
}

impl Display {
    /// Create a fresh PPU with power-on defaults.
    pub fn new() -> Self {
        Self {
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
        }
    }

    /// Reset display registers to power-on state.
    pub fn reset(&mut self) {
        *self = Self::new();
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
            0x1C..=0x1F => self.mono_shades[usize::from(port - 0x1C)] = val,
            0x20..=0x3F => self.mono_palettes[usize::from(port - 0x20)] = val,
            0x60 if is_wsc_hardware => self.video_mode_reg = val & 0xE0,
            _ => {}
        }
    }

    /// Latch the active sprite attribute table from internal RAM into `oam_latch`
    /// at the start of VBlank (hardware fetches OAM once per frame).
    pub fn latch_oam(&mut self, ram: &[u8]) {
        let base = if self.is_color_mode() {
            usize::from(self.spr_base & 0x3F) << 9
        } else {
            usize::from(self.spr_base & 0x1F) << 9
        };
        let ram_mask = if self.is_color_mode() { 0xFFFF } else { 0x3FFF };
        for i in 0..512 {
            self.oam_latch[i] = ram[(base + i) & ram_mask];
        }
    }

    /// Render visible scanline `y` (`0..144`) into `self.framebuffer`.
    pub fn render_scanline(&mut self, y: usize, ram: &[u8]) {
        if y >= SCREEN_HEIGHT {
            return;
        }
        let row_off = y * SCREEN_WIDTH * 4;
        if self.lcd_ctrl & 0x01 == 0 {
            // LCD off: blank light grey/off-white reflective panel.
            for px in 0..SCREEN_WIDTH {
                let o = row_off + px * 4;
                self.framebuffer[o] = 0xE8;
                self.framebuffer[o + 1] = 0xEC;
                self.framebuffer[o + 2] = 0xE8;
                self.framebuffer[o + 3] = 0xFF;
            }
            return;
        }

        let mode = self.video_mode();
        let ram_mask = if self.is_color_mode() { 0xFFFF } else { 0x3FFF };
        let bg_rgba = self.backdrop_rgba(ram, mode);

        let mut line_rgba = [bg_rgba; SCREEN_WIDTH];
        // Track whether Screen 2 drew an opaque pixel at x (for sprite behind-Scr2 priority).
        let mut scr2_opaque = [false; SCREEN_WIDTH];

        // 1. Screen 1 (Background)
        if self.disp_ctrl & 0x01 != 0 {
            let map_base = if self.is_color_mode() {
                usize::from(self.map_base & 0x0F) << 11
            } else {
                usize::from(self.map_base & 0x07) << 11
            };
            self.draw_tilemap_line(
                y,
                ram,
                ram_mask,
                mode,
                map_base,
                self.scr1_scroll[0],
                self.scr1_scroll[1],
                false,
                &mut line_rgba,
                None,
            );
        }

        // 2. Screen 2 (Foreground, with optional inside/outside window)
        if self.disp_ctrl & 0x02 != 0 {
            let map_base = if self.is_color_mode() {
                usize::from((self.map_base >> 4) & 0x0F) << 11
            } else {
                usize::from((self.map_base >> 4) & 0x07) << 11
            };
            self.draw_tilemap_line(
                y,
                ram,
                ram_mask,
                mode,
                map_base,
                self.scr2_scroll[0],
                self.scr2_scroll[1],
                true,
                &mut line_rgba,
                Some(&mut scr2_opaque),
            );
        }

        // 3. Sprites (up to 32 active sprites on this scanline)
        if self.disp_ctrl & 0x04 != 0 && self.spr_count > 0 {
            self.draw_sprites_line(y, ram, ram_mask, mode, &scr2_opaque, &mut line_rgba);
        }

        for (x, rgba) in line_rgba.iter().enumerate() {
            let o = row_off + x * 4;
            self.framebuffer[o..o + 4].copy_from_slice(rgba);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tilemap_line(
        &self,
        y: usize,
        ram: &[u8],
        ram_mask: usize,
        mode: VideoMode,
        map_base: usize,
        scroll_x: u8,
        scroll_y: u8,
        is_scr2: bool,
        line_rgba: &mut [[u8; 4]; SCREEN_WIDTH],
        mut scr2_opaque: Option<&mut [bool; SCREEN_WIDTH]>,
    ) {
        let win_en = is_scr2 && (self.disp_ctrl & 0x20 != 0);
        let win_out = self.disp_ctrl & 0x10 != 0;
        let wy = y as u8;
        let in_win_y = wy >= self.scr2_win[1] && wy <= self.scr2_win[3];

        let map_y = y.wrapping_add(usize::from(scroll_y)) & 0xFF;
        let tile_y = map_y >> 3;
        let fine_y = map_y & 7;

        for x in 0..SCREEN_WIDTH {
            if win_en {
                let wx = x as u8;
                let inside = in_win_y && wx >= self.scr2_win[0] && wx <= self.scr2_win[2];
                if (!win_out && !inside) || (win_out && inside) {
                    continue;
                }
            }

            let map_x = x.wrapping_add(usize::from(scroll_x)) & 0xFF;
            let tile_x = map_x >> 3;
            let fine_x = map_x & 7;

            let entry_addr = (map_base + ((tile_y * 32 + tile_x) * 2)) & ram_mask;
            let attr = u16::from_le_bytes([ram[entry_addr], ram[(entry_addr + 1) & ram_mask]]);

            let tile_idx = usize::from(attr & 0x01FF);
            let palette = usize::from((attr >> 9) & 0x0F);
            let bank = if self.is_color_mode() { usize::from((attr >> 13) & 1) } else { 0 };
            let hflip = attr & 0x4000 != 0;
            let vflip = attr & 0x8000 != 0;

            let px = if hflip { 7 - fine_x } else { fine_x };
            let py = if vflip { 7 - fine_y } else { fine_y };
            let color_idx = fetch_tile_pixel(ram, ram_mask, mode, bank, tile_idx, px, py);

            if is_transparent(mode, palette, color_idx) {
                continue;
            }
            line_rgba[x] = self.palette_rgba(ram, mode, palette, color_idx);
            if let Some(ref mut mask) = scr2_opaque {
                mask[x] = true;
            }
        }
    }

    fn draw_sprites_line(
        &self,
        y: usize,
        ram: &[u8],
        ram_mask: usize,
        mode: VideoMode,
        scr2_opaque: &[bool; SCREEN_WIDTH],
        line_rgba: &mut [[u8; 4]; SCREEN_WIDTH],
    ) {
        let spr_win_en = self.disp_ctrl & 0x08 != 0;
        let wy = y as u8;
        let in_win_y = wy >= self.spr_win[1] && wy <= self.spr_win[3];

        // Collect up to 32 sprites intersecting scanline `y` in order from `spr_first`.
        let count = usize::from(self.spr_count).min(128);
        let mut active: [usize; 32] = [0; 32];
        let mut active_len = 0usize;

        for i in 0..count {
            let idx = (usize::from(self.spr_first) + i) & 0x7F;
            let sy = self.oam_latch[idx * 4 + 2];
            let dy = wy.wrapping_sub(sy);
            if dy < 8 {
                active[active_len] = idx;
                active_len += 1;
                if active_len == 32 {
                    break;
                }
            }
        }

        // Draw back-to-front so earlier sprites (lower index) take priority over later ones.
        for &idx in active[..active_len].iter().rev() {
            let base = idx * 4;
            let attr = u16::from_le_bytes([self.oam_latch[base], self.oam_latch[base + 1]]);
            let sy = self.oam_latch[base + 2];
            let sx = self.oam_latch[base + 3];

            let tile_idx = usize::from(attr & 0x01FF);
            // Sprites always use palettes 8..=15 and tile bank 0.
            let palette = 8 + usize::from((attr >> 9) & 0x07);
            let clip_outside = attr & 0x1000 != 0;
            let front_of_scr2 = attr & 0x2000 != 0;
            let hflip = attr & 0x4000 != 0;
            let vflip = attr & 0x8000 != 0;

            let dy = usize::from(wy.wrapping_sub(sy));
            let py = if vflip { 7 - dy } else { dy };

            for dx in 0..8usize {
                let screen_x = usize::from(sx.wrapping_add(dx as u8));
                if screen_x >= SCREEN_WIDTH {
                    continue;
                }
                if !front_of_scr2 && scr2_opaque[screen_x] {
                    continue;
                }
                if spr_win_en {
                    let wx = screen_x as u8;
                    let inside = in_win_y && wx >= self.spr_win[0] && wx <= self.spr_win[2];
                    // Bit 12 matches Screen 2 window bit 4:
                    // 0 = draw only inside window, 1 = draw only outside window.
                    if (clip_outside && inside) || (!clip_outside && !inside) {
                        continue;
                    }
                }
                let px = if hflip { 7 - dx } else { dx };
                let color_idx = fetch_tile_pixel(ram, ram_mask, mode, 0, tile_idx, px, py);
                if is_transparent(mode, palette, color_idx) {
                    continue;
                }
                line_rgba[screen_x] = self.palette_rgba(ram, mode, palette, color_idx);
            }
        }
    }

    fn backdrop_rgba(&self, ram: &[u8], mode: VideoMode) -> [u8; 4] {
        match mode {
            VideoMode::Mono2bpp => self.mono_shade_rgba(usize::from(self.bg_color & 0x07)),
            VideoMode::Color2bpp | VideoMode::Color4bppPlanar | VideoMode::Color4bppPacked => {
                let pal = usize::from((self.bg_color >> 4) & 0x0F);
                let col = usize::from(self.bg_color & 0x0F);
                color_ram_rgba(ram, pal, col)
            }
        }
    }

    fn palette_rgba(&self, ram: &[u8], mode: VideoMode, palette: usize, color: u8) -> [u8; 4] {
        match mode {
            VideoMode::Mono2bpp => {
                let pal_byte = self.mono_palettes[palette * 2 + usize::from(color >> 1)];
                let shade_idx =
                    if color & 1 == 0 { pal_byte & 0x07 } else { (pal_byte >> 4) & 0x07 };
                self.mono_shade_rgba(usize::from(shade_idx))
            }
            VideoMode::Color2bpp | VideoMode::Color4bppPlanar | VideoMode::Color4bppPacked => {
                color_ram_rgba(ram, palette, usize::from(color))
            }
        }
    }

    /// Convert a 3-bit mono shade LUT index (`0..=7`) to an RGBA8888 colour.
    /// On the reflective WonderSwan LCD, shade `0` is lightest and `15` is darkest.
    #[inline]
    fn mono_shade_rgba(&self, shade_idx: usize) -> [u8; 4] {
        let reg = self.mono_shades[(shade_idx >> 1) & 3];
        let val = if shade_idx & 1 == 0 { reg & 0x0F } else { (reg >> 4) & 0x0F };
        let lum = 255u8 - (val * 17);
        [lum, lum, lum, 0xFF]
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
                for y in 0..SCREEN_HEIGHT {
                    for x in 0..SCREEN_WIDTH {
                        let src_o = (y * SCREEN_WIDTH + x) * 4;
                        let dst_x = y;
                        let dst_y = SCREEN_WIDTH - 1 - x;
                        let dst_o = (dst_y * out_w + dst_x) * 4;
                        if dst_o + 4 <= dst.len() {
                            dst[dst_o..dst_o + 4]
                                .copy_from_slice(&self.framebuffer[src_o..src_o + 4]);
                        }
                    }
                }
            }
        }
    }
}

/// On WonderSwan, in 2bpp modes (both mono and WSC 2bpp), colour index `0` is
/// transparent ONLY for palettes `4..=7` and `12..=15` (`palette & 4 != 0`),
/// and opaque for palettes `0..=3` and `8..=11`. In 4bpp modes, colour index `0`
/// is always transparent.
#[inline]
const fn is_transparent(mode: VideoMode, palette: usize, color_idx: u8) -> bool {
    if color_idx != 0 {
        return false;
    }
    match mode {
        VideoMode::Mono2bpp | VideoMode::Color2bpp => (palette & 4) != 0,
        VideoMode::Color4bppPlanar | VideoMode::Color4bppPacked => true,
    }
}

/// Fetch one pixel colour index (`0..=3` in 2bpp, `0..=15` in 4bpp) from tile RAM.
#[inline]
fn fetch_tile_pixel(
    ram: &[u8],
    ram_mask: usize,
    mode: VideoMode,
    bank: usize,
    tile_idx: usize,
    px: usize,
    py: usize,
) -> u8 {
    match mode {
        VideoMode::Mono2bpp | VideoMode::Color2bpp => {
            let base = if bank == 0 { 0x2000 } else { 0x4000 };
            let off = (base + tile_idx * 16 + py * 2) & ram_mask;
            let shift = 7 - px;
            let b0 = (ram[off] >> shift) & 1;
            let b1 = (ram[(off + 1) & ram_mask] >> shift) & 1;
            b0 | (b1 << 1)
        }
        VideoMode::Color4bppPlanar => {
            let base = if bank == 0 { 0x4000 } else { 0x8000 };
            let off = (base + tile_idx * 32 + py * 4) & ram_mask;
            let shift = 7 - px;
            let b0 = (ram[off] >> shift) & 1;
            let b1 = (ram[(off + 1) & ram_mask] >> shift) & 1;
            let b2 = (ram[(off + 2) & ram_mask] >> shift) & 1;
            let b3 = (ram[(off + 3) & ram_mask] >> shift) & 1;
            b0 | (b1 << 1) | (b2 << 2) | (b3 << 3)
        }
        VideoMode::Color4bppPacked => {
            let base = if bank == 0 { 0x4000 } else { 0x8000 };
            let off = (base + tile_idx * 32 + py * 4 + (px >> 1)) & ram_mask;
            let byte = ram[off];
            if px & 1 == 0 { byte >> 4 } else { byte & 0x0F }
        }
    }
}

/// Decode one 12-bit RGB entry (`0000 RRRR GGGG BBBB`) from WSC palette RAM (`0xFE00..=0xFFFF`).
#[inline]
fn color_ram_rgba(ram: &[u8], palette: usize, color: usize) -> [u8; 4] {
    let off = 0xFE00 + (palette & 0x0F) * 32 + (color & 0x0F) * 2;
    let entry = u16::from_le_bytes([ram[off], ram[off + 1]]);
    let r = ((entry >> 8) & 0x0F) as u8 * 17;
    let g = ((entry >> 4) & 0x0F) as u8 * 17;
    let b = (entry & 0x0F) as u8 * 17;
    [r, g, b, 0xFF]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_4bpp_packed_tile_and_sprite_render_expected_pixels() {
        let mut ram = vec![0u8; 65_536];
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
        let mut ram = vec![0u8; 65_536];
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
        let mut ram = vec![0u8; 65_536];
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
}
