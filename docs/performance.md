# Performance

`wsemu` keeps its core fast through lazy event-driven audio catch-up, precomputed
planar/palette tables, branchless cartridge segment tables, and O(1) idle skipping
while preserving **bit-exact** RAM, framebuffer, audio, and savestate output
compared to the unoptimized cycle-by-cycle baseline (`50a8d60`). Every shortcut is
safe Rust (`#![forbid(unsafe_code)]`), needs no threads, performs no per-frame
heap allocations, and never recognises a named game or depends on a build option.

## How the core is kept cheap

| What is done | Why the result is the same |
|---|---|
| **Lazy-dirty RGBA palette caches (`Display`).** Monochrome shade/palette tables (`0x1C..=0x3F`) and WSC 12-bit colour palette RAM (`0xFE00..=0xFFFF`) are decoded into fixed `[[[u8; 4]; 16]; 16]` RGBA arrays only when dirty, and invalidated on register/palette-RAM writes and savestate loads. | Palette colours depend only on those registers, video mode `0x60`, and RAM `0xFE00..=0xFFFF`; nothing else can change an entry. |
| **Tile-row decoding with `u64` planar bit-spread tables (`PLANAR_LUT` / `PLANAR_LUT_FLIP`).** Each tilemap and sprite row decodes all 8 pixels at once (`decode_tile_row`), skips all-zero transparent rows immediately before palette lookup, skips Screen 2 entirely when an inside-only window misses scanline `y`, treats outside-only windows outside `y` as unclipped, and uses specialized 8-pixel aligned blits with zero-bounds-check 16-entry palettes. | The resulting 8 colour indices and window/priority/transparency decisions match per-pixel bit extraction on every pixel; verified by `display::tests::planar_lut_matches_reference_bit_extraction` across all four video modes and both flip directions. |
| **Event-driven lazy APU catch-up and cached stereo mixing (`Audio` / `Hardware`).** `Hardware::tick` accumulates quiet master cycles in `audio_pending` while `audio_pending + cycles < audio.cycles_to_next_event()` (earliest 48 kHz sample boundary, active Sound DMA byte, active Channel 3 sweep, or active audible wavetable channel step) and flushes via `tick_deferred` strictly before any crossing step, audio/SDMA/HyperVoice port access, wavetable/SDMA RAM write, cartridge bank change during SDMA, `save_state`, or end of `run_frame`. Stereo channel sums are cached in `cached_mix` and weighted by chunk length, with an O(1) silence fast path when all sources are disabled and muted-channel exclusion (`vol[ch] == 0` or `output_ctrl & 0x09 == 0`). | While no audible event fires, `cached_mix` is constant and every muted channel's phase/LFSR advances identically over a `<= 64`-cycle chunk. Verified by `audio::tests::lazy_event_batched_audio_matches_eager_stepping_across_200_random_cases`. |
| **16-entry cartridge ROM segment table and word bus fast paths (`Cartridge` / `Hardware`).** `Cartridge` maintains `rom_seg_base: [usize; 16]` (plus a trailing 64 KiB `0xFF` sentinel page for non-power-of-two ROMs) and precomputed `sram_base`, rebuilt only when banking ports (`0xC0..=0xC3`, `0xD0..=0xD5`) or savestates change. `Hardware` overrides `Bus::read_u16` / `write_u16` and `V30mz::fetch_u16` uses word reads directly. | Each segment maps one 64 KiB bank; lookup matches `read_rom_bank` for every address including unmapped `0xFF` banks (`cartridge::tests::seg_table_matches_direct_bank_read_across_all_segments_and_non_pow2`). Segment-offset `0xFFFF` wraparound still takes the two-byte slow path. |
| **O(1) `HLT` fast-skip and verified busy-wait polling loop skipping (`WonderSwan::run_frame`).** While halted with no unmasked IRQ pending, `run_frame` skips directly to the next scanline boundary or `gap - 1` before the next audio event. On repeated short backward branches (`<= 32` bytes), a cold `PollProbeBus` executes one full iteration and, if it performs zero memory/I/O writes, reads only pure read-only ports that cannot change mid-scanline, and returns with identical CPU state `(gpr, sreg, ip, flags)`, skips whole iterations up to strictly before the next scanline or audio event. A `failed_back_target` cache avoids re-probing active loops. | Every skipped cycle stays strictly before any scanline end, timer tick, interrupt, or audible audio event, and the boundary-crossing iteration runs instruction-by-instruction. Counting loops (`DEC CX; JNZ`) mutate CPU state and are never skipped. Verified by `console::tests::hlt_and_poll_loop_skipping_match_eager_execution`. |
| **Branchless 8-bit `SZP8_TABLE` ALU flag updates, O(1) shifts/rotates, and inline `run_frame` fast-tick.** `V30mz` updates `SF | ZF | PF | CF | AF | OF` with a single table lookup and bitmask instead of six conditional flag branches, computes multi-bit `ROL`/`ROR`/`RCL`/`RCR`/`SHL`/`SHR`/`SAR` (`shift8` / `shift16`) in O(1) bit arithmetic instead of bit-by-bit loops, and `run_frame` checks the quiet non-crossing cycle path inline. | Every flag bit and shift result matches the exact 80186/V30MZ equations on every instruction; verified exhaustively by `cpu::tests::o1_shift8_and_shift16_match_iterative_reference_for_all_ops_and_counts`. |
| **Fixed `Box<[u8; 65_536]>` internal RAM and contiguous GDMA burst copy (`Hardware`).** `Hardware::ram` uses a fixed-size 64 KiB array on the heap so LLVM proves RAM accesses in-bounds without per-access length checks. Incrementing `run_gdma` transfers into internal RAM from linear ROM (including across 64 KiB segment boundaries) or disjoint RAM use `copy_from_slice` / `copy_within` bursts, flushing audio once up front when overlapping wavetable or RAM-backed SDMA and marking colour palette RAM dirty when touching `0xFE00..=0xFFFF`. | Every byte, stall cycle, and cache invalidation matches word-by-word bus transfers; overlapping RAM copies, SRAM, wraparound, and decrementing transfers fall back to the exact word loop. Verified by `console::tests::gdma_burst_matches_word_copy_for_rom_ram_overlap_palette_and_wavetable`. |
| **Per-scanline `[u128; 144]` OAM bitmask cache and direct-to-framebuffer scanlines (`Display`).** `Display::latch_oam` builds a 128-bit per-scanline visibility mask indexed by physical OAM slot once per frame (rebuilt on savestate load). `render_scanline` rotates and masks the current scanline's bitmask for `(spr_first, spr_count)`, skips `scr2_opaque` tracking and sprite scanning on sprite-free scanlines, and renders Screen 1, Screen 2, and sprites directly into `self.framebuffer` without a stack staging copy. | Sprite priority order (`spr_first` wrapping mod 128, 32-sprite per-line cap) and vertical wraparound (`sy >= 249`) match the full 128-entry scan identically; verified by `display::tests::oam_line_mask_cache_matches_full_scan_for_wrapping_spr_first_and_y_wrap`. |
| **Single-step wavetable reload fast path (`Audio::step_channels`).** When an active channel timer expires with `elapsed < period` (the common case under event-driven catch-up), `step_channels` reloads `ch_timer = period - elapsed` and advances `ch_pos` (and LFSR noise) by 1 without executing 32-bit `/` and `%`. | Mathematically identical to `1 + elapsed / period` and `period - (elapsed % period)` whenever `elapsed < period`; verified by `audio::tests::channel_single_step_and_multi_step_reloads_match_exact_arithmetic`. |
| **Event-bounded `REP MOVS`/`REP STOS` batching and `PollProbeBus` guard (`V30mz` / `WonderSwan`).** When executing `REP MOVS`/`REP STOS` (`DF == 0`, no segment wraparound, code outside RAM, destination in writable RAM disjoint from wavetable and with no RAM-backed SDMA), `step_batched` executes multiple iterations via `copy_from_slice` / `copy_within` / `fill` strictly within the remaining cycles before the next scanline or audio event. `run_frame` requires `new_ip < prev_ip` before invoking `PollProbeBus` so repeated string instructions (`new_ip == prev_ip`) never trigger wasted probes. | Every batched cycle stays strictly before any scanline end, interrupt, or audio event; overlapping RAM copies, wavetable writes, `TF` single-step, and boundary-crossing iterations run single-step. Verified by `console::tests::batched_rep_movs_and_stos_match_eager_execution`. |

