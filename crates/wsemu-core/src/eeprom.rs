//! Microwire 93LCx6 serial EEPROM controller.
//!
//! Both the WonderSwan's internal EEPROM (`0xBA..=0xBE`) and cartridge save
//! EEPROMs (`0xC4..=0xC8`) use Microchip 93LCx6-compatible 16-bit-organized
//! Microwire EEPROMs driven through a parallel command/data/control interface.
//!
//! Sources:
//! - WSdev Wiki (<https://ws.nesdev.org/>), "Internal EEPROM" and "Cartridge EEPROM"
//!   (command bit layouts for 6-bit, 8-bit, and 10-bit addressing; control bits
//!   `0x10` read, `0x20` write, `0x40` short/erase, `0x80` protect; status bits
//!   `0x01` read ready, `0x02` write ready).
//! - Microchip 93LC46 / 93LC66 / 93LC86 public data sheets.

/// Supported 16-bit-organized Microwire EEPROM capacities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EepromKind {
    /// 1 Kbit (128 bytes / 64 words, 6-bit word address — e.g. 93LC46, mono WS internal).
    Kbit1,
    /// 8 Kbit (1,024 bytes / 512 words, 10-bit command address — e.g. 93LC76).
    Kbit8,
    /// 16 Kbit (2,048 bytes / 1,024 words, 10-bit word address — e.g. 93LC86, WSC internal).
    Kbit16,
}

impl EepromKind {
    /// Total capacity in bytes.
    pub const fn byte_len(self) -> usize {
        match self {
            Self::Kbit1 => 128,
            Self::Kbit8 => 1024,
            Self::Kbit16 => 2048,
        }
    }

    /// Number of address bits in the 16-bit Microwire command word.
    const fn addr_bits(self) -> u32 {
        match self {
            Self::Kbit1 => 6,
            Self::Kbit8 | Self::Kbit16 => 10,
        }
    }

    /// Mask for valid word indices within this chip.
    const fn word_mask(self) -> usize {
        (self.byte_len() / 2) - 1
    }
}

/// Hardware Microwire EEPROM controller backing either internal or cartridge EEPROM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Eeprom {
    kind: EepromKind,
    /// Raw little-endian byte storage (`0xFF` erased default).
    pub data: Vec<u8>,
    /// Data register (`0xBA` internal / `0xC4` cart).
    pub reg_data: u16,
    /// Command/address register (`0xBC` internal / `0xC6` cart).
    pub reg_cmd: u16,
    /// Status register bits (bit 0 = read ready, bit 1 = write ready, bit 7 = protect/ready).
    pub reg_ctrl: u8,
    /// True after `EWEN` (`WEN`), false after `EWDS` (`WDS`) or power-on.
    pub write_enabled: bool,
    /// True if this controller enforces the internal EEPROM hardware protect bit (`0x80`).
    pub has_protect: bool,
    /// Hardware protect bit (internal EEPROM bit 7 of `0xBE`).
    pub protected: bool,
}

impl Eeprom {
    /// Create a new erased (`0xFF`-filled) EEPROM of `kind`.
    pub fn new(kind: EepromKind, has_protect: bool) -> Self {
        Self {
            kind,
            data: vec![0xFF; kind.byte_len()],
            reg_data: 0,
            reg_cmd: 0,
            reg_ctrl: 0x03, // ready
            write_enabled: false,
            has_protect,
            protected: false,
        }
    }

    /// Capacity kind of this EEPROM.
    pub const fn kind(&self) -> EepromKind {
        self.kind
    }

    /// Load raw bytes into EEPROM storage (truncating or padding with `0xFF`).
    pub fn load_bytes(&mut self, bytes: &[u8]) {
        self.data.fill(0xFF);
        let n = bytes.len().min(self.data.len());
        self.data[..n].copy_from_slice(&bytes[..n]);
    }

    /// Read a 16-bit word directly from storage by word index.
    #[inline]
    pub fn read_word(&self, word_idx: usize) -> u16 {
        let off = (word_idx & self.kind.word_mask()) * 2;
        u16::from_le_bytes([self.data[off], self.data[off + 1]])
    }

    /// Write a 16-bit word directly into storage by word index.
    #[inline]
    pub fn write_word(&mut self, word_idx: usize, val: u16) {
        let off = (word_idx & self.kind.word_mask()) * 2;
        let [lo, hi] = val.to_le_bytes();
        self.data[off] = lo;
        self.data[off + 1] = hi;
    }

    /// Read control/status register (`0xBE` internal / `0xC8` cartridge).
    pub fn read_ctrl(&self) -> u8 {
        if self.has_protect {
            (self.reg_ctrl & 0x03) | if self.protected { 0x80 } else { 0x00 }
        } else {
            // Cartridge EEPROM reports read/write ready in bits 0..1 and idle ready in bit 7.
            (self.reg_ctrl & 0x03) | 0x80
        }
    }

