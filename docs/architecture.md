# Architecture

How `wsemu` is structured, how its clocks and subsystems advance in lockstep, how hardware blocks
interact across memory and I/O ports, what work is deferred safely, and how front ends consume
pictures, audio, saves, and savestates. See [The hardware](hw/README.md) for dedicated subsystem
reference pages.

## Crates and apps

`wsemu` separates pure console emulation from platform front ends and developer tooling:

| Layer / Path | Unsafe policy | Role |
|---|---|---|
| `crates/wsemu-core` | `#![forbid(unsafe_code)]` | Pure WonderSwan / WonderSwan Color / SwanCrystal library core with no window, audio, gamepad, host clock, RNG, filesystem, or thread dependencies |
| `apps/wsemu` | `#![deny(unsafe_code)]` (`android_main` FFI only) | Standalone desktop/mobile app over `forge-app` (`EMULATOR` and `CORE`), 11-button horizontal/vertical rotation, settings, and default-built extras (`lcd`, `palettes`, `audio_filter`, `lcd_icons`) |
| `apps/wsemu-libretro` | FFI exports | Dual-export native core (`forge-libretro` `retro_*` + `forge-c` `emuforge_*` v0.2) with embedded icon, controller SVG/layout assets, and footer-based game identification |
| `apps/wsemu-wasm` | Wasm exports | Zero-import WebAssembly core (`forge-wasm`) targeting `wasm32-unknown-unknown` |
| `apps/wsemu-lab` | `#![forbid(unsafe_code)]` | Unattended compatibility lab and playtest runner built on `forge-sweep` |
| `apps/wsemu-dev` | `#![forbid(unsafe_code)]` | Headless developer CLI (`run`, `core`, `verify`, `reload`, `shot`, `diag`, `trace`, `state-diag`, `wav`) |

Inside `crates/wsemu-core/src/`:

| Module | Owns |
|---|---|
| `cpu.rs` | `V30mz` 16-bit CPU, `Bus` trait, 80186/V30MZ decoder, interrupt/trap entry, and 8-byte ROM bank-switch prefetch snapshot ([NEC V30MZ CPU](hw/cpu.md)) |
| `console.rs` | `WonderSwan` top-level machine, `Hardware` (`Bus` implementation), I/O port router, WSC GDMA, HBlank/VBlank timers, prioritized IRQ controller, `PollProbeBus`, and SHA-1 title ID |
| `cartridge.rs` | 16-byte footer parser (`Header`), Bandai 2001/2003 banking, branchless 16-entry `rom_seg_base` table, and SRAM ([Memory, cartridges, EEPROM, and RTC](hw/memory-and-cartridges.md)) |
| `eeprom.rs` | 1/8/16 Kbit Microwire 93LCx6 controller for both internal (`0xBA..=0xBE`) and cartridge (`0xC4..=0xC8`) EEPROMs |
| `rtc.rs` | Deterministic Seiko S-3511A serial RTC (`0xCA`/`0xCB`) |
| `display.rs` | 224x144 scanline PPU (`Display`), all four video modes, lazy RGBA palette caches, VBlank OAM latch, and 90-degree CCW rotation ([Display controller](hw/display.md)) |
| `audio.rs` | 4-channel wavetable/voice/sweep/noise APU, WSC Sound DMA, HyperVoice, and 48 kHz box-averaging resampler ([Audio engine](hw/audio.md)) |
| `input.rs` | 11-button keypad multiplexing on port `0xB5` (`X1..X4`, `Y1..Y4`, `A`, `B`, `Start`) |
| `boot.rs` | Built-in post-boot hand-off state and internal EEPROM profile initialization ([Built-in boot ROM replacement](hw/boot.md)) |
| `state.rs` | Checksummed 5-section `forge-state` serialization, validation, and layout tests ([Savestates](savestates.md)) |

## Clocks and timing

Every subsystem derives from the single **3.072 MHz** master crystal clock (`3,072,000 Hz`):