## How equivalence was checked

The baseline binary (`50a8d60`, before any optimization) and the optimized build
were compared bit-for-bit across the library and unit tests:

- **Full retail library check (`wsemu-dev run`, 180 frames each):** all **509 / 509**
  Bandai WonderSwan and WonderSwan Color ROMs matched **bit-for-bit** on cumulative
  framebuffer (`pic`), 48 kHz stereo PCM (`snd`), and final internal RAM (`ram`) FNV-1a
  hashes (0 mismatches).
- **8-title benchmark set (`wsemu-dev run` + `wsemu-dev reload`, 300 frames):** all 8
  titles matched **bit-for-bit** against `50a8d60` and passed mid-run savestate reload.
- **In-game savestate check:** *Final Fantasy* overworld `slot0.state` produced
  identical `state-diag` output on `50a8d60` and the optimized build.
- **Unit invariant tests (`cargo test --workspace`):** 41 `wsemu-core` tests, 3
  `wsemu` app tests, and 2 `wsemu-lab` tests pass, including the 200-case randomized
  lazy-vs-eager audio test, planar LUT vs reference bit-extraction test, non-power-of-two
  segment table test, eager-vs-fast `HLT` / polling-loop / batched `REP MOVS`/`STOS` tests,
  GDMA burst test, OAM bitmask cache test, single-step audio reload test, and exhaustive
  O(1) shift/rotate test.
