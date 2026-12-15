//! WonderSwan and WonderSwan Color cartridge loader and Bandai 2001/2003 mapper.
//!
//! Every WonderSwan cartridge carries a 16-byte metadata footer at the final 16
//! bytes of the ROM image (`len - 16..len`). On reset, all banking registers
//! power up to `0xFF` (`0xFFFF` on Bandai 2003) so segment `0xF` (`0xF0000..0xFFFFF`)
//! maps the final 64 KiB bank of the ROM and physical `0xFFFF0` (`FFFF:0000`)
//! executes the reset jump in the footer.
//!
//! Sources:
//! - WSdev Wiki (<https://ws.nesdev.org/>), "ROM header" and "Bandai 2001 / 2003".

use crate::eeprom::{Eeprom, EepromKind};
use crate::rtc::Rtc;

/// Default screen orientation declared by the cartridge footer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Orientation {
    /// Standard horizontal orientation (`224×144`).
    #[default]
    Horizontal,
    /// Vertical orientation rotated 90° counter-clockwise (`144×224`).
    Vertical,
}

/// Cartridge save memory kind declared by footer byte `0x0B`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveKind {
    /// No non-volatile save memory.
    None,
    /// Battery-backed SRAM of the given byte length.
    Sram(usize),
    /// Microwire serial EEPROM.
    Eeprom(EepromKind),
}

/// Parsed 16-byte WonderSwan cartridge footer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// Publisher / developer ID (footer byte 6).
    pub publisher_id: u8,
    /// True if the cartridge targets WonderSwan Color (footer byte 7 != 0).
    pub is_color: bool,
    /// Game ID within the publisher's catalogue (footer byte 8).
    pub game_id: u8,
    /// Game revision (footer byte 9).
    pub revision: u8,
    /// Declared ROM size code (footer byte 10).
    pub rom_size_code: u8,
    /// Declared save memory type (footer byte 11).
    pub save_kind: SaveKind,
    /// Default play orientation (footer byte 12, bit 0).
    pub orientation: Orientation,
    /// True if cartridge uses an 8-bit ROM bus (footer byte 12, bit 1).
    pub rom_bus_8bit: bool,
    /// True if cartridge requests 1-cycle ROM waitstates (footer byte 12, bit 2).
    pub rom_fast_wait: bool,
    /// True if a Seiko S-3511A RTC is present (footer byte 13, bit 0).
    pub has_rtc: bool,
    /// 16-bit checksum stored in footer bytes 14..16.
    pub checksum: u16,
}

impl Header {
    /// Parse the 16-byte footer at the end of `rom`.
    pub fn parse(rom: &[u8]) -> Result<Self, &'static str> {
        if rom.len() < 64 || !rom.len().is_multiple_of(16) {
            return Err("WonderSwan ROM is too small or misaligned");
        }
        let f = &rom[rom.len() - 16..];
        let save_kind = match f[11] {
            0x00 => SaveKind::None,
            0x01 => SaveKind::Sram(8 * 1024),
            0x02 => SaveKind::Sram(32 * 1024),
            0x03 => SaveKind::Sram(128 * 1024),
            0x04 => SaveKind::Sram(256 * 1024),
            0x05 => SaveKind::Sram(512 * 1024),
            0x10 => SaveKind::Eeprom(EepromKind::Kbit1),
            0x20 => SaveKind::Eeprom(EepromKind::Kbit16),
            0x50 => SaveKind::Eeprom(EepromKind::Kbit8),
            _ => SaveKind::None,
        };
        let orientation =
            if f[12] & 0x01 != 0 { Orientation::Vertical } else { Orientation::Horizontal };
        Ok(Self {
            publisher_id: f[6],
            is_color: f[7] != 0,
            game_id: f[8],
            revision: f[9],
            rom_size_code: f[10],
            save_kind,
            orientation,
            rom_bus_8bit: f[12] & 0x02 != 0,
            rom_fast_wait: f[12] & 0x04 != 0,
            has_rtc: f[13] & 0x01 != 0,
            checksum: u16::from_le_bytes([f[14], f[15]]),
        })
    }
}

