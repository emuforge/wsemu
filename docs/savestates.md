# Savestates

wsemu supports full-machine savestates between frames, exposed through `WonderSwan::save_state` and
`WonderSwan::load_state` (`crates/wsemu-core/src/state.rs`). The standalone app provides ten slots
per game (`F2` save, `F4` load, `F6`/`F7` select slot) with thumbnail pictures and `--state N|FILE`
startup support.

## File wrapper and integrity

`WonderSwan::save_state` wraps the core state stream directly using `forge_state::pack` (and
`WonderSwan::load_state` unpacks it with `forge_state::unpack`):

- **Magic:** 8-byte prefix `EMUFORG\x01`.
- **Header section:** `FILE` (version 1) containing the emulator ID (`"wsemu"`), the 40-character
  lowercase SHA-1 hex identifier of the loaded ROM (`self.rom_sha1`), and a 64-bit FNV-1a checksum
  of the serialized payload.
- **Payload:** uncompressed little-endian, unpadded `forge-state` stream containing five top-level
  versioned sections.

Because `pack` and `unpack` happen inside `wsemu-core`, both standalone slot files and raw
libretro / `forge-c` savestate buffers carry the exact same `EMUFORG\x01` wrapper, cartridge SHA-1
binding, and FNV-1a corruption check. The ROM image itself is never stored in a savestate.

## Ordered `forge-state` sections

Every section begins with a 4-byte ASCII tag, a 32-bit little-endian version, and a 64-bit byte
length. `WonderSwan::visit_state` writes and reads five top-level sections in a fixed order:

| Order | Tag | Current version | Owning crate | Contents |
|---|---|---|---|---|
| 1 | `CPU ` | 1 | `wsemu-core` | NEC V30MZ general registers (`gpr[8]`), segment registers (`sreg[4]`), `ip`, `flags`, `halted`, and `irq_inhibit` |
| 2 | `SYS ` | 1 | `wsemu-core` | `is_color_hw`, full 64 KiB internal RAM blob, `sys_ctrl1` (`0xA0`), `sys_ctrl3` (`0x62`), GDMA registers (`0x40..=0x48`) and `dma_stall_cycles`, HBlank/VBlank timer control/reloads/counters (`0xA2..=0xAB`), interrupt base/enable/status/NMI (`0xB0`, `0xB2`, `0xB4`, `0xB7`), serial data/control (`0xB1`, `0xB3`), keypad select and current/previous input masks (`0xB5`), `line_cycles`, `frame_count`, and internal Microwire `Eeprom` state (storage blob + `reg_data`, `reg_cmd`, `reg_ctrl`, `write_enabled`, `protected`) |
| 3 | `DISP` | 1 | `wsemu-core` | Display control, backdrop, `cur_line`, `line_compare`, sprite base/first/count, map base, Screen 2 and sprite windows, Screen 1/2 scroll offsets, LCD control/icons/vtotal/vsync/seg, monochrome shade LUT (`0x1C..=0x1F`) and 16 palettes (`0x20..=0x3F`), `video_mode_reg` (`0x60`), 512-byte VBlank-latched `oam_latch`, and native `224x144` RGBA8888 framebuffer blob |
| 4 | `AUDI` | 1 | `wsemu-core` | 4-channel frequencies and volumes, Channel 3 sweep step/time/timer, Channel 4 noise control and 15-bit `lfsr`, wavetable base (`0x8F`), channel/output/voice control (`0x90`, `0x91`, `0x94`), HyperVoice latches/control/mode/toggle, Sound DMA source/length/reload/control/timer, per-channel timers and sample positions, and 48 kHz box-averaging accumulators (`sample_accum`, `mix_l`, `mix_r`, `mix_count`) |
| 5 | `CART` | 1 | `wsemu-core` | Bandai 2001/2003 bank registers (`bank_linear`, `bank_sram`, `bank_rom0`, `bank_rom1`), GPIO control/data (`0xCC`/`0xCD`), cartridge SRAM blob, `has_ee` flag + optional cartridge Microwire `Eeprom` state, and Seiko S-3511A `Rtc` state (status, time, alarm, command buffer, sub-second cycle accumulator) |

Not stored in a savestate: ROM bytes, transient ROM bank-switch prefetch buffer (cleared on load),
deferred cycle accumulators (`audio_pending` and `rtc_pending` are flushed before saving and zeroed
on load), derived lookup caches (`Cartridge::rom_seg_base`, `Display` RGBA palette caches, `Audio`
`cached_mix` / `next_event_cycles`, all rebuilt/invalidated on load), and app-level presentation or
extra settings (orientation override, LCD color correction, frame blending history, monochrome
palette preset, LCD icon strip, audio low-pass filter state).

## Save and load protocol

### Saving

1. `WonderSwan::save_state` flushes deferred audio (`hw.flush_audio()`) and RTC (`hw.flush_rtc()`)
   accumulators so all counters are exact at the frame boundary.
2. `visit_state` serializes `CPU `, `SYS `, `DISP`, `AUDI`, and `CART` into a `StateIo::save()`
   stream.
3. `forge_state::pack("wsemu", &self.rom_sha1, &bytes)` prepends `EMUFORG\x01` and the `FILE` v1
   header with the FNV-1a checksum.

### Loading

1. `forge_state::unpack` verifies the `EMUFORG\x01` magic, `"wsemu"` ID, matching cartridge SHA-1,
   and FNV-1a checksum before touching the core.
2. `forge_state::check(payload)` verifies section framing across the entire stream.
3. Deserialization runs into a cloned `WonderSwan` (`let mut candidate = self.clone()`). If
   `StateIo::failed()` is set, `load_state` returns an error without mutating the live console.
4. Structural invariants are checked: internal RAM must be `65,536` bytes, the framebuffer must be
   `224 * 144 * 4` bytes, and `lcd_vtotal` is clamped to at least `144`.
5. On success, `load_state` clears the CPU prefetch buffer, rebuilds `cart.rom_seg_base`,
   invalidates display palette and audio mix caches, zeroes `audio_pending` and `rtc_pending`,
   commits `*self = candidate`, and `apps/wsemu` resets LCD frame-blending and audio low-pass
   filter history.

## Versioning and layout-test rules

- **Section versions:** Every one of the five top-level sections carries its own version number
  (currently `1`). Adding a field bumps that section's version and preserves read compatibility for
  earlier versions.
- **Tests in `crates/wsemu-core/src/state.rs`:**
  - `savestate_round_trip_produces_identical_future_frames`: verifies bit-exact CPU, RAM hash,
    framebuffer, and 48 kHz audio continuation after loading a state.
  - `savestate_layout_probe_is_pinned`: probes the full stream with `StateIo::probe()` and asserts
    section tags and versions (`CPU v1`, `SYS v1`, `DISP v1`, `AUDI v1`, `CART v1`).
  - `damaged_savestate_fails_without_modifying_console`: mutates the serialized blob and verifies
    rejection with zero mutation of the running machine.
  - `wsemu-dev reload` and `wsemu-lab steady` verify mid-run savestate reload equivalence on real
    cartridges.

## Limitations

- **Cartridge and save memory coupling:** Because cartridge SRAM / EEPROM bytes are stored inside
  `CART`, loading a savestate restores save memory to its state at save time.
- **No mid-instruction bank-switch prefetch serialization:** Savestates are taken at frame
  boundaries where the 8-byte ROM bank-switch prefetch buffer is empty; `load_state` clears it
  unconditionally.
