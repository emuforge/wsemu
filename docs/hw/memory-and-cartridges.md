# Memory, Cartridges, EEPROM, and RTC

How the WonderSwan maps its 1 MiB physical address space, runs WonderSwan Color General DMA,
decodes cartridge footers and Bandai 2001/2003 banks, talks to Microwire 93LCx6 EEPROMs and the
Seiko S-3511A RTC, and multiplexes the 11-button keypad. Implemented across `console.rs`,
`cartridge.rs`, `eeprom.rs`, `rtc.rs`, and `input.rs` in `crates/wsemu-core`.

## 20-bit physical memory map

The V30MZ addresses 1 MiB (`0x00000..=0xFFFFF`), split into sixteen 64 KiB segments (`addr >> 16`):

| Segment | Physical range | Mapping |
|---|---|---|
| `0x0` | `0x00000..=0x0FFFF` | **Internal RAM:** 16 KiB (`0x0000..=0x3FFF`) on WonderSwan or WSC in mono mode (`0x60` bit 7 = `0`); reads in `0x4000..=0xFFFF` return `0x90` (`NOP`) and writes are ignored. In WSC color mode (`0x60` bit 7 = `1`), all 64 KiB are live, with 512 bytes of 12-bit color palette RAM at `0xFE00..=0xFFFF`. |
| `0x1` | `0x10000..=0x1FFFF` | **Cartridge SRAM:** 64 KiB bank selected by `0xC1`, wrapped to actual SRAM size (`8..=512 KiB`). Reads return `0xFF` and writes are ignored when the cartridge has no SRAM. |
| `0x2` | `0x20000..=0x2FFFF` | **Cartridge ROM0:** 64 KiB ROM bank selected by `0xC2` (Bandai 2001) or `0xD2..=0xD3` (Bandai 2003). |
| `0x3` | `0x30000..=0x3FFFF` | **Cartridge ROM1:** 64 KiB ROM bank selected by `0xC3` (Bandai 2001) or `0xD4..=0xD5` (Bandai 2003). |
| `0x4..=0xF` | `0x40000..=0xFFFFF` | **Linearized ROM space:** 768 KiB window whose bank number is `(bank_linear << 4) | seg`, selected by `0xC0` or `0xD0..=0xD1`. |

### Top-aligned ROM mapping and non-power-of-two sizes

At reset, all four banking registers initialize to `0xFFFF`, placing the cartridge's final 64 KiB
bank at segment `0xF` so the reset vector `FFFF:0000` (`0xFFFF0`) always lands on the 16-byte
cartridge footer.

When a ROM is smaller than a power-of-two number of 64 KiB banks (such as 3 MiB or 6 MiB), real
cartridge decoders align the ROM to the **top** of the power-of-two bank space:

1. `Cartridge::load` aligns `raw` up to `num_banks = ceil(raw.len() / 65536)`, placing `raw` at
   the end of the aligned buffer so the footer sits at offset `0xFFF0` of the last bank.
2. It computes `pow2_banks = num_banks.next_power_of_two()`, `bank_mask = pow2_banks - 1`, and
   `bank_base_offset = pow2_banks - num_banks`.
3. Any wrapped bank index `< bank_base_offset` maps to a trailing 64 KiB `0xFF` sentinel page;
   banks `>= bank_base_offset` map to `(wrapped - bank_base_offset) << 16`.
4. `rebuild_seg_table()` caches the resulting byte offset for all 16 segments in
   `rom_seg_base: [usize; 16]`, making every ROM read a single branchless array lookup.

## WonderSwan Color General DMA (`0x40..=0x48`)

Available only on WSC / SwanCrystal hardware (`is_color_hw == true`):

| Port | Width | Meaning |
|---|---|---|
| `0x40..=0x42` | 20-bit | Source address (bit 0 forced `0`, word-aligned) |
| `0x44..=0x45` | 16-bit | Destination offset in internal RAM segment `0` (bit 0 forced `0`) |
| `0x46..=0x47` | 16-bit | Transfer byte length (bit 0 forced `0`, even number of bytes) |
| `0x48` | 8-bit | Bit 7 = start transfer (self-clears on completion), bit 6 = direction (`0` increment by 2, `1` decrement by 2) |

### Step-by-step: a GDMA transfer

1. Software writes source (`0x40..=0x42`), destination (`0x44..=0x45`), and even byte length
   (`0x46..=0x47`), then writes `0x48` with bit 7 set.
