# How it was made

wsemu is our own implementation in Rust under MPL-2.0, written from public
Bandai WonderSwan hardware documentation and tests rather than ported from
another emulator. See [ATTRIBUTION.md](../ATTRIBUTION.md) and
[from scratch](https://github.com/emuforge/harness/blob/main/guides/from-scratch.md)
for the source rules and credits.

## Decisions and work

| Decision or task | Who |
|---|---|
| Scope (WonderSwan and WonderSwan Color; no Pocket Challenge V2) | Owner |
| Implementation approach (from scratch) and license (MPL-2.0) | Owner |
| Logo choice (Proposal 1: Pearl Blue handheld with `ws` icon) | Owner |
| Hardware survey, implementation, documentation, and verification | Agents, reviewed by owner |

## How it was built

1. **Survey and logo proposals:** Surveyed established WonderSwan emulators,
   licenses, public hardware documentation (`ws.nesdev.org`), CPU test data
   (`SingleStepTests/80186`), and hardware test ROMs. Drew four original logo
   proposals adhering to the emuforge logo standard and colour extractor; the
   owner chose the Pearl Blue WonderSwan Color handheld (`wsemu-text.svg`,
   `wsemu-icon.svg`, `wsemu-mark.svg`).
2. **Scaffold and license:** Initialized `wsemu` and `wsemu-compatibility`
   under MPL-2.0 with from-scratch source rules committed before any emulator
   code.
3. **NEC V30MZ CPU (`crates/wsemu-core/src/cpu.rs`):** Built the full 80186 /
   V30MZ real-mode instruction set (`PUSH SP` pre-decrement, 5-bit shift count
   masking, `PUSHA`/`POPA`, `ENTER`/`LEAVE`, `BOUND`, 3-operand `IMUL`,
   `INS`/`OUTS`, `SALC`, interrupt shadows, `FLAGS = 0xF002`) with unit tests
   and [docs/hw/cpu.md](hw/cpu.md).
4. **Memory, cartridges, saves, and RTC:** Implemented the 20-bit address map,
   16-byte cartridge footer parser, Bandai 2001/2003 bank registers (including
   top-aligned non-power-of-two ROM mapping), 1/8/16 Kbit Microwire 93LCx6
   EEPROM (`eeprom.rs`), deterministic Seiko S-3511A RTC (`rtc.rs`), and `0xB5`
   keypad multiplexing (`input.rs`), with [docs/hw/memory-and-cartridges.md](hw/memory-and-cartridges.md).
5. **Display and audio:** Built the 224×144 scanline PPU (`display.rs`) across
   monochrome 2bpp and WonderSwan Color 2bpp planar, 4bpp planar, and 4bpp
   packed modes with Screen 1/2, windows, 128 sprites, VBlank OAM latch, and
   90°-CCW vertical rotation, plus the 4-channel wavetable/voice/sweep/noise +
   Sound DMA + HyperVoice 48 kHz stereo APU (`audio.rs`), with
   [docs/hw/display.md](hw/display.md) and [docs/hw/audio.md](hw/audio.md).
6. **Built-in boot ROM replacement and savestates:** Implemented the
   documented post-boot hand-off (`boot.rs`), full console loop (`console.rs`),
   and versioned `forge-state` savestates (`state.rs`) with round-trip,
   layout-probe, and corruption tests, plus [docs/hw/boot.md](hw/boot.md).
7. **Front ends, lab, packaging, and CI:** Wired `apps/wsemu` (`forge-app`),
   `apps/wsemu-libretro`, `apps/wsemu-wasm`, `apps/wsemu-lab`, `apps/wsemu-dev`,
   Linux packaging icon/desktop entry, and GitHub Actions CI/release workflows.
8. **First retail ROM verification:** Running `wsemu-dev` against retail
   WonderSwan and WonderSwan Color cartridges immediately caught an important
   hardware quirk: several WonderSwan Color exclusives set footer byte `0x07`
   to `0` so an original WonderSwan will boot their monochrome warning screen,
   then inspect `0xA0` bit 1 (`SYS_CTRL1`) at runtime to launch the colour game.
   Updating `Model::Auto` to default to WonderSwan Color hardware and correcting
   `0xA0` bit 2 (16-bit bus) and bit 7 (bus test OK) fixed those cartridges and
   was pinned by a unit test.

## What this can and cannot show

No WonderSwan console with a debug interface or flash cart was available during
development, so hardware rules rest on public documentation (`ws.nesdev.org`),
unit tests, and headless verification against retail cartridges. Exact cycle
waitstates, mid-scanline raster effects, and hardware test suites
(`SingleStepTests/80186`, `WSCpuTest`, `WSHWTest`) remain to be measured and
published in future passes.
