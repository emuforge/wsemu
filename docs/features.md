# Features

`wsemu` has the
[base](https://github.com/emuforge/harness/blob/main/guides/commandments.md#the-base)
that every emuforge core has, and emulates the Bandai WonderSwan and WonderSwan
Color hardware. Pocket Challenge V2 is out of scope. **State** is *done*,
*planned*, or *not for this console* with the reason.

## The base

| Feature | State |
|---|---|
| One binary with standard wrapping: standalone, `--core`, C API, libretro, and WebAssembly | planned |
| A game from its file on the command line, and the base's options | planned |
| The menu overlay, from forge: pause, savestates, controls, settings, reset, and quit | planned |
| Window and fullscreen, aspect ratio (`224:144` / `144:224`), integer scaling, VSync, frame rate on screen, screenshots | planned |
| Sound and volume (48 kHz stereo) | planned |
| Gamepads and keyboard, plugged in at any time | planned |
| Standard button mapping, with every control able to be mapped again | planned |
| The console's own saves (cartridge SRAM and Microwire EEPROM) | planned |
| Ten savestate slots for each game, with pictures, and starting from a state | planned |
| Settings kept between runs, and changed while a game runs (orientation, console model) | planned |
| Fast forward, from forge | planned |
| Rewind, from forge | planned (waiting on forge) |
| 3D picture options, widescreen, rumble, disc speed, CPU choice | not for this console (2D cartridge handheld with one NEC V30MZ CPU) |

## The console's hardware

| Hardware | State |
|---|---|
| File formats: `.ws`, `.wsc`, and `.zip` | planned |
| NEC V30MZ 16-bit CPU (3.072 MHz, 80186-compatible instruction set and V30MZ timings) | planned |
| ASWAN (WonderSwan) 16 KB RAM and SPHINX/SPHINX2 (WonderSwan Color / SwanCrystal) 64 KB RAM memory map | planned |
| Display controller: 224×144 LCD, 8-shade monochrome and 4,096-colour 2bpp/4bpp planar & packed modes, 2 tilemaps, 128 sprites, windows, LCD timing and IRQs, horizontal and vertical orientation | planned |
| Audio engine: 4 wavetable channels (noise on ch4, sweep on ch3, PCM voice on ch2), stereo panning, and WSC HyperVoice DMA | planned |
| Interrupt controller, HBlank/VBlank timers, GDMA, and Sound DMA | planned |
| Dual-orientation controls (X1–X4, Y1–Y4, A, B, Start, Sound) | planned |
| Internal Microwire EEPROM (93LC46 / 93LC66 / 93LC86) | planned |
| Cartridge mappers: Bandai 2001 and Bandai 2003 (ROM banking, SRAM, cartridge EEPROM, Seiko S-3511 RTC) | planned |
| Built-in boot ROM replacement (no external Bandai boot ROM needed) | planned |
| Serial / link port | planned (single-console stub first; multi-instance link later) |
| Pocket Challenge V2 (KARNAK mapper) | not for this console (out of scope for `wsemu`) |

## Extras

Everything else is an
[extra](https://github.com/emuforge/harness/blob/main/guides/commandments.md#extras):
an optional crate that plugs in. `wsemu` has no extras yet.
