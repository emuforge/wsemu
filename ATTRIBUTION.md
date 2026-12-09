# Attribution

**wsemu is our own implementation, written from public documentation and tests,** and not a port
of another emulator. Our code is MPL-2.0 (`COPYING`). It is not called a clean room: AI agents
write it with a person, and what they learned in their training cannot be ruled out.
[How it was made](docs/how-it-was-made.md) says how, and
[the harness](https://github.com/emuforge/harness/blob/main/guides/from-scratch.md) has the general
rules.

It rests on the research of many people. They have no part in wsemu: please report its problems
here, and not to them. If somebody is missing or something is wrong, please say so: that comes
first.

## The people whose research it rests on

- **Adrian "asie" Siekierka and the WSdev / NESdev community ([WSdev Wiki](https://ws.nesdev.org/))**,
  for public hardware documentation of the Bandai WonderSwan (ASWAN), WonderSwan Color (SPHINX),
  SwanCrystal (SPHINX2), NEC V30MZ quirks and cycle timings, display controller, audio engine,
  DMA, interrupts, timers, internal EEPROM, cartridge mappers (Bandai 2001 and 2003), and boot
  ROM hand-off state.
- **NEC Corporation** and **Intel Corporation**, for the public NEC V30MZ and Intel 80186
  programmer's reference manuals and instruction-set specifications.
- **Microchip Technology**, for the public 93LC46 / 93LC56 / 93LC66 / 93LC86 Microwire serial
  EEPROM data sheets.
- **Seiko Instruments**, for the public S-3511A serial real-time clock data sheet.
- **SingleStepTests (`SingleStepTests/80186`, MIT)**, by Tom Harte and contributors, for
  hardware-generated Intel 80186 single-instruction test cases (run from outside this repository
  when `$CHIP_TESTS` is set).
- **Fredrik Ahlberg / FluBBa and the WonderSwan homebrew community**, for public WonderSwan
  hardware test ROMs (`WSCpuTest`, `WSTimingTest`, `WSHWTest`, `rtctest`, `ws-test-suite`), run
  from outside this repository.

## Not used

- The source code of any WonderSwan emulator (including ares, Mesen2, MesenCE, Mednafen,
  Beetle Cygne, Cygne, Oswan, and BizHawk's WonderSwan core), in any language or form, and any
  HDL/FPGA core.
- Bandai's internal WonderSwan, WonderSwan Color, or SwanCrystal boot ROMs or any disassembly of
  them.
- Leaked or confidential documents.

## Crates that it is built with

`cargo deny check` checks that the license of each dependency is allowed (`deny.toml`).

| Crate | By | License | Used for |
|---|---|---|---|
| [forge](https://github.com/emuforge/forge) (`forge-state`, `forge-app`, `forge-libretro`, `forge-wasm`, `forge-sweep`) | emuforge | MPL-2.0 (`forge-libretro` includes libretro types from `libretro.h`, MIT) | savestates, standalone app, libretro core, WebAssembly core, and compatibility lab |

This software is based in part on the work of the Independent JPEG Group (through the
`jpeg-encoder` crate, which writes screenshots).