2. `Hardware::run_gdma` copies `words = len / 2` little-endian 16-bit words from `src` (anywhere in
   the 20-bit bus) to `dst` in internal RAM, stepping both addresses by `+2` (bit 6 = 0) or `-2`
   (bit 6 = 1).
3. On completion, `gdma_src` and `gdma_dst` hold their final post-transfer addresses, `gdma_len` is
   `0`, bit 7 of `gdma_ctrl` clears, and `dma_stall_cycles` increases by `5 + words` so the frame
   clock advances by the full bus-stall duration before the next CPU instruction.

## Cartridge footer and Bandai 2001 / 2003 mappers

Every `.ws` / `.wsc` cartridge ends with a 16-byte footer (`len - 16 .. len`):

| Offset | Meaning |
|---|---|
| `0x00..=0x04` | Reset jump instruction (`0xEA ip_lo ip_hi cs_lo cs_hi`) |
| `0x06` | Publisher / developer ID |
| `0x07` | Color flag (`0` = WonderSwan mono, non-zero = WonderSwan Color) |
| `0x08..=0x09` | Game ID and revision |
| `0x0A` | Declared ROM size code |
| `0x0B` | Save type: `0x00` none; `0x01..=0x05` SRAM (`8`, `32`, `128`, `256`, `512 KiB`); `0x10` 1 Kbit EEPROM; `0x50` 8 Kbit EEPROM; `0x20` 16 Kbit EEPROM |
| `0x0C` | Flags: bit 0 orientation (`0` horizontal, `1` vertical), bit 1 ROM bus width (`1` = 8-bit, `0` = 16-bit), bit 2 ROM fast waitstates |
| `0x0D` | Mapper flags: bit 0 = Seiko S-3511A RTC present |
| `0x0E..=0x0F` | 16-bit additive ROM checksum |

Cartridge I/O ports (`0xC0..=0xD5`):

| Port | Mapper | Meaning |
|---|---|---|
| `0xC0` | Bandai 2001 | Low 8 bits of `bank_linear` (upper byte forced to `0xFF`) |
| `0xC1` | Bandai 2001 | 8-bit `bank_sram` for segment `1` |
| `0xC2` | Bandai 2001 | 8-bit `bank_rom0` for segment `2` |
| `0xC3` | Bandai 2001 | 8-bit `bank_rom1` for segment `3` |
| `0xC4..=0xC8` | Bandai 2001/2003 | Cartridge Microwire EEPROM data (`0xC4..=0xC5`), command (`0xC6..=0xC7`), control (`0xC8`) |
| `0xCA..=0xCB` | Bandai 2003 | Seiko S-3511A RTC command/status (`0xCA`) and packed-BCD data (`0xCB`) |
| `0xCC..=0xCD` | Bandai 2003 | GPIO control (`0xCC`) and data (`0xCD`) |
| `0xD0..=0xD1` | Bandai 2003 | Full 16-bit `bank_linear` (low/high) |
| `0xD2..=0xD3` | Bandai 2003 | Full 16-bit `bank_rom0` (low/high) |
| `0xD4..=0xD5` | Bandai 2003 | Full 16-bit `bank_rom1` (low/high) |

## Microwire 93LCx6 EEPROM (`0xBA..=0xBE` and `0xC4..=0xC8`)

Both the console's internal EEPROM and cartridge save EEPROMs use 16-bit-organized Microchip
93LCx6 chips driven through parallel data, command, and control ports:

| `EepromKind` | Capacity | Word count | Address bits in `CMD` | Typical use |
|---|---|---|---|---|
| `Kbit1` | 128 B | 64 words | 6 bits | 93LC46 (mono WS internal, 1 Kbit carts) |
| `Kbit8` | 1,024 B | 512 words | 10 bits | 93LC76 (8 Kbit carts) |
| `Kbit16` | 2,048 B | 1,024 words | 10 bits | 93LC86 (WSC/SwanCrystal internal, 16 Kbit carts) |

### Step-by-step: writing and reading an EEPROM word

1. **Enable writes (`EWEN`):** Software writes the `EWEN` command word to `CMD` (`0xBC..=0xBD` or
   `0xC6..=0xC7`, opcode `00` + sub-op `11` in the top two address bits) and writes `0x40`
   (short/erase trigger) to `CTRL` (`0xBE` or `0xC8`). Setting more than one operation bit
   (`0x10`, `0x20`, `0x40`) simultaneously is ignored.