| Domain | Rate | Cycles / relationship |
|---|---|---|
| Master / V30MZ CPU / APU clock | 3.072 MHz | Base clock (`MASTER_CLOCK = 3_072_000`) |
| Horizontal scanline | 12.0 kHz | `256` master cycles per line (`CYCLES_PER_LINE`); renders visible lines `0..=143` and clocks the HBlank timer (`0xA2` bit 0) |
| Vertical frame | ~75.47 Hz (default) | `159` lines (`lcd_vtotal + 1`, default `0x16 = 158`) = `40,704` master cycles; line `144` latches OAM, sets VBlank IRQ, and clocks the VBlank timer (`0xA2` bit 2) |
| Audio output (48 kHz stereo) | 48,000 Hz | Exactly `64` master cycles per stereo sample pair (`3_072_000 / 48_000 = 64`), ~`636` stereo pairs per 159-line frame |
| Wavetable oscillator step | 1.5 kHz to 3.072 MHz | Per-channel period `2048 - (freq & 0x07FF)` master cycles per 5-bit wavetable step |
| Channel 3 frequency sweep | 11.7 Hz to 375 Hz | Every `8,192 * (sweep_time + 1)` master cycles |
| WSC Sound DMA | 4 / 6 / 12 / 24 kHz | `768 / 512 / 256 / 128` master cycles per transferred byte |
| WSC General DMA (GDMA) | Bus burst | Copies `len / 2` 16-bit words atomically and charges `5 + len / 2` CPU stall cycles |
| Seiko S-3511A RTC | 1 Hz | Deterministic second increment every `3,072,000` master cycles (never reads host wall clock) |

## Order of execution in a frame

`WonderSwan::run_frame(input)` executes one complete frame from the current line until `cur_line`
wraps back to `0` (guarded by a `max_cycles` bound against pathological `lcd_vtotal` writes):

1. **Frame setup:** Clears the per-frame stereo audio output vector (`audio.clear_frame_samples()`),
   latches `input`, and raises `irq::KEYPAD` (bit 1 of `0xB4`) if any button transitioned from
   released to pressed (`input.bits & !prev_input.bits != 0`).
2. **CPU step loop:** Repeats until the frame wraps:
   - If the CPU is halted (`cpu.halted`), not in an interrupt shadow, and no enabled interrupt is
     pending (`!hw.has_unmasked_irq()`), skips directly in O(1) to the next scanline boundary or
     `gap - 1` before the next audio event.
   - Otherwise calls `cpu.step(&mut hw)`, adds any accumulated `dma_stall_cycles` (from a WSC GDMA
     triggered during that instruction), and advances hardware by `step_total = cyc + stall`.
   - Fast-path inline tick: if neither an audio event nor a scanline boundary is crossed, adds
     `step_total` directly to `audio_pending`, `line_cycles`, and `rtc_pending`.
   - Slow-path `Hardware::tick`: flushes deferred audio if an event boundary is crossed, adds
     `rtc_pending`, and for each completed 256-cycle scanline calls `Hardware::end_scanline()`.
   - Backward-branch polling detector: if a short backward branch (`<= 32` bytes) repeats without
     pending IRQs or `TF`, probes one iteration with `PollProbeBus` and skips whole invariant
     iterations up to strictly before the next scanline or audio event.
3. **End of scanline (`Hardware::end_scanline`):**
   - If `cur_line < 144`, renders scanline `y` (`Display::render_scanline(y, &ram)`).
   - If HBlank timer is enabled (`0xA2` bit 0) and `hblank_counter > 0`, decrements it; on reaching
     `0`, sets `irq::HBLANK_TIMER` (bit 7) and reloads from `hblank_reload` if auto-reload (`0xA2`
     bit 1) is set.
   - Advances `cur_line` (wrapping `>= lcd_vtotal` back to `0` and incrementing `frame_count`).
   - Checks scanline compare: if `cur_line == line_compare`, sets `irq::LINE_COMPARE` (bit 4).
   - At `cur_line == 144` (start of VBlank): latches the 512-byte sprite table from internal RAM
     into `oam_latch`, sets `irq::VBLANK` (bit 6), and decrements/reloads the VBlank timer (`0xA2`
     bits 2..=3, raising `irq::VBLANK_TIMER` bit 5 on expiry).
4. **Frame finish:** Flushes any remaining `audio_pending` and `rtc_pending` cycles so the frame's
   audio buffer and RTC state are completely caught up before returning.

## I/O port map overview

The V30MZ accesses hardware registers via 8-bit / 16-bit `IN` and `OUT` instructions (masked to
the low 8 bits `0x00..=0xFF` in `Hardware::in_u8` / `out_u8`):

