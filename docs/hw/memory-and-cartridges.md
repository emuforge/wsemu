# Memory Map, Cartridges, EEPROM, and RTC

## 20-bit physical address space

The NEC V30MZ addresses a 1 MiB physical space divided into sixteen 64 KiB
segments (`addr >> 16`):

| Segment | Range | Mapping |
|---|---|---|
| `0x0` | `0x00000..=0x0FFFF` | Internal RAM: 16 KiB (`0x0000..=0x3FFF`) on WonderSwan / mono mode (`0x4000..=0xFFFF` reads `0x90`); full 64 KiB on WonderSwan Color with colour mode enabled (`0x60` bit 7), with 512 bytes of colour palette RAM at `0xFE00..=0xFFFF`. |
| `0x1` | `0x10000..=0x1FFFF` | Cartridge SRAM bank selected by `0xC1` (returns `0xFF` when no SRAM is present). |
| `0x2` | `0x20000..=0x2FFFF` | Cartridge ROM0 64 KiB bank selected by `0xC2` / `0xD2..=0xD3`. |
| `0x3` | `0x30000..=0x3FFFF` | Cartridge ROM1 64 KiB bank selected by `0xC3` / `0xD4..=0xD5`. |
| `0x4..=0xF` | `0x40000..=0xFFFFF` | Linearized cartridge ROM space; upper bank bits come from `0xC0` / `0xD0..=0xD1`. |

At reset, all banking registers power up to `0xFF` (`0xFFFF`), placing the
cartridge's final 64 KiB bank in segment `0xF` so the reset vector at
`FFFF:0000` (`0xFFFF0`) executes the far-jump instruction in the 16-byte
cartridge footer.

## Cartridge footer (`len - 16 .. len`)

| Offset | Meaning |
|---|---|
| `0x00..=0x04` | Reset jump instruction (`0xEA ip_lo ip_hi cs_lo cs_hi`) |
| `0x06` | Publisher ID |
| `0x07` | Colour flag (`0` = mono WonderSwan, non-zero = WonderSwan Color) |
| `0x08..=0x09` | Game ID and revision |
| `0x0A` | ROM size code |
| `0x0B` | Save type: `0x00` none, `0x01..=0x05` SRAM (8/32/128/256/512 KiB), `0x10` 1 Kbit EEPROM, `0x20` 16 Kbit EEPROM, `0x50` 8 Kbit EEPROM |
| `0x0C` | Flags: bit 0 orientation (`0` horizontal, `1` vertical), bit 1 bus width, bit 2 waitstates |
| `0x0D` | Mapper flags: bit 0 indicates a Seiko S-3511A RTC |
| `0x0E..=0x0F` | 16-bit checksum |

## Microwire EEPROM (`0xBA..=0xBE` internal, `0xC4..=0xC8` cartridge)

Both internal and cartridge EEPROMs use 16-bit-organized Microchip 93LCx6
command words (`start + 2-bit opcode + 6- or 10-bit word address`):

- Write `DATA` (`0xBA` / `0xC4`) and `CMD` (`0xBC` / `0xC6`), then trigger one
  operation bit in `CTRL` (`0xBE` / `0xC8`): `0x10` read, `0x20` write/WRAL, or
  `0x40` short/erase (`EWEN`, `EWDS`, `ERASE`, `ERAL`). Setting more than one
  operation bit at once is ignored.
- On the internal EEPROM, setting bit 7 (`0x80`) of `0xBE` latches hardware
  write-protection for words `>= 0x30` (system profile and splash area).

## Seiko S-3511A RTC (`0xCA` / `0xCB`)

Cartridges with footer byte `0x0D` bit 0 set expose the Seiko S-3511A serial
RTC through `0xCA` (command/status, bit 7 ready) and `0xCB` (packed-BCD data).
To preserve determinism, the RTC starts at a fixed power-on timestamp
(`2001-01-01 00:00:00`, 24-hour mode) and advances strictly from emulated CPU
cycles (3,072,000 cycles per second).

## Keypad multiplexing (`0xB5`)

Writing bits 4..=6 of `0xB5` selects which button group(s) appear active-high
in bits 0..=3: `0x10` selects `Y1..Y4`, `0x20` selects `X1..X4`, and `0x40`
selects `Start` (bit 1), `A` (bit 2), and `B` (bit 3).

## Sources and known simplifications

- **Sources:** WSdev Wiki (`ws.nesdev.org`), Microchip 93LC46/93LC66/93LC86
  data sheets, Seiko S-3511A data sheet.
- **Known simplifications:** EEPROM reads and writes complete immediately rather
  than emulating millisecond-scale programming busy delays; Bandai 2003 flash
  write commands (used by WonderWitch) are not yet emulated.