/// Loaded WonderSwan cartridge with Bandai 2001/2003 banking, SRAM, EEPROM, and RTC.
#[derive(Clone, Debug)]
pub struct Cartridge {
    /// Raw ROM bytes (aligned to 64 KiB banks, plus a trailing 64 KiB `0xFF`
    /// sentinel bank when `bank_base_offset > 0` so every segment lookup is branchless).
    rom: Vec<u8>,
    /// Number of real 64 KiB ROM banks (excluding any trailing `0xFF` sentinel bank).
    num_rom_banks: usize,
    /// Power-of-two bank count mask (`>= 1`) for ROM bank wrapping.
    bank_mask: usize,
    /// Offset in 64 KiB banks from the bottom of the power-of-two space to the start of `rom`
    /// (ensures non-power-of-two ROMs such as 3 MiB / 6 MiB align their final bank to the top).
    bank_base_offset: usize,
    /// Byte offset of the 64 KiB `0xFF` sentinel bank in `rom` (when `bank_base_offset > 0`).
    unmapped_bank_base: usize,
    /// Precomputed byte offset into `rom` for each 64 KiB physical segment `0..16`
    /// (entries `2..=15` are active ROM segments; updated whenever banking registers change).
    rom_seg_base: [usize; 16],
    /// Precomputed SRAM byte base for segment 1 (`(bank_sram << 16) % sram.len()`).
    sram_base: usize,
    /// Parsed cartridge metadata footer.
    pub header: Header,
    /// Linear ROM bank register (`0xC0` / `0xD0`, selects upper bits of segments `4..=15`).
    pub bank_linear: u16,
    /// SRAM bank register (`0xC1` / `0xD1`, selects 64 KiB SRAM bank in segment 1).
    pub bank_sram: u16,
    /// ROM0 bank register (`0xC2` / `0xD2`, selects 64 KiB ROM bank in segment 2).
    pub bank_rom0: u16,
    /// ROM1 bank register (`0xC3` / `0xD3`, selects 64 KiB ROM bank in segment 3).
    pub bank_rom1: u16,
    /// Cartridge SRAM (empty when the cartridge has no SRAM).
    pub sram: Vec<u8>,
    /// Cartridge Microwire EEPROM (present when `header.save_kind` is `SaveKind::Eeprom`).
    pub eeprom: Option<Eeprom>,
    /// Cartridge Seiko S-3511A RTC.
    pub rtc: Rtc,
    /// General-purpose Bandai 2003 GPIO control/data registers (`0xCC`/`0xCD`).
    pub gpio_ctrl: u8,
    /// General-purpose Bandai 2003 GPIO data register (`0xCD`).
    pub gpio_data: u8,
}

impl Cartridge {
    /// Load a cartridge from raw `.ws` / `.wsc` ROM bytes.
    pub fn load(raw: &[u8]) -> Result<Self, &'static str> {
        let header = Header::parse(raw)?;

        // Align ROM up to a whole number of 64 KiB banks, placing `raw` at the END
        // of the final bank so that the 16-byte footer always lands at offset 0xFFF0.
        let num_banks = raw.len().div_ceil(65_536).max(1);
        let aligned_len = num_banks * 65_536;
        let mut rom = vec![0xFF; aligned_len];
        let start = aligned_len - raw.len();
        rom[start..].copy_from_slice(raw);

        let pow2_banks = num_banks.next_power_of_two();
        let bank_mask = pow2_banks - 1;
        let bank_base_offset = pow2_banks - num_banks;
        let unmapped_bank_base = aligned_len;
        if bank_base_offset > 0 {
            rom.resize(aligned_len + 65_536, 0xFF);
        }

        let (sram, eeprom) = match header.save_kind {
            SaveKind::None => (Vec::new(), None),
            SaveKind::Sram(sz) => (vec![0x00; sz], None),
            SaveKind::Eeprom(kind) => (Vec::new(), Some(Eeprom::new(kind, false))),
        };