| Port range | Subsystem | Purpose |
|---|---|---|
| `0x00..=0x3F`, `0x60` | Display (`display.rs`) | Layer enables, backdrop, `cur_line`, `line_compare`, sprite base/first/count, tilemap base, Screen 2 and sprite windows, scroll offsets, LCD control/icons/vtotal/vsync/seg, mono shades (`0x1C..=0x1F`), mono palettes (`0x20..=0x3F`), WSC video mode (`0x60`) |
| `0x40..=0x48` | WSC GDMA (`console.rs`) | 20-bit source (`0x40..=0x42`), 16-bit internal RAM destination (`0x44..=0x45`), 16-bit byte length (`0x46..=0x47`), control/trigger (`0x48`) |
| `0x4A..=0x52` | WSC Sound DMA (`audio.rs`) | 20-bit source (`0x4A..=0x4C`), 20-bit length (`0x4E..=0x50`), rate/mode/enable control (`0x52`) |
| `0x62` | System (`console.rs`) | WSC system control 3 |
| `0x69..=0x6B` | WSC HyperVoice (`audio.rs`) | Direct HyperVoice sample write (`0x69`), shift/format/enable (`0x6A`), stereo routing mode (`0x6B`) |
| `0x80..=0x94` | Audio (`audio.rs`) | 4 channel periods (`0x80..=0x87`), stereo volumes / Ch2 PCM (`0x88..=0x8B`), Ch3 sweep (`0x8C..=0x8D`), Ch4 noise (`0x8E`), wavetable base (`0x8F`), channel/output/LFSR/voice control (`0x90..=0x94`) |
| `0xA0` | System (`console.rs`) | `SYS_CTRL1`: boot lockout, mono/WSC model flag, ROM bus width, ROM waitstates, bus test OK |
| `0xA2..=0xAB` | Timers (`console.rs`) | `TMR_CTRL` (`0xA2`), HBlank/VBlank 16-bit reload (`0xA4..=0xA7`) and live counter (`0xA8..=0xAB`) registers |
| `0xB0`, `0xB2`, `0xB4`, `0xB6`, `0xB7` | Interrupts (`console.rs`) | `INT_BASE` (`0xB0`), `INT_ENABLE` (`0xB2`), `INT_STATUS` (`0xB4`), `INT_ACK` (`0xB6`), `NMI_CTRL` (`0xB7`) |
| `0xB1`, `0xB3` | Serial (`console.rs`) | Serial data (`0xB1`) and status/control (`0xB3`, single-console TX-empty stub) |
| `0xB5` | Keypad (`input.rs`) | Select group bits `4..=6` (`Y`, `X`, `Start/A/B`) and read active-high buttons in bits `0..=3` |
| `0xBA..=0xBE` | Internal EEPROM (`eeprom.rs`) | 16-bit data (`0xBA..=0xBB`), command/address (`0xBC..=0xBD`), control/status/protect (`0xBE`) |
| `0xC0..=0xC3`, `0xD0..=0xD5` | Cartridge mapper (`cartridge.rs`) | Bandai 2001 8-bit (`0xC0..=0xC3`) and Bandai 2003 16-bit (`0xD0..=0xD5`) linear ROM, SRAM, ROM0, and ROM1 bank registers |
| `0xC4..=0xC8` | Cartridge EEPROM (`eeprom.rs`) | Cartridge Microwire EEPROM data, command/address, and control/status |
| `0xCA..=0xCB` | Cartridge RTC (`rtc.rs`) | Seiko S-3511A command/status (`0xCA`) and packed-BCD data (`0xCB`) |
| `0xCC..=0xCD` | Cartridge GPIO (`cartridge.rs`) | Bandai 2003 GPIO control (`0xCC`) and data (`0xCD`) |

## Subsystem interactions and who holds up whom