- **Pass 2 clean A/B check (`e7d5973` vs `051aeb0`, 2,000 frames each):** all **12 / 12**
  diverse WS (5) and WSC (7) titles matched **bit-for-bit** on cumulative per-frame `pic`
  and `snd` hashes and final `ram` hash, and passed mid-run `wsemu-dev reload` (0 diffs).

## Measured speed

Measured on an **AMD Ryzen 9 5950X** (Linux x86-64, release build, 2026-12-09)
comparing baseline commit `50a8d60` against the optimized core.

### Headless runner (`wsemu-dev run` vs pure core `wsemu-dev core`, 300 frames, median of 3)

`wsemu-dev run` hashes the full 224×144 RGBA framebuffer and 48 kHz audio buffer
every frame (~105–110 µs/frame of hashing overhead included in both Before and After).
`wsemu-dev core` times only `WonderSwan::run_frame` (no per-frame hashing). At the
WonderSwan's ~75.47 Hz refresh rate, one frame budget is 13,250 µs.

| Game | `run` Before (µs/f) | `run` After (µs/f) | `run` Speedup | Pure `core` After (µs/f) | Core % of 1 CPU @ 75.47 Hz |
|---|---:|---:|---:|---:|---:|
| *Final Fantasy* | 985.0 | 257.6 | 3.82× | 150.9 | 1.14% |
| *Sorobang* (Vertical) | 891.2 | 253.7 | 3.51× | 153.8 | 1.16% |
| *Kidou Senshi Gundam Seed* | 940.1 | 281.0 | 3.35× | 182.8 | 1.38% |
| *Golden Axe* | 1,121.7 | 491.6 | 2.28× | 383.7 | 2.90% |
| *Digimon Adventure 02: Tag Tamers* | 1,127.9 | 524.3 | 2.15× | 420.9 | 3.18% |
| *Guilty Gear Petit* | 655.2 | 328.0 | 2.00× | 225.0 | 1.70% |
| *Anchorz Field* | 678.0 | 343.3 | 1.97× | 240.5 | 1.82% |
| *Digital Monster: D-Project* | 773.6 | 412.3 | 1.88× | 311.6 | 2.35% |

Across the eight titles, `wsemu-dev run` time fell to **0.40×** of baseline
(geometric mean **0.397×**, 2.48× average speedup including hashing), and pure
core execution takes **151–421 µs/frame** (1.1–3.2% of one CPU core at 75.47 Hz).

Headless `perf stat` on 300 frames of `wsemu-dev run`:

| Game | Cycles Before | Cycles After | Instructions Before | Instructions After |
|---|---:|---:|---:|---:|
| *Final Fantasy* | 1.51B | 0.46B (3.28× fewer) | 5.93B | 1.28B (4.64× fewer) |
| *Golden Axe* | 1.72B | 0.78B (2.21× fewer) | 6.87B | 2.60B (2.64× fewer) |

### Whole standalone app in use (`wsemu`)

Measured with `perf stat` on the full `wsemu` standalone app (OpenGL + PulseAudio +
gamepad polling, 300 frames = 4.01 s wall time, 0 late frames, 0 audio underruns)
starting from an in-game *Final Fantasy* overworld savestate (`slot0.state`, AMD
Ryzen 9 5950X, 2026-12-09):

