//! Built-in high-level replacement for the WonderSwan / WonderSwan Color boot ROM.
//!
//! Real ASWAN (WonderSwan) and SPHINX / SPHINX2 (WonderSwan Color / SwanCrystal)
//! SoCs execute a 4 KiB or 8 KiB internal boot ROM on reset that reads the
//! internal Microwire EEPROM, shows the startup splash, configures default I/O
//! registers, locks out the boot ROM (`0xA0` bit 0) and internal EEPROM system
//! area (`0xBE` bit 7), and jumps to the cartridge reset vector at `FFFF:0000`.
//!
//! No original Bandai boot ROM bytes or disassemblies are used or shipped here.
//! This module sets the documented post-boot hand-off state directly from public
//! hardware specifications so cartridges start immediately with no external file.
//!
//! Source: WSdev Wiki (<https://ws.nesdev.org/>), "Boot ROM" and "Internal EEPROM".

use crate::cartridge::Header;
use crate::cpu::{V30mz, flag, reg16, seg};
use crate::display::Display;
use crate::eeprom::Eeprom;

/// Post-boot value of `TMR_CTRL` (`0xA2`): VBlank timer enabled + auto-reload (`0x0C`).
/// The console's boot ROM uses the VBlank timer during its startup sequence and leaves
/// bits 2–3 set at hand-off (games such as *Taikyoku Igo* load `0xA6..=0xA7` and only
/// touch bits 0–1 of `0xA2` via read-modify-write).
pub const POST_BOOT_TMR_CTRL: u8 = 0x0C;

/// Initialize the internal Microwire EEPROM with clean, valid personal-profile
/// defaults in the documented system region (`0x60..=0x83`).
pub fn init_internal_eeprom(ee: &mut Eeprom, is_color: bool) {
    ee.data.fill(0xFF);
    // Clear user area (0x00..0x60) to 0x00 so games reading unset slots see clean state.
    ee.data[0x00..0x60].fill(0x00);

    // Owner name (`0x60..=0x6F`, 16 bytes, WonderSwan 6-bit charset:
    // 0x00 = space, 0x01..=0x0A = '0'..'9', 0x0B..=0x24 = 'A'..'Z').
    // Encode "WSEMU" followed by spaces.
    let mut name = [0x00u8; 16];
    let text = b"WSEMU";
    for (i, &ch) in text.iter().enumerate() {
        name[i] = match ch {
            b'0'..=b'9' => ch - b'0' + 0x01,
            b'A'..=b'Z' => ch - b'A' + 0x0B,
            _ => 0x00,
        };
    }
    ee.data[0x60..0x70].copy_from_slice(&name);

    // Birth date: 2000-01-01 (BCD: year lo/hi = 0x00, 0x20, month = 0x01, day = 0x01).
    ee.data[0x70] = 0x00;
    ee.data[0x71] = 0x20;
    ee.data[0x72] = 0x01;
    ee.data[0x73] = 0x01;
    // Sex (0 = unset) and blood type (0 = unset).
    ee.data[0x74] = 0x00;
    ee.data[0x75] = 0x00;
    // Last-played cartridge publisher/game IDs (cleared).
    ee.data[0x76] = 0x00;
    ee.data[0x77] = 0x00;
    ee.data[0x78..0x80].fill(0x00);

    if is_color && ee.data.len() > 0x83 {
        // WSC system flags (`0x83`): normal volume & contrast, splash enabled bit clear.
        ee.data[0x83] = 0x03;
    }
}

/// Apply the documented post-boot hand-off state to CPU, RAM, display, internal
/// EEPROM, and system control register `0xA0`.
pub fn apply_handoff(
    cpu: &mut V30mz,
    ram: &mut [u8],
    display: &mut Display,
    ieep: &mut Eeprom,
    header: &Header,
    is_color_hw: bool,
) -> u8 {
    ram.fill(0x00);

    // CPU state at hand-off to cartridge reset vector `FFFF:0000`.
    cpu.reset();
    cpu.sreg[seg::CS] = 0xFFFF;
    cpu.ip = 0x0000;
    cpu.sreg[seg::DS] = 0x0000;
    cpu.sreg[seg::ES] = 0x0000;
    cpu.sreg[seg::SS] = 0x0000;
    cpu.gpr[reg16::SP] = 0x2000;
    cpu.flags = flag::FIXED_ONE;

    // Display defaults left by the boot ROM (LCD enabled, even mono shade ramp).
    display.reset();
    display.lcd_ctrl = 0x01;
    display.mono_shades = [0x20, 0x64, 0xA8, 0xEC];

    // Latch internal EEPROM hardware write-protection for system words >= 0x30.
    ieep.protected = true;
    ieep.write_enabled = false;
    ieep.reg_ctrl = 0x03;

    // Build `SYS_CTRL1` (`0xA0`, per WSdev Wiki):
    // - bit 0 = 1: boot ROM locked out (cartridge visible at 0xF0000..0xFFFFF)
    // - bit 1 = hardware model (0 = WonderSwan mono, 1 = WonderSwan Color)
    // - bit 2 = ROM bus width (0 = 8-bit, 1 = 16-bit; footer byte 12 bit 1 is 1 for 8-bit)
    // - bit 3 = ROM waitstates from cartridge footer byte 12 bit 2
    // - bit 7 = 1: cartridge bus authentication test OK
    let mut sys_ctrl1 = 0x81u8;
    if is_color_hw {
        sys_ctrl1 |= 0x02;
    }
    if !header.rom_bus_8bit {
        sys_ctrl1 |= 0x04;
    }
    if header.rom_fast_wait {
        sys_ctrl1 |= 0x08;
    }
    sys_ctrl1
}
