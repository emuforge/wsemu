# Status

What works today, and what does not. [Roadmap](../ROADMAP.md) says what comes
next. What games do on `wsemu` belongs in its compatibility database on
`emuforge.org`, and never here.

## The console

| Subsystem | State | Details |
|---|---|---|
| NEC V30MZ CPU | implemented | Full 80186/V30MZ real-mode ISA (`0x00..=0xFF`, `PUSHA`/`POPA`, `ENTER`/`LEAVE`, `BOUND`, 3-operand `IMUL`, `INS`/`OUTS`, `SALC`, 5-bit shift mask, `PUSH SP` pre-decrement, interrupt shadows); see [CPU](hw/cpu.md). |
| Memory & cartridges | implemented | 16 KiB mono / 64 KiB WSC RAM, Bandai 2001/2003 ROM & SRAM banking, 1/8/16 Kbit Microwire EEPROM, deterministic Seiko S-3511A RTC; see [Memory and cartridges](hw/memory-and-cartridges.md). |
| Display (PPU) | implemented | 224×144 scanline renderer covering mono 2bpp, WSC 2bpp planar, 4bpp planar, and 4bpp packed modes, Screen 1/2, windows, 128 sprites (32/line), OAM VBlank latch, and horizontal/vertical presentation; see [Display](hw/display.md). |
| Audio (APU) | implemented | 4 wavetable channels, Channel 2 PCM voice, Channel 3 sweep, Channel 4 15-bit LFSR noise, WSC Sound DMA, and HyperVoice at 48 kHz stereo; see [Audio](hw/audio.md). |
| Built-in boot ROM replacement | implemented | Initializes documented post-boot hand-off state and internal EEPROM defaults with no external Bandai boot ROM; see [Boot ROM replacement](hw/boot.md). |
| Savestates | implemented | Versioned `forge-state` sections (`CPU `, `SYS `, `DISP`, `AUDI`, `CART`) with layout probe and corruption checks. |
| Serial / link port | stubbed | Single-console TX-empty status (`0xB3`); multi-instance link cable is not yet implemented. |

## The app

- **Standalone (`apps/wsemu`):** `forge-app` window, 48 kHz audio, gamepads and
  keyboard, menu overlay, 10 savestate slots, battery saves (SRAM/EEPROM), and
  live **Orientation** and **Console Model** settings.
- **Libretro (`apps/wsemu-libretro`):** `forge-libretro` adapter exporting `wsemu::CORE`.
- **WebAssembly (`apps/wsemu-wasm`):** `forge-wasm` adapter exporting `wsemu::CORE`.
- **Lab (`apps/wsemu-lab`):** `forge-sweep` unattended runner with `identify`,
  `steady`, `sweep`, `summary`, and `pack`.
- **Developer CLI (`apps/wsemu-dev`):** headless `run`, `core`, `verify`,
  `reload`, `shot`, `diag`, and `wav`.

## Commandments not kept yet

[What every core has to have](https://github.com/emuforge/harness/blob/main/guides/commandments.md),
and what is still missing here:

| Commandment | Missing |
|---|---|
| 5 | Rewind from forge (waiting on forge's shared stepped-core rewind). |
| 8 | Automated CI speed-regression baseline (first optimization pass and measurements are in [Performance](performance.md)). |
| 9 | Full compatibility sweep published to `wsemu-compatibility`, hardware test-ROM runs (`SingleStepTests/80186`, `WSCpuTest`, `WSHWTest`), and automated app testing (`test-app`). |

## Known gaps and guesses

- **CPU instruction timing ([hw/cpu.md](hw/cpu.md)):** Approximated V30MZ
  per-instruction cycle counts; prefetch queue and ROM waitstate bus contention
  are not modeled cycle-by-cycle.
- **Display scanline granularity ([hw/display.md](hw/display.md)):** Renders
  once per scanline rather than mid-scanline dot-by-dot.
- **EEPROM busy timing ([hw/memory-and-cartridges.md](hw/memory-and-cartridges.md)):**
  Reads and writes complete immediately rather than emulating millisecond-scale
  busy periods.
- **Bandai 2003 flash writes:** WonderWitch flash programming commands are not
  implemented yet.
- **Boot hand-off verification ([hw/boot.md](hw/boot.md)):** Rests on public
  `ws.nesdev.org` documentation; no physical WonderSwan with a debug interface
  or flash cart was available to capture hardware boundary traces.
