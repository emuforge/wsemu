# Features

`wsemu` has the
[base](https://github.com/emuforge/harness/blob/main/guides/commandments.md#the-base)
that every emuforge core has, and emulates the Bandai WonderSwan and WonderSwan
Color hardware. Pocket Challenge V2 is out of scope. **State** is *done*,
*planned*, or *not for this console* with the reason.

## The base

| Feature | State |
|---|---|
| One binary with standard wrapping: standalone, `--core`, C API, libretro, and WebAssembly | done |
| A game from its file on the command line, and the base's options | done |
| The menu overlay, from forge: pause, savestates, controls, settings, reset, and quit | done |
| Window and fullscreen, aspect ratio (`224:144` / `144:224`), integer scaling, VSync, frame rate on screen, screenshots | done |
| Sound and volume (48 kHz stereo) | done |
| Gamepads and keyboard, plugged in at any time | done |
| Standard button mapping, with every control able to be mapped again | done |
| The console's own saves (cartridge SRAM and Microwire EEPROM) | done |
| Ten savestate slots for each game, with pictures, and starting from a state | done |
| Settings kept between runs, and changed while a game runs (**Orientation**, **Console Model**) | done |
| Fast forward, from forge | done |
| Rewind, from forge | planned (waiting on forge) |
| 3D picture options, widescreen, rumble, disc speed, CPU choice | not for this console (2D cartridge handheld with one NEC V30MZ CPU) |

## The console's hardware

| Hardware | State |
|---|---|
| File formats: `.ws`, `.wsc`, and `.zip` | done ([Memory and cartridges](hw/memory-and-cartridges.md)) |
| NEC V30MZ 16-bit CPU (3.072 MHz, 80186-compatible instruction set and V30MZ timings) | done ([NEC V30MZ CPU](hw/cpu.md)) |
| ASWAN (16 KiB RAM) and SPHINX / SPHINX2 (64 KiB RAM) memory map | done ([Memory and cartridges](hw/memory-and-cartridges.md)) |
| Display controller: 224×144 LCD, mono 8-shade and WSC 4,096-colour 2bpp/4bpp planar & packed modes, 2 tilemaps, 128 sprites, windows, LCD timing and IRQs, horizontal and vertical orientation | done ([Display controller](hw/display.md)) |
| Audio engine: 4 wavetable channels (noise on ch4, sweep on ch3, PCM voice on ch2), stereo panning, and WSC HyperVoice + Sound DMA | done ([Audio engine](hw/audio.md)) |
| Interrupt controller, HBlank/VBlank timers, and WSC GDMA | done ([Architecture](architecture.md)) |
| Dual-orientation controls (`X1–X4`, `Y1–Y4`, `A`, `B`, `Start`) | done ([Memory and cartridges](hw/memory-and-cartridges.md)) |
| Internal Microwire EEPROM (`93LC46` / `93LC86`) | done ([Memory and cartridges](hw/memory-and-cartridges.md)) |
| Cartridge mappers: Bandai 2001 and Bandai 2003 (ROM banking, SRAM, cartridge EEPROM, Seiko S-3511A RTC) | done ([Memory and cartridges](hw/memory-and-cartridges.md)) |
| Built-in boot ROM replacement (no external Bandai boot ROM needed) | done ([Built-in boot ROM replacement](hw/boot.md)) |
| Serial / link port | single-console TX-ready stub; multi-instance link planned |
| Pocket Challenge V2 (KARNAK mapper) | not for this console (out of scope for `wsemu`) |

## Extras

Everything else is an
[extra](https://github.com/emuforge/harness/blob/main/guides/commandments.md#extras):
an optional crate that plugs in. `wsemu` has no extras yet.
