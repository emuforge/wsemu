# wsemu

wsemu is a Bandai WonderSwan, WonderSwan Color, and SwanCrystal emulator core written in pure safe
Rust, part of [emuforge](https://emuforge.org).

These pages are built from the `docs/` folder of [the repository](https://github.com/emuforge/wsemu)
at `main`. Per-game test results live in the
[compatibility database](https://emuforge.org/emulators/wsemu/compatibility/), never in these pages.

## Ecosystem

wsemu runs standalone and across the broader [emuforge](https://emuforge.org) ecosystem:

- **[emuforge frontend](https://emuforge.org/frontend/):** one multi-system app for Linux, macOS,
  Windows, Android, and iOS that downloads SHA-256-verified `forge-c` cores on demand and shares
  cartridge saves and savestates with standalone builds.
- **[emuserver](https://emuforge.org/server/):** self-hosted server for your own game library with
  in-browser play, server streaming, cross-device save sync, and pairing with the emuforge app.
- **[wasmemu](https://emuforge.org/web/):** embeddable WebAssembly player (`<emuforge-player>`,
  `wasmemu-pack`) serving wsemu's `stable` and `nightly` browser cores at `wasmemu.emuforge.org`.

## Using and building

- **[Using wsemu](using.md)**: running games, horizontal and vertical controls, menu settings,
  default-built extras, saves, and platform notes.
- **[Status](status.md)**: what console subsystems and apps are implemented, commandments
  remaining, and known gaps and guesses.
- **[Features](features.md)**: emuforge base features, WonderSwan / WonderSwan Color hardware
  coverage, and optional extras.
- **[Development](development.md)**: building, `tools/check.sh`, `wsemu-dev`, `wsemu-lab`, and
  libretro/WebAssembly builds.
- **[Releasing](releasing.md)**: CI workflows, published artifacts for each platform, and local
  release builds.
- **[Releases](releases.md)**: release notes for versioned releases.

## Design

- **[Architecture](architecture.md)**: crates, apps, clocks, frame loop, I/O port map, subsystem
  interactions, and deferred execution.
- **[Performance](performance.md)**: bit-exact optimizations across display, audio, bus, `HLT`,
  and polling loops, plus measured timings.
- **[Savestates](savestates.md)**: `forge-state` file wrapper, five versioned sections, validation,
  and layout tests.
- **[How it was made](how-it-was-made.md)**: owner decisions, agent work, verification methods, and
  caveats.

## Hardware and formats

- **[The hardware](hw/README.md)**: dedicated reference pages for the [NEC V30MZ CPU](hw/cpu.md),
  [memory, cartridges, EEPROM, and RTC](hw/memory-and-cartridges.md),
  [display controller (PPU)](hw/display.md), [audio engine (APU)](hw/audio.md), and
  [built-in boot ROM replacement](hw/boot.md).

wsemu is our own implementation written from public hardware documentation and tests, licensed
under the Mozilla Public License 2.0 ([COPYING](../COPYING)). Full credits are in
[Attribution](../ATTRIBUTION.md). No game, boot ROM, or other console data is included.