| Metric | Before (`50a8d60`) | After | Change |
|---|---:|---:|---|
| Total CPU time (`task-clock`) | 573.7 ms | 232.7 ms | 2.47× less |
| User CPU time | 530.0 ms | 175.2 ms | 3.02× less |
| % of one CPU core | 13.8% | 5.6% | −8.2 pts |
| User cycles (`cycles:u`) | 1.93B | 0.64B | 3.01× fewer |
| Retired instructions (`instructions:u`) | 7.68B | 1.67B | 4.61× fewer |

In the optimized build, `wsemu-core` itself uses ~1.1% of one CPU core on *Final
Fantasy*; the remaining ~4.5% is `forge-app`'s 75.47 Hz OpenGL presentation,
PulseAudio 48 kHz thread, and gamepad polling.

### Pass 2: RAM/GDMA, OAM cache, direct scanlines, audio reload, O(1) shifts, and `REP` batching (`e7d5973` -> `051aeb0`)

Measured on an **AMD Ryzen 9 5950X** (Linux x86-64, release build, `taskset -c 4`,
3 alternating rounds on an idle CPU, self-check noise floor `1.001x`, 2026-12-14)
timing pure core execution (`wsemu-dev core`, 2,400 frames per title) across 12
WonderSwan (5) and WonderSwan Color (7) titles:

| Game | Before (`e7d5973`, µs/f) | After (`051aeb0`, µs/f) | Speedup |
|---|---:|---:|---:|
| *Blue Wing Blitz* (WSC) | 171.0 | 158.5 | 1.079× |
| *Final Fantasy* (WSC) | 157.0 | 149.7 | 1.049× |
| *Mr. Driller* (WSC) | 223.1 | 213.1 | 1.047× |
| *Klonoa: Moonlight Museum* (WS) | 93.2 | 89.1 | 1.046× |
| *Makaimura for WonderSwan* (WS) | 331.9 | 319.5 | 1.039× |
| *GunPey* (WS) | 158.8 | 153.8 | 1.033× |
| *Guilty Gear Petit* (WSC) | 251.2 | 244.7 | 1.027× |
| *Super Robot Taisen* (WS) | 197.9 | 193.1 | 1.025× |
| *Rockman & Forte* (WS) | 179.2 | 176.4 | 1.016× |
| *Final Fantasy II* (WSC) | 164.8 | 162.7 | 1.013× |
| *Golden Axe* (WSC) | 480.6 | 476.5 | 1.009× |
| *Judgement Silversword* (WSC) | 321.4 | 320.1 | 1.004× |

Across all 12 titles, pure core frame time improved universally (12/12 positive, 0
regressions): **1.004×** min, **1.030×** median, **1.032×** geometric mean (`-3.09%`
frame time, `0.9691×` of `e7d5973`), **1.079×** max, with **-4.78%** fewer retired
instructions (`perf stat -e instructions:u` geometric mean). Gains are largest
(+4.4% to +7.3%) on GDMA/4bpp/audio/mono-BG titles (*Blue Wing Blitz*, *Final
Fantasy*, *Mr. Driller*, *Klonoa*) and modest (+0.4% to +0.9%) on heavy CPU and
dense-sprite workloads (*Judgement Silversword*, *Golden Axe*).

**What this does not show:** performance on low-power ARM or older x86 hardware
(not yet measured), WebAssembly build throughput, or multi-minute gameplay runs.

## What was tried and dropped

| What | What happened |
|---|---|
| Forcing `#[inline(always)]` on `V30mz::{mem_read_u16, mem_write_u16, read_rm8, write_rm8, read_rm16, write_rm16}` | Doubled release compile time (2.7 s → 4.9 s) and regressed CPU-heavy titles (*Digimon 02 Tag Tamers*, *Anchorz Field*) by 3–5% due to instruction-cache bloat in the 256-opcode `exec_instruction` dispatch loop; reverted. |
| Re-probing every short backward branch on each iteration of active memory-writing loops | Spent ~10% of *Digital Monster: D-Project* inside `PollProbeBus`; fixed by caching `failed_back_target` until control leaves the loop. |

## Measuring again

```
cargo build --release -p wsemu -p wsemu-dev
target/release/wsemu-dev run  /path/to/game.wsc 300
target/release/wsemu-dev core /path/to/game.wsc 300
perf stat -e task-clock,cycles:u,instructions:u -- target/release/wsemu /path/to/game.wsc --frames 300
```