| Pair | Where they meet | Contention and synchronization |
|---|---|---|
| V30MZ and Internal RAM / Cartridge | 20-bit physical bus (`0x00000..=0xFFFFF`) | In mono mode (`0x60` bit 7 = 0), segment 0 reads at `>= 0x4000` return `0x90` (`NOP`) and writes are ignored; in WSC color mode all 64 KiB are live. Writing `0xFE00..=0xFFFF` dirties the color palette cache. Writing active wavetable RAM or RAM while SDMA reads RAM flushes `audio_pending` first. |
| V30MZ and WSC GDMA | Ports `0x40..=0x48` | Writing `0x48` bit 7 stalls the CPU while copying `len / 2` aligned 16-bit words from the 20-bit bus into internal RAM, charging `5 + len / 2` stall cycles to the frame clock. |
| V30MZ and Interrupt Controller | Ports `0xB0`, `0xB2`, `0xB4`, `0xB6` and `poll_irq` | Eight IRQ lines prioritized from bit 7 (HBlank Timer) down to bit 0 (Serial TX). Vector is `(int_base & 0xF8) | bit`. `STI`, `MOV SS`, and `POP SS` inhibit IRQ delivery for one instruction; any enabled pending IRQ (`0xB2 & 0xB4 != 0`) wakes `HLT` even when `IF == 0`. |
| V30MZ and Cartridge Banking | Ports `0xC0`, `0xC2`, `0xC3`, `0xD0..=0xD5` | Switching the ROM bank currently containing `CS:IP` triggers an 8-byte prefetch snapshot from the old bank so an immediately following instruction (such as `JMP FAR`) executes cleanly. If Sound DMA is active, `audio_pending` flushes before updating bank registers. |
| PPU and Internal RAM | Tilemaps, tile banks, `0xFE00..=0xFFFF`, OAM | Scanlines `0..=143` read tilemaps, tile data, and WSC palette RAM directly from internal RAM at line end. Sprite attributes (512 bytes) are copied once per frame into `oam_latch` at line `144` (VBlank), isolating sprite rendering from mid-frame RAM edits. |
| APU / Sound DMA and RAM / Cartridge | Wavetable `(0x8F << 6)` and 20-bit SDMA source | Wavetable channels read 32x4-bit samples from internal RAM (`ram_mask` = `0x3FFF` mono or `0xFFFF` WSC). WSC Sound DMA fetches bytes from any 20-bit RAM/SRAM/ROM address into Channel 2 PCM (`0x89`) or HyperVoice (`0x69`). |
| Keypad and Interrupt Controller | Port `0xB5` and `irq::KEYPAD` (bit 1) | Rising edges on any button press at the start of `run_frame` latch `irq::KEYPAD` in `0xB4`. |

## What runs late and why nothing can see it

- **Event-bounded deferred APU (`audio_pending`):** Quiet cycles accumulate without entering the
  resampler while `audio_pending + cycles < audio.cycles_to_next_event()`. Any audio/SDMA/HyperVoice
  port access, write to active wavetable RAM, RAM write during RAM-sourced SDMA, bank-register
  write during active SDMA, `save_state`, or end of frame flushes `audio_pending` first.
- **Deferred RTC ticks (`rtc_pending`):** Accumulated across instructions and flushed before any
  read/write of `0xCA`/`0xCB`, `save_state`, or end of frame.
- **Lazy RGBA palette caches:** Monochrome and WSC palette arrays rebuild only when `0x1C..=0x3F`,
  `0x60`, or `0xFE00..=0xFFFF` changed since the previous scanline.
- **O(1) `HLT` and `PollProbeBus` busy-wait skipping:** Strictly bounded to stay before any
  scanline wrap, timer tick, interrupt, or audible audio event; any memory/I/O write or stateful
  port read aborts probing immediately.

See [Performance](performance.md) for the invariant tests proving bit-exact equivalence with eager
execution.

## Pictures, sound, saves, and savestates

- **Pictures:** Rendered into a native `224x144` RGBA8888 framebuffer (`Display::framebuffer`);
  `WonderSwan::write_picture_rgba` presents horizontal `224x144` or 90-degree CCW vertical
  `144x224` frames.
- **Sound:** 48,000 Hz interleaved stereo `i16` samples (`WonderSwan::audio()`).
- **Battery saves:** Raw cartridge SRAM (8 to 512 KiB) or cartridge Microwire EEPROM (128, 1,024,
  or 2,048 bytes) via `WonderSwan::save_data()` and `load_save()`.
- **Savestates:** Checksummed `EMUFORG\x01` + `FILE` v1 wrapper and 5 versioned `forge-state`
  sections (`CPU `, `SYS `, `DISP`, `AUDI`, `CART`). See [Savestates](savestates.md).
