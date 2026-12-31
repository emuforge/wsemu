# Status

What works today, and what does not, by part of the console and by app. [Roadmap](../ROADMAP.md)
says what comes next. What individual games do belongs in the
[compatibility database](https://emuforge.org/emulators/wsemu/compatibility/), never here.

## The console

| Subsystem | State | Details |
|---|---|---|
| NEC V30MZ CPU | implemented | Full 80186/V30MZ real-mode ISA (`0x00..=0xFF`, `PUSHA`/`POPA`, `ENTER`/`LEAVE`, `BOUND`, 3-operand `IMUL`, `INS`/`OUTS`, `SALC`, 5-bit shift mask, `PUSH SP` pre-decrement, interrupt shadows, WonderSwan `HLT` wake with `IF == 0`, 8-byte ROM bank-switch prefetch snapshot); see [NEC V30MZ CPU](hw/cpu.md) |
| Memory, cartridges, EEPROM, and RTC | implemented | 16 KiB mono / 64 KiB WSC RAM, Bandai 2001/2003 ROM and SRAM banking (including top-aligned non-power-of-two ROMs), 1/8/16 Kbit Microwire 93LCx6 internal and cartridge EEPROMs, deterministic Seiko S-3511A RTC, WSC GDMA, HBlank/VBlank timers, prioritized interrupt controller, and `0xB5` keypad scanner; see [Memory, cartridges, EEPROM, and RTC](hw/memory-and-cartridges.md) |
| Display (PPU) | implemented | 224x144 scanline renderer covering mono 2bpp planar, WSC 2bpp planar, 4bpp planar, and 4bpp packed modes, Screen 1 and Screen 2, inside/outside Screen 2 and sprite windows, 128 sprites (32/line), VBlank OAM latch, and horizontal / 90-degree CCW vertical presentation driven by `LCD_ICON` (`0x15`) and footer metadata; see [Display controller](hw/display.md) |
| Audio (APU) | implemented | 4 wavetable channels, Channel 2 8-bit PCM voice, Channel 3 frequency sweep, Channel 4 15-bit LFSR noise, WSC Sound DMA (4/6/12/24 kHz), HyperVoice, and headphones/speaker output switching (`0x91` bit 7) at 48 kHz stereo; see [Audio engine](hw/audio.md) |
| Built-in boot ROM replacement | implemented | Initializes documented ASWAN/SPHINX post-boot hand-off state and internal EEPROM defaults with no external Bandai boot ROM; see [Built-in boot ROM replacement](hw/boot.md) |
| Savestates | implemented | Checksummed `EMUFORG\x01` + `FILE` v1 wrapper and 5 versioned `forge-state` sections (`CPU `, `SYS `, `DISP`, `AUDI`, `CART`) with layout probe and corruption checks; see [Savestates](savestates.md) |
| Serial / link port | stubbed | Single-console TX-empty status (`0xB3` bit 2); multi-instance link cable is not yet implemented |

## The app

| App | Crate | State |
|---|---|---|
| Standalone app | `apps/wsemu` | Implemented on `forge-app`: Linux (x86-64/arm64, glibc/musl), macOS (universal), iOS (arm64), Windows (x86-64), Android (arm64); overlay menu (native 224x144 / 144x224 aspect), 10 savestate slots, battery saves (SRAM/EEPROM), auto-rotating vertical controls, `--control`, `--core`, and default-built extras ([Using wsemu](using.md)) |
| Libretro and `forge-c` core | `apps/wsemu-libretro` | Implemented: single `cdylib` dual-exporting libretro (`retro_*`) and emuforge C API (`emuforge_*`) with embedded icon, controller layout/SVG assets, and cartridge footer identification |
| WebAssembly core | `apps/wsemu-wasm` | Implemented on `forge-wasm`: zero-import `wasm32` module with JS/TS bindings, `wasmemu` channel publishing, and native `.zip` / `.ws` / `.wsc` loading |
| Developer CLI | `apps/wsemu-dev` | Implemented: headless `run`, `core`, `verify`, `reload`, `shot`, `diag`, `trace`, `state-diag`, and `wav` commands |
| Compatibility lab | `apps/wsemu-lab` | Implemented on `forge-sweep`: unattended sweeps, playtesting sessions (`play`), determinism/savestate checks (`steady`), `identify`, `summary`, and `pack` |

## Commandments not kept yet

Against [emuforge's ten commandments](https://github.com/emuforge/harness/blob/main/guides/commandments.md):

| | Missing |
|---|---|
| 2. One binary | Standalone binaries and `apps/wsemu-libretro` dynamic libraries are packaged separately by forge's release scripts rather than as one single-file binary on every platform |
| 5. The base | Rewind is not wired in `forge-app` yet |
| 8. A standard build and speed | No automated CI speed benchmark gate yet (first optimization pass and measurements are in [Performance](performance.md)) |
| 9. Tested in every mode | CI has no commercial game ROMs or external hardware test suites (`SingleStepTests/80186`, `WSCpuTest`, `WSHWTest`), so external test suites and automated app checks (`test-app`) run locally rather than in CI |

## Known gaps and guesses

- **CPU instruction timing ([hw/cpu.md](hw/cpu.md)):** Per-instruction cycle counts approximate
  V30MZ timings rather than modeling the prefetch queue and ROM waitstate bus contention
  cycle-by-cycle. Undefined flag bits on `MUL`/`IMUL`/`DIV`/`IDIV`/`DAA`/`DAS`/`AAA`/`AAS` have
  not yet been verified against `WSCpuTest` on real hardware.
- **Display scanline granularity ([hw/display.md](hw/display.md)):** Renders once per scanline
  rather than mid-scanline dot-by-dot.
- **EEPROM busy timing ([hw/memory-and-cartridges.md](hw/memory-and-cartridges.md)):** Microwire
  reads and writes complete immediately rather than emulating millisecond-scale programming busy
  periods.
- **Bandai 2003 flash writes:** WonderWitch flash programming commands are not yet implemented.
- **Serial link cable:** Port `0xB3` reports TX-empty for single-console use; two-console serial
  transfer is not implemented.
- **Audio analog filtering:** The core mixes with 64-cycle box-averaging directly to 48 kHz;
  optional smoothing is provided by the app's `Audio Low-Pass Filter` extra rather than a physical
  speaker/headphone circuit model.
- **Boot hand-off verification ([hw/boot.md](hw/boot.md)):** Rests on public `ws.nesdev.org`
  documentation and observed retail cartridge requirements; no physical WonderSwan with a debug
  interface or flash cart was available to capture hardware boundary traces.
