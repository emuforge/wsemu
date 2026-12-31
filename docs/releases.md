# Releases

Release notes for versioned releases of wsemu. For per-game test results and screenshots, see the
[compatibility database](https://emuforge.org/emulators/wsemu/compatibility/).

## 0.1.2

Shared `forge` runtime upgrade bringing the standalone mini-frontend pause menu, cross-platform
savestate handling, Android performance hints, and `wasmemu` WebAssembly runtime integration.

- **Shared mini-frontend pause menu:** standalone builds on desktop and mobile now use `forge-app`'s
  in-game pause overlay with 16-language localization (matching OS locale automatically), DPI-aware
  landscape and portrait layouts, savestate slot cards with thumbnails, and mouse, keyboard,
  gamepad, and touch navigation.
- **Cross-platform savestates:** `forge-state` and `forge-app` now support section peek/skip and
  `EMUFORG` auto-unpack for seamless savestate sharing across standalone, `emuforge` frontend,
  `emuserver`, and `wasmemu`.
- **Android performance hints:** enables `forge-app`'s Android ADPF `APerformanceHint` frame-pacing
  hints.
- **WebAssembly and `wasmemu`:** integrates `forge`'s shared `emuforge-worker.mjs` runtime, 180 ms
  audio ring-buffer latency cap, `soundRate` reporting on every audio packet, `wasmemu-ui.wasm`
  overlay support, and automatic publishing to `wasmemu.emuforge.org`'s `stable` channel.
- **Developer CLI and docs:** `wsemu-dev --help` now exits cleanly with status 0, `tools/check.sh`
  runs the `bins` verification step, and documentation covers the full emuforge ecosystem
  (`emuforge` frontend, `emuserver`, and `wasmemu`).

## 0.1.1

The same emulation as 0.1.0, with the newer shared app and core interface from `forge`.

- **Smaller downloads:** the Linux programs, libraries and AppImages have no debug information. CI keeps
  it apart, for reading crash reports.
- **Every button has a default key,** also one that a gamepad does not have.
- **For front ends:** core interface 0.3. A page is told the exact shape of the picture, so a game in a
  browser looks as it does in the app.
- **The app** looks at gamepads less often while there is none, which uses less of the processor.

## 0.1.0 - Alpha baseline

**Alpha baseline release.** wsemu 0.1.0 is the first versioned baseline for Bandai WonderSwan
(ASWAN), WonderSwan Color (SPHINX), and SwanCrystal (SPHINX2) emulation in pure safe Rust
(`#![forbid(unsafe_code)]` across the core), written from public hardware documentation and tests
under MPL-2.0. Pocket Challenge V2 is out of scope.

### Supported hardware and file formats

- **Models:** WonderSwan (monochrome, 16 KiB RAM, 1 Kbit internal EEPROM), WonderSwan Color
  (64 KiB RAM, 16 Kbit internal EEPROM), and SwanCrystal, with `Auto` defaulting to WonderSwan
  Color hardware.
- **File formats:** `.ws` and `.wsc` cartridge images, uncompressed or inside `.zip` archives.
- **CPU:** NEC V30MZ 16-bit real-mode processor (3.072 MHz) implementing the full 80186/V30MZ ISA,
  interrupt shadows, WonderSwan `HLT` wake-up even with `IF == 0`, and 8-byte ROM bank-switch
  prefetch snapshotting.
- **Memory, cartridges, EEPROM, and RTC:** 20-bit physical bus, Bandai 2001 and Bandai 2003 ROM and
  SRAM banking (including top-aligned non-power-of-two ROMs), 8 to 512 KiB battery-backed SRAM,
  1/8/16 Kbit Microwire 93LCx6 internal and cartridge EEPROMs, deterministic Seiko S-3511A RTC,
  WSC GDMA, HBlank/VBlank timers, and prioritized interrupt controller.
- **Display (PPU):** 224x144 scanline renderer supporting monochrome 2bpp planar, WSC 2bpp planar,
  WSC 4bpp planar, and WSC 4bpp packed modes, Screen 1 and Screen 2 tilemaps, inside/outside
  Screen 2 and sprite windows, 128 sprites (32 per scanline) with VBlank OAM latching, and
  horizontal / 90-degree CCW vertical orientation driven by `LCD_ICON` (`0x15`) and cartridge
  footer metadata.
- **Audio (APU):** 4 wavetable channels, Channel 2 direct 8-bit PCM voice mode, Channel 3
  hardware frequency sweep, Channel 4 15-bit LFSR noise, WSC Sound DMA (4/6/12/24 kHz), and
  HyperVoice, downsampled to 48 kHz stereo PCM.
- **Built-in boot ROM replacement:** Initializes documented ASWAN/SPHINX post-boot hand-off state
  and internal EEPROM defaults so cartridges start directly at `FFFF:0000` with no external Bandai
  boot ROM.

### Published platforms and packaging

Matches `.github/workflows/ci.yml` and [Releasing](releasing.md):

- **Linux (`x86_64` and `aarch64`, both glibc 2.28+ and musl/Alpine):** standalone `.AppImage` and
  `.tar.gz`, `wsemu-lab`, and dual-export libretro + `forge-c` core zips.
- **macOS (universal `arm64` + `x86_64`):** `wsemu.app` bundle and dual-export libretro + `forge-c`
  core zip.
- **iOS (`arm64`):** unsigned/ad-hoc `.ipa` for sideloading and `forge-c` / libretro core framework.
- **Windows (`x86_64`):** portable `.zip` with static MSVC CRT (`wsemu.exe` and
  `wsemu_libretro.dll`) plus standalone libretro core zip.
- **Android (`arm64`):** signed `.apk` and dual-export libretro + `forge-c` core zip.
- **WebAssembly (`wasm32`):** zero-import `wsemu.wasm` module with JS/TS bindings and native `.zip`
  / `.ws` / `.wsc` loading.

### Core and app features

- Shared `forge-app` standalone overlay menu (native 224x144 / 144x224 aspect), ten savestate
  slots with thumbnails, fast forward, screenshots, automatic control rotation in vertical mode,
  headphone/speaker audio toggle, language preference, customizable controls, `--control` socket,
  and `--core` mode.
- Versioned 5-section `forge-state` savestates (`CPU `, `SYS `, `DISP`, `AUDI`, `CART`) bound to
  the cartridge SHA-1 with FNV-1a integrity verification, plus exposed system RAM (`16 KiB` /
  `64 KiB`) for front-end tools.
- Dual-export `apps/wsemu-libretro` library exporting both `retro_*` and `emuforge_*` (v0.2) with
  embedded icon, controller layout/SVG assets, and cartridge footer identification.
- Default-built optional extras (zero cost when Off / Greyscale): WonderSwan Color / SwanCrystal
  LCD color correction and frame blending (`forge-extra-lcd`), 7 monochrome palette presets,
  hardware LCD status icon strip (`0x15` + headphones), and audio low-pass filter.
- Bit-exact optimization pass covering lazy palette caches, 8-pixel planar LUT decoding,
  event-driven lazy APU catch-up, branchless 16-entry ROM segment tables, O(1) `HLT` skipping, and
  verified busy-wait polling-loop skipping ([Performance](performance.md)).

### Known limitations

- V30MZ per-instruction cycle counts are approximations; instruction prefetch timing and ROM
  waitstate bus contention are not modeled cycle-by-cycle.
- Display rendering operates at scanline granularity rather than mid-scanline dot-by-dot.
- Microwire EEPROM reads/writes complete immediately without emulating millisecond busy delays,
  and Bandai 2003 WonderWitch flash programming commands are not yet implemented.
- Serial port (`0xB1`/`0xB3`) provides single-console TX-empty status only; multi-instance link
  cable is not yet implemented.
- Rewind is not yet wired in `forge-app`, and external hardware test suites
  (`SingleStepTests/80186`, `WSCpuTest`, `WSHWTest`) remain to be integrated into local verification.

### Documentation

- [Using wsemu](using.md)
- [Status](status.md)
- [Features](features.md)
- [Architecture](architecture.md)
- [Savestates](savestates.md)
- [How it was made](how-it-was-made.md)
- [Releasing](releasing.md)
- [Attribution](../ATTRIBUTION.md)
- [Compatibility database](https://emuforge.org/emulators/wsemu/compatibility/)

## 0.0.1

Initial pre-alpha milestone tagging `forge-c` v0.2 C API dual-export and WonderSwan controller
layout assets in `apps/wsemu-libretro`, along with standard WonderSwan options, default-built
LCD/palette/icon/audio extras, vertical 90-degree CCW control mapping, `LCD_ICON` (`0x15`)
auto-orientation, HLT/prefetch/boot fixes, optimization pass, WebAssembly core support, and
multi-platform CI releases.
