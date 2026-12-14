# Built-in Boot ROM Replacement

Real Bandai WonderSwan (**ASWAN**, 4 KiB), WonderSwan Color (**SPHINX**, 4 KiB), and SwanCrystal
(**SPHINX2**, 8 KiB) SoCs run an internal boot ROM on reset that reads the internal Microwire
EEPROM, displays the startup splash screen and owner name, initializes I/O registers, locks out
both the boot ROM (`0xA0` bit 0) and the internal EEPROM system area (`0xBE` bit 7), and jumps to
the cartridge reset vector at `FFFF:0000`.

`wsemu` ships and uses **no original Bandai boot ROM bytes or disassemblies**. Instead,
`crates/wsemu-core/src/boot.rs` initializes the documented post-boot hand-off state and internal
EEPROM defaults directly from public specifications (`ws.nesdev.org`).

## Hand-off state applied at reset

| Component | Initial value | Rationale / Source |
|---|---|---|
| CPU registers | `CS = 0xFFFF`, `IP = 0x0000`, `DS = ES = SS = 0x0000`, `SP = 0x2000`, `FLAGS = 0xF002` (`IF = 0`) | Standard real-mode cartridge reset vector `FFFF:0000` (`0xFFFF0`) with stack in internal RAM |
| Internal RAM | All 64 KiB cleared to `0x00` | Clean deterministic power-on memory |
| `0xA0` (`SYS_CTRL1`) | `0x81` plus bit 1 (WSC hardware), bit 2 (16-bit bus when footer `0x0C` bit 1 is `0`), bit 3 (fast waitstates from footer `0x0C` bit 2) | Bit 0 locks out boot ROM; bit 7 reports cartridge bus authentication test OK; bit 1 selects mono vs WSC (`Model::Auto` sets bit 1 = `1`) |
| `0x14` (`LCD_CTRL`) | `0x01` | LCD display enabled |
| `0x1C..=0x1F` (`MONO_SHADES`) | `[0x20, 0x64, 0xA8, 0xEC]` | 8 evenly spaced grey shades left by the boot sequence |
| `0xA2` (`TMR_CTRL`) | `0x0C` (`POST_BOOT_TMR_CTRL`) | VBlank timer enabled + auto-reload bits left set from boot splash timing; reload and counter start at `0`, so no IRQ fires until a cartridge writes `0xA6..=0xA7` (required by cartridges such as *Taikyoku Igo* that only mask bits `0..=1` via read-modify-write) |
| `0xB0` (`INT_BASE`) | `0x08` | Default interrupt vector base |
| `0xC0..=0xC3` (mapper banks) | `0xFF` (`0xFFFF` internal) | Maps the final 64 KiB ROM bank to segment `0xF` so `FFFF:0000` reads the cartridge footer |
| `0xBE` (internal EEPROM) | `protected = true`, `write_enabled = false`, `reg_ctrl = 0x03` | Latches hardware write-protection for internal EEPROM words `>= 0x30` (byte offset `0x60+`) |

## Internal Microwire EEPROM defaults (`boot::init_internal_eeprom`)

At console load (1 Kbit / 128 B on mono WonderSwan, 16 Kbit / 2,048 B on WSC / SwanCrystal),
`boot.rs` formats the internal EEPROM with clean, valid personal-profile defaults:

| Byte range | Word range | Contents |
|---|---|---|
| `0x00..=0x5F` | `0x00..=0x2F` | User area cleared to `0x00` (remains writable by cartridges after boot) |
| `0x60..=0x6F` | `0x30..=0x37` | Owner name `"WSEMU"` padded with spaces in WonderSwan 6-bit charset (`0x00` = space, `0x01..=0x0A` = `'0'..'9'`, `0x0B..=0x24` = `'A'..'Z'`) |
| `0x70..=0x73` | `0x38..=0x39` | Birth date `2000-01-01` in packed BCD (`0x00, 0x20, 0x01, 0x01`) |
| `0x74..=0x75` | `0x3A` | Sex (`0x00` unset) and blood type (`0x00` unset) |
| `0x76..=0x7F` | `0x3B..=0x3F` | Last-played cartridge publisher/game IDs cleared to `0x00` |
| `0x83` (WSC only) | `0x41` (high byte) | WSC system flags `0x03` (normal volume/contrast, splash bit clear) |
| Remaining bytes | `0x42..` | Erased `0xFF` |

## Step-by-step: from reset to the first cartridge instruction

1. `WonderSwan::load_with_model` parses the 16-byte cartridge footer (`Header::parse`) and resolves
   `is_color_hw`: `Model::Auto`, `Model::WonderSwanColor`, and `Model::SwanCrystal` all boot as
   color hardware (`is_color_hw = true`) so color titles that leave footer byte `0x07 = 0` (to
   show a monochrome warning screen on original WonderSwan) detect `0xA0` bit 1 = `1` and launch
   normally.
2. `boot::init_internal_eeprom` formats the 1 Kbit or 16 Kbit internal EEPROM with the profile
   table above.
3. `boot::apply_handoff` zeroes internal RAM, sets `CS:IP = FFFF:0000`, `SP = 0x2000`,
   `FLAGS = 0xF002`, enables the LCD with the 8-shade ramp, latches internal EEPROM write
   protection (`words >= 0x30`), and builds `SYS_CTRL1` (`0xA0`) from `is_color_hw` and footer
   byte `0x0C` bus/waitstate flags.
4. `Hardware` initializes `tmr_ctrl = 0x0C`, `int_base = 0x08`, and all four cartridge bank
   registers to `0xFFFF`.
5. On the first call to `V30mz::step`, the CPU fetches byte `0xFFFF0` (the start of the 16-byte
   cartridge footer in the top-aligned final ROM bank), executes the footer's 5-byte `JMP FAR`
   (`0xEA ip_lo ip_hi cs_lo cs_hi`), and enters cartridge code directly.

## Sources and limitations

- **Sources:** WSdev Wiki (`ws.nesdev.org`, "Boot ROM", "Internal EEPROM", "I/O port 0xA0
  (SYS_CTRL1)").
- **Limitations:**
  - The built-in replacement skips the Bandai startup splash screen and hands control directly to
    `FFFF:0000`.
  - Because no physical WonderSwan with a debug interface or flash cart was available to capture
    hardware boundary traces, hand-off values rest on public documentation and retail cartridge
    observations. Any discrepancy discovered on cartridges is documented and pinned with a unit
    test when fixed.
