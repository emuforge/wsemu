# How it was made

wsemu is our own implementation in pure safe Rust (`#![forbid(unsafe_code)]` across the core)
under MPL-2.0, written from public Bandai WonderSwan hardware documentation and tests rather than
ported from another emulator. Because wsemu was written from scratch and includes a built-in boot
ROM replacement, this page records what the owner decided, what agents built, how each stage was
verified, and what that verification can and cannot show. See [Attribution](../ATTRIBUTION.md),
[Built-in boot ROM replacement](hw/boot.md), and the harness's
[from-scratch guide](https://github.com/emuforge/harness/blob/main/guides/from-scratch.md).

## What the person decided, and what agents did

| Decided by the owner | Done by agents |
|---|---|
| Scope: Bandai WonderSwan (ASWAN), WonderSwan Color (SPHINX), and SwanCrystal (SPHINX2); Pocket Challenge V2 explicitly out of scope | Surveyed public hardware documentation (`ws.nesdev.org`), CPU manuals, EEPROM/RTC data sheets, and external hardware test suites |
| Implementation approach (from scratch, zero emulator source reading) and license (**MPL-2.0**) before any code | Scaffolded the workspace, enforced `#![forbid(unsafe_code)]` in `wsemu-core`, and kept strict source-rule boundaries in `AGENTS.md` |
| Logo choice: Proposal 1 (Pearl Blue WonderSwan Color handheld with `ws` mark) | Drew four original logo proposals matching emuforge's logo standard and color extractor |
| Built-in boot ROM replacement with no external Bandai boot ROM ever required, shipped, or disassembled | Implemented `boot.rs` from documented WSdev Wiki post-boot state and refined hand-off defaults (`Model::Auto`, `SYS_CTRL1`, `TMR_CTRL`) from retail cartridge behavior |
| Standard emuforge front ends, default-built extras, and multi-platform CI releases | Built `apps/wsemu` (`forge-app`), dual-export `apps/wsemu-libretro` (`retro_*` + `emuforge_*` v0.2), `apps/wsemu-wasm`, `apps/wsemu-lab`, `apps/wsemu-dev`, default-built extras, and bit-exact optimizations |

## How it was built, in order

1. **Survey, scaffold, and logo:** Surveyed public WonderSwan documentation (`ws.nesdev.org`),
   NEC V30MZ and Intel 80186 manuals, Microchip 93LCx6 and Seiko S-3511A data sheets, and public
   hardware test suites. Initialized the repository under MPL-2.0 with the owner-selected Pearl
   Blue logo (`wsemu-text.svg`, `wsemu-icon.svg`, `wsemu-mark.svg`).
2. **NEC V30MZ CPU (`crates/wsemu-core/src/cpu.rs`):** Built the full 80186/V30MZ real-mode
   instruction set (`PUSH SP` pre-decrement, 5-bit shift count masking, `PUSHA`/`POPA`,
   `ENTER`/`LEAVE`, `BOUND`, 3-operand `IMUL`, `INS`/`OUTS`, `SALC`, interrupt shadows,
   `FLAGS = 0xF002`) with unit tests and [docs/hw/cpu.md](hw/cpu.md).
3. **Memory, cartridges, EEPROM, RTC, and input (`cartridge.rs`, `eeprom.rs`, `rtc.rs`, `input.rs`):**
   Implemented the 20-bit address map, 16-byte cartridge footer parser, Bandai 2001/2003 bank
   registers (with top-aligned non-power-of-two ROM mapping), 1/8/16 Kbit Microwire 93LCx6
   EEPROMs with hardware write-protection, deterministic Seiko S-3511A RTC, and `0xB5` keypad
   multiplexing.
4. **Display and audio (`display.rs`, `audio.rs`):** Built the 224x144 scanline PPU across all
   four video modes (mono 2bpp, WSC 2bpp planar, 4bpp planar, 4bpp packed) with Screen 1/2,
   inside/outside windows, 128 sprites, VBlank OAM latch, and 90-degree CCW rotation, plus the
   4-channel wavetable/voice/sweep/noise + WSC Sound DMA + HyperVoice 48 kHz stereo APU.
5. **Boot ROM replacement, console loop, and savestates (`boot.rs`, `console.rs`, `state.rs`):**
   Implemented the documented post-boot hand-off, HBlank/VBlank timers, prioritized IRQ controller,
   WSC GDMA, and 5-section checksummed `forge-state` savestates with layout-probe and corruption
   tests.
6. **Apps, lab, and retail cartridge fixes:** Wired `apps/wsemu`, dual-export
   `apps/wsemu-libretro`, `apps/wsemu-wasm`, `apps/wsemu-lab`, and `apps/wsemu-dev`. Testing
   against retail cartridges caught and fixed several subtle hardware rules, each pinned by unit
   tests:
   - **`Model::Auto` and `SYS_CTRL1` (`0xA0`):** several WonderSwan Color titles leave footer byte
     `0x07 = 0` so an original mono WonderSwan shows their warning screen, then inspect `0xA0`
     bit 1 at runtime to boot the color game. Defaulting `Model::Auto` to WSC and setting `0xA0`
     bit 2 (16-bit bus) and bit 7 (bus test OK) resolved them.
   - **Sprite window bit 12 polarity:** sprite window bit 12 uses `0` = draw inside, `1` = draw
     outside (matching Screen 2 window bit 4).
   - **WonderSwan `HLT` wake-up, bank-switch prefetch, and `TMR_CTRL` (`0xA2`):** `HLT` wakes on
     any enabled pending IRQ (`0xB2 & 0xB4 != 0`) even when `IF == 0`; `OUT` to a ROM bank port
     covering `CS:IP` snapshots 8 prefetched instruction bytes so a following `JMP FAR` completes;
     post-boot `0xA2` leaves VBlank timer enable/auto-reload bits (`0x0C`) set.
   - **Vertical controls and `LCD_ICON` (`0x15`):** added 90-degree CCW vertical control rotation
     and `LCD_ICON` bit 1/2 automatic orientation tracking.
7. **Bit-exact optimization pass and extras:** Added lazy palette caches, planar `u64` LUT tile
   decoding, event-driven lazy APU catch-up, branchless 16-entry ROM segment tables, O(1) `HLT`
   and `PollProbeBus` busy-wait skipping ([Performance](performance.md)), plus default-built LCD
   color correction, frame blending, monochrome palettes, LCD status icon strip, and audio
   low-pass filter extras.

## Verification methods

- **Unit and invariant test suite (`cargo test --workspace`):** tests covering V30MZ instructions
  and quirks, Bandai 2001/2003 non-power-of-two segment tables, Microwire EEPROM protection,
  deterministic RTC rollover, PPU planar LUT vs reference bit extraction across all four video
  modes, 200-case randomized lazy-vs-eager APU equivalence, eager-vs-fast `HLT` and polling-loop
  skipping, vertical control mapping, and savestate round-trip / layout-probe / corruption safety.
- **Bit-exact optimization equivalence (`wsemu-dev run` and `reload`):** compared the optimized
  build against baseline commit `50a8d60` across cumulative framebuffer, 48 kHz audio, and final
  RAM hashes ([Performance](performance.md)).
- **Compatibility lab (`wsemu-lab`):** unattended sweeps and `steady` determinism/savestate checks;
  published per-game observations live exclusively in the
  [compatibility database](https://emuforge.org/emulators/wsemu/compatibility/).

## What this can and cannot show

- **No physical console traces yet:** No physical WonderSwan with a debug interface or flash cart
  was available during development, so hardware rules and boot hand-off values rest on public
  documentation (`ws.nesdev.org`), data sheets, unit tests, and retail cartridge behavior.
- **External hardware test suites still pending:** `SingleStepTests/80186`, `WSCpuTest`,
  `WSTimingTest`, and `WSHWTest` have not yet been wired into local verification runs.
- **Automated sweeps do not prove end-to-end playability:** Passing unit tests or short automated
  runs shows that subsystems initialize and match documented rules, not that every title plays
  without glitches to its ending.
