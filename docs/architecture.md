# Architecture

How `wsemu` is organized, how its clocks and subsystems advance in lockstep,
and how front ends consume pictures, audio, and savestates.

## Crates and apps

| Path | Role |
|---|---|
| `crates/wsemu-core` | Pure `#![forbid(unsafe_code)]` WonderSwan / WonderSwan Color library core: `cpu` (V30MZ), `cartridge` (Bandai 2001/2003), `eeprom` (93LCx6), `rtc` (S-3511A), `display` (PPU), `audio` (APU/SDMA/HyperVoice), `input` (`0xB5`), `boot` (built-in HLE boot hand-off), `console` (`WonderSwan`), and `state` (`forge-state`). |
| `apps/wsemu` | Standalone desktop and Android app over `forge-app` (`CORE` and `EMULATOR` definitions, orientation and model settings, 11-button mapping). |
| `apps/wsemu-libretro` | One-line `forge-libretro` adapter exporting `wsemu::CORE`. |
| `apps/wsemu-wasm` | One-line `forge-wasm` adapter exporting `wsemu::CORE` for `wasm32-unknown-unknown`. |
| `apps/wsemu-lab` | Unattended compatibility lab over `forge-sweep`. |
| `apps/wsemu-dev` | Headless developer CLI (`run`, `core`, `verify`, `reload`, `shot`, `diag`, `wav`). |

## Clocks and stepping order

| Domain | Rate | Relationship |
|---|---|---|
| Master / CPU / APU clock | 3.072 MHz | Primary clock; `V30mz::step` advances by instruction cycles plus any GDMA stall cycles. |
| Horizontal scanline | 12 kHz (`256` master cycles) | Renders scanline `0..=143` and clocks the HBlank timer (`0xA2` bit 0). |
| Vertical frame | ~75.47 Hz (`159` lines = `40,704` cycles default) | Configurable via `0x16` (`lcd_vtotal + 1` lines); line `144` latches OAM, raises VBlank IRQ, and clocks the VBlank timer. |
| Audio output | 48,000 Hz stereo | Exact `64` master cycles per stereo sample pair (`3_072_000 / 48_000 = 64`), box-averaged per window. |
| Sound DMA | 4 / 6 / 12 / 24 kHz | `768 / 512 / 256 / 128` master cycles per byte transfer. |
| Seiko S-3511A RTC | 1 Hz | Deterministic tick every `3,072,000` master cycles. |

On each `WonderSwan::run_frame(input)`:

1. Clear the per-frame stereo audio buffer and latch `input` (raising Keypad
   IRQ bit 1 on rising-edge button presses).
2. Repeatedly execute one V30MZ instruction (`V30mz::step`), collect any GDMA
   stall cycles triggered during that instruction, and advance `Hardware::tick`
   by the total cycle count.
3. `Hardware::tick` advances the APU/SDMA/HyperVoice, deterministic RTC, and
   scanline counter; whenever `line_cycles >= 256`, it renders visible lines
   `0..=143`, ticks the HBlank timer, updates `cur_line`, checks Line Compare
   (`0x02 == 0x03`), and at line `144` latches OAM, raises VBlank IRQ, and
   ticks the VBlank timer.
4. The loop returns once `cur_line` wraps back to `0`.

## How subsystems meet and hold each other up

| Pair | Shared interface and contention |
|---|---|
| V30MZ ↔ Internal RAM & Cartridge | 20-bit physical bus (`Bus::read_u8` / `write_u8`). In mono mode (`0x60` bit 7 = 0), segment 0 above `0x3FFF` returns `0x90` and ignores writes; in WSC colour mode all 64 KiB are live. |
| V30MZ ↔ GDMA (`0x40..=0x48`) | Writing `0x48` bit 7 transfers `len / 2` words from 20-bit source to internal RAM immediately and charges `5 + len / 2` stall cycles to the frame clock. |
| V30MZ ↔ Interrupt controller (`0xB0..=0xB6`) | `Hardware::poll_irq` selects the highest-set bit of `int_enable & int_status` (priority 7 down to 0) and supplies `(int_base & 0xF8) | bit`. `STI`, `MOV SS`, and `POP SS` inhibit IRQ sampling for one instruction. |
| PPU ↔ Internal RAM | Scanlines read tilemaps, tile banks, and WSC palette RAM (`0xFE00..=0xFFFF`) directly from internal RAM; sprite attributes are latched once per frame into internal OAM at line `144`. |
| APU / SDMA ↔ Internal RAM & Cartridge | Wavetable channels read 32×4-bit waves from `(0x8F << 6)` in internal RAM; WSC Sound DMA fetches sample bytes from 20-bit RAM or ROM into Channel 2 PCM (`0x89`) or HyperVoice (`0x69`). |

## Pictures, sound, and savestates

- **Pictures:** Rendered to a `224×144` RGBA8888 buffer; `write_picture_rgba`
  presents either horizontal `224×144` or 90°-CCW vertical `144×224`.
- **Sound:** 48 kHz interleaved stereo `i16` samples (`~636` stereo pairs per
  159-line frame).
- **Savestates (`forge-state`):** Bound to emulator `"wsemu"` and the cartridge
  SHA-1 with FNV-1a integrity verification. Tagged sections:
  - `CPU ` v1: V30MZ general/segment registers, `IP`, `FLAGS`, `halted`, `irq_inhibit`
  - `SYS ` v1: hardware mode, 64 KiB internal RAM, system/GDMA/timer/IRQ/serial/keypad state, internal EEPROM, cycle/frame counters
  - `DISP` v1: display registers, mono shades/palettes, latched OAM, framebuffer
  - `AUDI` v1: 4 channels, sweep, noise LFSR, HyperVoice, Sound DMA, resampler accumulators
  - `CART` v1: mapper banks, GPIO, SRAM, optional cartridge EEPROM, S-3511A RTC