    /// Write control register (`0xBE` internal / `0xC8` cartridge) and execute
    /// the Microwire command if exactly one operation bit (`0x10`, `0x20`, `0x40`) is set.
    pub fn write_ctrl(&mut self, val: u8) {
        if self.has_protect && (val & 0x80 != 0) {
            // On hardware, the internal EEPROM protect latch is set by writing bit 7.
            self.protected = true;
        }

        let op_bits = val & 0x70;
        if op_bits.count_ones() != 1 {
            // WSdev: multiple simultaneous operation bits are ignored.
            return;
        }

        let addr_bits = self.kind.addr_bits();
        let addr_mask = (1u16 << addr_bits) - 1;
        let opcode = (self.reg_cmd >> addr_bits) & 0x03;
        let word_addr = usize::from(self.reg_cmd & addr_mask);
        let sub_op = (self.reg_cmd >> (addr_bits - 2)) & 0x03;

        match op_bits {
            0x10 => {
                // READ (opcode 0b10)
                if opcode == 0b10 {
                    self.reg_data = self.read_word(word_addr);
                } else {
                    self.reg_data = 0xFFFF;
                }
                self.reg_ctrl = 0x03;
            }
            0x20 => {
                // WRITE (opcode 0b01) or WRAL (opcode 0b00, sub_op 0b01)
                if self.write_enabled {
                    if opcode == 0b01 {
                        if !self.is_addr_protected(word_addr) {
                            self.write_word(word_addr, self.reg_data);
                        }
                    } else if opcode == 0b00 && sub_op == 0b01 {
                        for idx in 0..(self.data.len() / 2) {
                            if !self.is_addr_protected(idx) {
                                self.write_word(idx, self.reg_data);
                            }
                        }
                    }
                }
                self.reg_ctrl = 0x03;
            }
            0x40 => {
                // Short / Erase commands
                match opcode {
                    0b11 => {
                        // ERASE single word
                        if self.write_enabled && !self.is_addr_protected(word_addr) {
                            self.write_word(word_addr, 0xFFFF);
                        }
                    }
                    0b00 => match sub_op {
                        0b00 => self.write_enabled = false, // EWDS / WDS
                        0b11 => self.write_enabled = true,  // EWEN / WEN
                        0b10 => {
                            // ERAL: erase all words
                            if self.write_enabled {
                                for idx in 0..(self.data.len() / 2) {
                                    if !self.is_addr_protected(idx) {
                                        self.write_word(idx, 0xFFFF);
                                    }
                                }
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
                self.reg_ctrl = 0x03;
            }
            _ => {}
        }
    }

    /// On the WonderSwan internal EEPROM, once the boot ROM sets the protect bit
    /// (`0xBE` bit 7), words at address `>= 0x30` (byte offset `0x60`, containing
    /// owner/system settings and WSC splash data) become read-only.
    fn is_addr_protected(&self, word_addr: usize) -> bool {
        self.has_protect && self.protected && word_addr >= 0x30
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eeprom_1kbit_requires_ewen_before_write_and_reads_back_written_word() {
        let mut ee = Eeprom::new(EepromKind::Kbit1, false);
        // Attempt write to word 5 without EWEN: cmd = 0000_0001_01_000101 = 0x0145
        ee.reg_data = 0x1234;
        ee.reg_cmd = 0x0145;
        ee.write_ctrl(0x20);
        // Read word 5: cmd = 0000_0001_10_000101 = 0x0185
        ee.reg_cmd = 0x0185;
        ee.write_ctrl(0x10);
        assert_eq!(ee.reg_data, 0xFFFF);

        // Send EWEN: 0000_0001_00_11_0000 = 0x0130
        ee.reg_cmd = 0x0130;
        ee.write_ctrl(0x40);
        assert!(ee.write_enabled);

        // Write 0x1234 to word 5
        ee.reg_data = 0x1234;
        ee.reg_cmd = 0x0145;
        ee.write_ctrl(0x20);

        // Read back word 5
        ee.reg_data = 0;
        ee.reg_cmd = 0x0185;
        ee.write_ctrl(0x10);
        assert_eq!(ee.reg_data, 0x1234);
    }

    #[test]
    fn internal_eeprom_protect_bit_blocks_system_area_writes() {
        let mut ee = Eeprom::new(EepromKind::Kbit16, true);
        ee.write_word(0x30, 0xCAFE);
        // EWEN for 10-bit address: 0001_00_11_0000_0000 = 0x1300
        ee.reg_cmd = 0x1300;
        ee.write_ctrl(0x40);
        // Enable hardware protect
        ee.write_ctrl(0x80);
        assert!(ee.protected);
        // Attempt to overwrite protected word 0x30 (WRITE = 0001_01_00_0011_0000 = 0x1430)
        ee.reg_data = 0x0000;
        ee.reg_cmd = 0x1430;
        ee.write_ctrl(0x20);
        assert_eq!(ee.read_word(0x30), 0xCAFE);
        // Unprotected user word 0x05 remains writable
        ee.reg_data = 0xBEEF;
        ee.reg_cmd = 0x1405;
        ee.write_ctrl(0x20);
        assert_eq!(ee.read_word(0x05), 0xBEEF);
    }
}
