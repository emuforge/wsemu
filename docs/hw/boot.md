# Built-in Boot ROM Replacement

Real WonderSwan (ASWAN, 4 KiB), WonderSwan Color (SPHINX, 4 KiB), and
SwanCrystal (SPHINX2, 8 KiB) SoCs run an internal boot ROM on reset that reads
the internal Microwire EEPROM, shows the console splash screen, configures
initial hardware state, locks itself out via `0xA0` bit 0, locks the internal
EEPROM system area via `0xBE` bit 7, and jumps to the cartridge reset vector
at `FFFF:0000`.

`wsemu` requires **no external boot ROM file**. No original Bandai boot ROM
bytes or disassemblies were used. Instead, `crates/wsemu-core/src/boot.rs`
initializes the documented post-boot hand-off state directly from public
specifications (`ws.nesdev.org`).

## Hand-off state applied at reset

| Component | Initial value |
|---|---|
| CPU registers | `CS = 0xFFFF`, `IP = 0x0000`, `DS = ES = SS = 0x0000`, `SP = 0x2000`, `FLAGS = 0xF002` (`IF = 0`) |
| Internal RAM | Cleared to `0x00` |
| `0xA0` (`SYS_CTRL1`) | Bit 0 = `1` (boot ROM locked out), bit 1 = hardware model (`0` WS / `1` WSC; `Model::Auto` defaults to WSC so dual-flagged colour cartridges do not trap in their monochrome warning screen), bit 2 = ROM bus width (`1` = 16-bit, `0` = 8-bit, inverted from footer byte `0x0C` bit 1), bit 3 = ROM waitstates (footer byte `0x0C` bit 2), bit 7 = `1` (cartridge bus test OK) |
| `0x14` (`LCD_CTRL`) | `0x01` (LCD enabled) |
| `0x1C..=0x1F` (`MONO_SHADES`) | `[0x20, 0x64, 0xA8, 0xEC]` (8 even grey shades) |
| `0xA2` (`TMR_CTRL`) | `0x0C` (VBlank timer enabled + auto-reload; reload/counter left at `0` so no timer IRQ fires until a cartridge loads `0xA6..=0xA7`, matching cartridges such as *Taikyoku Igo* that rely on bits 2–3 already being set at hand-off and only mask bits 0–1) |
| `0xB0` (`INT_BASE`) | `0x08` |
| `0xC0..=0xC3` (mapper banks) | `0xFF` (`0xFFFF`), mapping the final ROM bank to `0xF0000..=0xFFFFF` |
| Internal EEPROM (`0x60..=0x83`) | Owner name `"WSEMU"`, birth date `2000-01-01` (BCD), sex/blood type unset, WSC flag `0x03`, hardware protect bit `0xBE` bit 7 latched |

## Limitations

- The built-in replacement skips the startup splash animation and hands control
  immediately to `FFFF:0000`.
- Because no physical WonderSwan with a debug interface or flash cart was
  available during initial bring-up, hand-off values rest solely on public
  documentation (`ws.nesdev.org`) rather than boundary traces from a physical
  console dump. Any discrepancy found on retail cartridges is documented and
  tested when fixed.
