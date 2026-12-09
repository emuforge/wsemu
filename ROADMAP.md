# Roadmap

Where wsemu is going. `docs/status.md` says where it is.

1. **Scaffold, license, logo, and attribution:** repository layout, MPL-2.0
   license, Pearl Blue handheld logo, and from-scratch source rules.
2. **NEC V30MZ CPU core:** full 80186/V30MZ instruction set, flags, interrupts,
   prefixes, cycle timings, and instruction tests (`docs/hw/cpu.md`).
3. **Memory bus, mappers, saves, and peripherals:** ASWAN/SPHINX address space,
   Bandai 2001/2003 cartridge mappers, SRAM, internal and cartridge 93LCxx
   Microwire EEPROM, Seiko S-3511 RTC, GDMA/SDMA, interrupts, timers, and
   controls (`docs/hw/memory-and-cartridges.md`).
4. **Display and audio:** 224×144 monochrome and 4,096-colour PPU (2 tilemaps,
   128 sprites, windows, LCD timing, horizontal/vertical rotation) and 4-channel
   wavetable/noise/sweep/voice + HyperVoice DMA APU (`docs/hw/display.md`,
   `docs/hw/audio.md`).
5. **Built-in boot ROM replacement and savestates:** HLE boot hand-off with
   internal EEPROM defaults and versioned `forge-state` savestates with
   determinism checks (`docs/hw/boot.md`).
6. **One binary and tools:** standalone app (`forge-app`), libretro core
   (`forge-libretro`), WebAssembly core (`forge-wasm`), headless developer CLI
   (`wsemu-dev`), compatibility lab (`wsemu-lab`), packages, and CI.
7. **Library testing, fixes, and optimization:** test against WonderSwan and
   WonderSwan Color cartridges, fix hardware edge cases, profile and optimize
   while proving bit-exact equivalence (`docs/performance.md`).

It is complete when it keeps all of
[the commandments](https://github.com/emuforge/harness/blob/main/guides/commandments.md).
`docs/status.md` lists those it does not keep yet.