        let mut cart = Self {
            rom,
            num_rom_banks: num_banks,
            bank_mask,
            bank_base_offset,
            unmapped_bank_base,
            rom_seg_base: [0; 16],
            sram_base: 0,
            header,
            bank_linear: 0xFFFF,
            bank_sram: 0xFFFF,
            bank_rom0: 0xFFFF,
            bank_rom1: 0xFFFF,
            sram,
            eeprom,
            rtc: Rtc::new(header.has_rtc),
            gpio_ctrl: 0,
            gpio_data: 0,
        };
        cart.rebuild_seg_table();
        Ok(cart)
    }

    /// Reset mapper banking registers to Bandai 2001/2003 power-on defaults (`0xFFFF`).
    pub fn reset(&mut self) {
        self.bank_linear = 0xFFFF;
        self.bank_sram = 0xFFFF;
        self.bank_rom0 = 0xFFFF;
        self.bank_rom1 = 0xFFFF;
        self.gpio_ctrl = 0;
        self.gpio_data = 0;
        self.rebuild_seg_table();
    }

    #[inline]
    fn rom_bank_byte_base(&self, bank: usize) -> usize {
        let wrapped = bank & self.bank_mask;
        if wrapped < self.bank_base_offset {
            self.unmapped_bank_base
        } else {
            (wrapped - self.bank_base_offset) << 16
        }
    }

    /// Recompute the 16-entry segment base table and SRAM bank base from current bank registers.
    pub fn rebuild_seg_table(&mut self) {
        self.rom_seg_base[2] = self.rom_bank_byte_base(usize::from(self.bank_rom0));
        self.rom_seg_base[3] = self.rom_bank_byte_base(usize::from(self.bank_rom1));
        let lin_hi = usize::from(self.bank_linear) << 4;
        for seg in 4..16usize {
            self.rom_seg_base[seg] = self.rom_bank_byte_base(lin_hi | seg);
        }
        self.sram_base = if self.sram.is_empty() {
            0
        } else {
            (usize::from(self.bank_sram) << 16) % self.sram.len()
        };
    }

    /// Total ROM bank count (64 KiB banks).
    #[inline]
    pub fn num_banks(&self) -> usize {
        self.num_rom_banks
    }

    /// Read a byte from a 64 KiB ROM bank `bank` at 16-bit offset `off`.
    #[inline]
    pub fn read_rom_bank(&self, bank: usize, off: u16) -> u8 {
        self.rom[self.rom_bank_byte_base(bank) + usize::from(off)]
    }

    /// Fast branchless byte read from ROM segments `2..=15` (`addr >= 0x2_0000`).
    #[inline(always)]
    pub fn read_rom_u8(&self, addr: u32) -> u8 {
        let seg = ((addr >> 16) & 0x0F) as usize;
        let off = (addr & 0xFFFF) as usize;
        self.rom[self.rom_seg_base[seg] + off]
    }

    /// Fast little-endian 16-bit word read from ROM segments `2..=15` when `(addr & 0xFFFF) != 0xFFFF`.
    #[inline(always)]
    pub fn read_rom_u16_in_seg(&self, addr: u32) -> u16 {
        let seg = ((addr >> 16) & 0x0F) as usize;
        let off = (addr & 0xFFFF) as usize;
        let idx = self.rom_seg_base[seg] + off;
        u16::from_le_bytes([self.rom[idx], self.rom[idx + 1]])
    }

    /// Borrow a contiguous ROM byte slice within a single 64 KiB physical segment (`2..=15`).
    /// Caller guarantees `(addr >> 16) >= 2` and `((addr & 0xFFFF) as usize) + len <= 0x1_0000`.
    #[inline(always)]
    pub fn rom_slice(&self, addr: u32, len: usize) -> &[u8] {
        let seg = ((addr >> 16) & 0x0F) as usize;
        let off = (addr & 0xFFFF) as usize;
        let idx = self.rom_seg_base[seg] + off;
        &self.rom[idx..idx + len]
    }

    /// Read a byte from cartridge SRAM (segment 1, 16-bit offset `off`).
    #[inline]
    pub fn read_sram(&self, off: usize) -> u8 {
        if self.sram.is_empty() {
            0xFF
        } else {
            let sram_addr = (self.sram_base + off) & (self.sram.len() - 1);
            self.sram[sram_addr]
        }
    }

    /// Read from cartridge memory segment `1..=15`.
    #[inline(always)]
    pub fn read_mem(&self, addr: u32) -> u8 {
        let seg = ((addr >> 16) & 0x0F) as usize;
        let off = (addr & 0xFFFF) as usize;
        if seg >= 2 {
            self.rom[self.rom_seg_base[seg] + off]
        } else if seg == 1 {
            self.read_sram(off)
        } else {
            0xFF
        }
    }

    /// Write to cartridge memory segment `1..=15` (only SRAM in segment 1 is writable).
    #[inline]
    pub fn write_mem(&mut self, addr: u32, val: u8) {
        let seg = ((addr >> 16) & 0x0F) as usize;
        if seg == 1 && !self.sram.is_empty() {
            let off = (addr & 0xFFFF) as usize;
            let sram_addr = (self.sram_base + off) & (self.sram.len() - 1);
            self.sram[sram_addr] = val;
        }
    }

    /// Read a cartridge I/O port (`0xC0..=0xFF`).
    pub fn read_port(&mut self, port: u8) -> u8 {
        match port {
            0xC0 => self.bank_linear as u8,
            0xC1 => self.bank_sram as u8,
            0xC2 => self.bank_rom0 as u8,
            0xC3 => self.bank_rom1 as u8,
            0xC4 => self.eeprom.as_ref().map_or(0xFF, |e| e.reg_data as u8),
            0xC5 => self.eeprom.as_ref().map_or(0xFF, |e| (e.reg_data >> 8) as u8),
            0xC6 => self.eeprom.as_ref().map_or(0xFF, |e| e.reg_cmd as u8),
            0xC7 => self.eeprom.as_ref().map_or(0xFF, |e| (e.reg_cmd >> 8) as u8),
            0xC8 => self.eeprom.as_ref().map_or(0x00, Eeprom::read_ctrl),
            0xCA => self.rtc.read_ctrl(),
            0xCB => self.rtc.read_data(),
            0xCC => self.gpio_ctrl,
            0xCD => self.gpio_data,
            0xD0 => (self.bank_linear & 0xFF) as u8,
            0xD1 => (self.bank_linear >> 8) as u8,
            0xD2 => (self.bank_rom0 & 0xFF) as u8,
            0xD3 => (self.bank_rom0 >> 8) as u8,
            0xD4 => (self.bank_rom1 & 0xFF) as u8,
            0xD5 => (self.bank_rom1 >> 8) as u8,
            _ => 0xFF,
        }
    }

    /// Write a cartridge I/O port (`0xC0..=0xFF`).
    pub fn write_port(&mut self, port: u8, val: u8) {
        match port {
            0xC0 => {
                self.bank_linear = u16::from(val) | 0xFF00;
                self.rebuild_seg_table();
            }
            0xC1 => {
                self.bank_sram = u16::from(val);
                if !self.sram.is_empty() {
                    self.sram_base = (usize::from(self.bank_sram) << 16) & (self.sram.len() - 1);
                }
            }
            0xC2 => {
                self.bank_rom0 = u16::from(val);
                self.rom_seg_base[2] = self.rom_bank_byte_base(usize::from(self.bank_rom0));
            }
            0xC3 => {
                self.bank_rom1 = u16::from(val);
                self.rom_seg_base[3] = self.rom_bank_byte_base(usize::from(self.bank_rom1));
            }
            0xC4 => {
                if let Some(ee) = &mut self.eeprom {
                    ee.reg_data = (ee.reg_data & 0xFF00) | u16::from(val);
                }
            }
            0xC5 => {
                if let Some(ee) = &mut self.eeprom {
                    ee.reg_data = (ee.reg_data & 0x00FF) | (u16::from(val) << 8);
                }
            }
            0xC6 => {
                if let Some(ee) = &mut self.eeprom {
                    ee.reg_cmd = (ee.reg_cmd & 0xFF00) | u16::from(val);
                }
            }
            0xC7 => {
                if let Some(ee) = &mut self.eeprom {
                    ee.reg_cmd = (ee.reg_cmd & 0x00FF) | (u16::from(val) << 8);
                }
            }
            0xC8 => {
                if let Some(ee) = &mut self.eeprom {
                    ee.write_ctrl(val);
                }
            }
            0xCA => self.rtc.write_ctrl(val),
            0xCB => self.rtc.write_data(val),
            0xCC => self.gpio_ctrl = val,
            0xCD => self.gpio_data = val,
            // Bandai 2003 16-bit extended bank registers
            0xD0 => {
                self.bank_linear = (self.bank_linear & 0xFF00) | u16::from(val);
                self.rebuild_seg_table();
            }
            0xD1 => {
                self.bank_linear = (self.bank_linear & 0x00FF) | (u16::from(val) << 8);
                self.rebuild_seg_table();
            }
            0xD2 => {
                self.bank_rom0 = (self.bank_rom0 & 0xFF00) | u16::from(val);
                self.rom_seg_base[2] = self.rom_bank_byte_base(usize::from(self.bank_rom0));
            }
            0xD3 => {
                self.bank_rom0 = (self.bank_rom0 & 0x00FF) | (u16::from(val) << 8);
                self.rom_seg_base[2] = self.rom_bank_byte_base(usize::from(self.bank_rom0));
            }
            0xD4 => {
                self.bank_rom1 = (self.bank_rom1 & 0xFF00) | u16::from(val);
                self.rom_seg_base[3] = self.rom_bank_byte_base(usize::from(self.bank_rom1));
            }
            0xD5 => {
                self.bank_rom1 = (self.bank_rom1 & 0x00FF) | (u16::from(val) << 8);
                self.rom_seg_base[3] = self.rom_bank_byte_base(usize::from(self.bank_rom1));
            }
            _ => {}
        }
    }

    /// Return persistent save data (SRAM or cartridge EEPROM bytes), or empty if none.
    pub fn save_data(&self) -> &[u8] {
        if !self.sram.is_empty() {
            &self.sram
        } else if let Some(ee) = &self.eeprom {
            &ee.data
        } else {
            &[]
        }
    }

    /// Load persistent save data into SRAM or cartridge EEPROM.
    pub fn load_save(&mut self, bytes: &[u8]) {
        if !self.sram.is_empty() {
            let n = bytes.len().min(self.sram.len());
            self.sram[..n].copy_from_slice(&bytes[..n]);
        } else if let Some(ee) = &mut self.eeprom {
            ee.load_bytes(bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_rom(banks: usize, color: bool, save_code: u8, vertical: bool) -> Vec<u8> {
        let mut rom = vec![0x90; banks * 65_536];
        for b in 0..banks {
            rom[b * 65_536] = b as u8;
        }
        let f = rom.len() - 16;
        // Far jump to F000:0000
        rom[f..f + 5].copy_from_slice(&[0xEA, 0x00, 0x00, 0x00, 0xF0]);
        rom[f + 6] = 0x01; // Bandai
        rom[f + 7] = u8::from(color);
        rom[f + 8] = 0x42;
        rom[f + 9] = 0x00;
        rom[f + 10] = 0x03;
        rom[f + 11] = save_code;
        rom[f + 12] = u8::from(vertical);
        rom[f + 13] = 0x01; // RTC
        rom
    }

    #[test]
    fn reset_vector_at_ffff0_maps_to_footer_even_for_three_bank_rom() {
        let rom = synthetic_rom(3, true, 0x02, true);
        let cart = Cartridge::load(&rom).unwrap();
        assert!(cart.header.is_color);
        assert_eq!(cart.header.orientation, Orientation::Vertical);
        assert_eq!(cart.header.save_kind, SaveKind::Sram(32 * 1024));
        assert!(cart.header.has_rtc);
        // 0xFFFF0 must read the far-jump opcode 0xEA from the cartridge footer.
        assert_eq!(cart.read_mem(0xF_FFF0), 0xEA);
    }

    #[test]
    fn rom_and_sram_bank_switching_selects_expected_banks() {
        let rom = synthetic_rom(4, false, 0x03, false); // 4 banks ROM, 128 KiB SRAM
        let mut cart = Cartridge::load(&rom).unwrap();
        cart.write_port(0xC2, 1);
        cart.write_port(0xC3, 2);
        assert_eq!(cart.read_mem(0x2_0000), 1);
        assert_eq!(cart.read_mem(0x3_0000), 2);

        cart.write_port(0xC1, 0);
        cart.write_mem(0x1_0010, 0xAA);
        cart.write_port(0xC1, 1);
        cart.write_mem(0x1_0010, 0xBB);
        cart.write_port(0xC1, 0);
        assert_eq!(cart.read_mem(0x1_0010), 0xAA);
        cart.write_port(0xC1, 1);
        assert_eq!(cart.read_mem(0x1_0010), 0xBB);
    }

    #[test]
    fn seg_table_matches_direct_bank_read_across_all_segments_and_non_pow2() {
        let rom = synthetic_rom(3, true, 0x02, false);
        let mut cart = Cartridge::load(&rom).unwrap();
        for &(lin, r0, r1) in &[(0xFFu8, 0u8, 1u8), (0x00, 2, 3), (0xFE, 0, 2)] {
            cart.write_port(0xC0, lin);
            cart.write_port(0xC2, r0);
            cart.write_port(0xC3, r1);
            for seg in 2..16u32 {
                let expected_bank = match seg {
                    2 => usize::from(cart.bank_rom0),
                    3 => usize::from(cart.bank_rom1),
                    _ => (usize::from(cart.bank_linear) << 4) | (seg as usize),
                };
                for off in [0x0000u16, 0x0001, 0x1234, 0xFFF0, 0xFFFE] {
                    let addr = (seg << 16) | u32::from(off);
                    assert_eq!(cart.read_rom_u8(addr), cart.read_rom_bank(expected_bank, off));
                    let want_word = u16::from_le_bytes([
                        cart.read_rom_bank(expected_bank, off),
                        cart.read_rom_bank(expected_bank, off + 1),
                    ]);
                    assert_eq!(cart.read_rom_u16_in_seg(addr), want_word);
                }
            }
        }
    }
}
