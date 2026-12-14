# Bandai WonderSwan and WonderSwan Color games

wsemu plays Bandai WonderSwan, WonderSwan Color, and SwanCrystal cartridges from `.ws`, `.wsc`, or
`.zip` files. [Status](status.md) says what is implemented today, and [Using wsemu](using.md)
covers controls, orientation, settings, and platforms.

## Where it comes from

wsemu is **our own implementation in pure safe Rust under MPL-2.0**, written from public Bandai
WonderSwan hardware documentation and tests rather than ported from another emulator. It rests on
the research of **Adrian "asie" Siekierka** and the **WSdev / NESdev community**
([WSdev Wiki](https://ws.nesdev.org/)), **NEC** and **Intel** processor manuals, **Microchip**
93LCx6 EEPROM data sheets, and **Seiko Instruments** S-3511A RTC data sheets.
[The credits](../ATTRIBUTION.md) list every source used, and [How it was made](how-it-was-made.md)
describes how it was built.

## What we added

- **Built-in boot ROM replacement:** initializes the documented ASWAN/SPHINX post-boot hardware
  state and internal Microwire EEPROM defaults so cartridges start immediately at `FFFF:0000`
  ([Built-in boot ROM replacement](hw/boot.md)).
- **Dual-orientation display and controls:** supports both horizontal (`224x144`) and 90-degree
  counter-clockwise vertical (`144x224`) WonderSwan play automatically from `LCD_ICON` (`0x15`)
  and cartridge footer metadata, with live manual override, automatic gamepad rotation, and an
  optional hardware LCD status icon strip ([Using wsemu](using.md)).
- **Bit-exact speed optimizations:** lazy dirty-tracked palette caches, 8-pixel planar tile-row
  decoding, event-driven lazy APU catch-up, branchless 16-entry ROM segment tables, O(1) `HLT`
  skipping, and verified busy-wait polling-loop skipping cut frame time to 0.40x of the baseline
  core (151 to 421 us per frame on one desktop core) with identical RAM, picture, audio, and
  savestate hashes ([Performance](performance.md)).
- **Standard emuforge modes and extras:** versioned `forge-state` savestates
  ([Savestates](savestates.md)), standalone desktop/mobile app (`forge-app`), dual-export
  libretro + `forge-c` C API (`apps/wsemu-libretro`), zero-import WebAssembly core
  (`apps/wsemu-wasm`), compatibility lab, headless developer CLI, and default-built optional LCD
  color correction, frame blending, monochrome palettes, and audio low-pass filter.