2. **Write a word (`WRITE`):** Software loads the 16-bit value into `DATA` (`0xBA..=0xBB` or
   `0xC4..=0xC5`), loads `(0b01 << addr_bits) | word_addr` into `CMD`, and triggers `0x20` on
   `CTRL`. On the internal EEPROM, once bit 7 (`0x80`) of `0xBE` has been latched (as done at
   boot), any write/erase targeting `word_addr >= 0x30` (byte offset `0x60`, owner profile and WSC
   system area) is blocked.
3. **Read a word (`READ`):** Software loads `(0b10 << addr_bits) | word_addr` into `CMD`, triggers
   `0x10` on `CTRL`, and reads the 16-bit word back from `DATA`. Status bits `0x01` (read ready)
   and `0x02` (write ready) immediately report ready (`0x03`).
4. **Other commands:** `0x20` with opcode `00` / sub-op `01` executes `WRAL` (write all); `0x40`
   with opcode `11` executes `ERASE` (single word to `0xFFFF`), opcode `00` / sub-op `10` executes
   `ERAL` (erase all), and opcode `00` / sub-op `00` executes `EWDS` (write disable).

## Seiko S-3511A RTC (`0xCA` / `0xCB`)

Cartridges with footer byte `0x0D` bit 0 set expose the Seiko S-3511A serial RTC:

| `0xCA` command | Direction | Bytes on `0xCB` | Meaning |
|---|---|---|---|
| `0x10` / `0x11` | None | 0 | Reset RTC (`status = 0x40`, time `2000-01-01 00:00:00`) |
| `0x12` / `0x13` | Write / Read | 1 | Status register (bit 6 = 24-hour mode) |
| `0x14` / `0x15` | Write / Read | 7 | Packed-BCD date and time: `year (00..99), month (01..12), day (01..31), weekday (00..06), hour, minute, second` |
| `0x16` / `0x17` | Write / Read | 3 | Packed-BCD time only: `hour, minute, second` |
| `0x18` / `0x19` | Write / Read | 2 | Alarm / interrupt parameter bytes |

Reading `0xCA` returns `(command & 0x1F) | 0x80` (bit 7 ready). For strict determinism, the RTC
powers on at `2001-01-01 00:00:00` (Monday, 24-hour mode) and increments one second per
`3,072,000` emulated master cycles (with leap-year day rollover).

## Timers, interrupts, serial, and keypad

- **Timers (`0xA2..=0xAB`):** `0xA2` controls HBlank enable (bit 0), HBlank auto-reload (bit 1),
  VBlank enable (bit 2), and VBlank auto-reload (bit 3). Writing `0xA4..=0xA5` updates both
  `hblank_reload` and `hblank_counter`; writing `0xA6..=0xA7` updates both `vblank_reload` and
  `vblank_counter`. Reading `0xA8..=0xAB` returns live counter values.
- **Interrupts (`0xB0`, `0xB2`, `0xB4`, `0xB6`):** Eight maskable sources prioritized from highest
  to lowest: bit 7 HBlank timer, bit 6 VBlank (line 144), bit 5 VBlank timer, bit 4 Line Compare,
  bit 3 Serial RX, bit 2 Cartridge/RTC, bit 1 Keypad, bit 0 Serial TX. Writing `0xB6` clears the
  matching status bits (`int_status &= !val`).
- **Keypad (`0xB5`):** Writing bits `4..=6` selects groups (`0x10` = `Y1..Y4`, `0x20` = `X1..X4`,
  `0x40` = `Start` bit 1, `A` bit 2, `B` bit 3); reading `0xB5` returns `(select & 0x70) | active`,
  ORing multiple groups if multiple select bits are set.
- **Serial (`0xB1`, `0xB3`):** Writing `0xB3` bit 7 enables serial and sets `irq::SERIAL_TX`;
  reading `0xB3` returns `(ser_ctrl & 0xC0) | 0x04` (TX empty).

## Sources and known simplifications

- **Sources:** WSdev Wiki (`ws.nesdev.org`: "Memory map", "ROM header", "Bandai 2001 / 2003",
  "Internal EEPROM", "Cartridge EEPROM", "GDMA", "Timers", "Interrupts", "Keypad"), Microchip
  93LC46/93LC66/93LC86 data sheets, Seiko S-3511A data sheet.
- **Known simplifications:**
  - EEPROM commands complete immediately rather than emulating millisecond-scale programming busy
    periods.
  - Bandai 2003 WonderWitch flash programming commands are not yet implemented.
  - Serial port (`0xB1`/`0xB3`) is a single-console TX-empty stub with no remote link peer.
  - RTC alarm interrupts (`irq::CARTRIDGE`) are not yet fired when the alarm time matches.
