# Features

wsemu implements the
[base](https://github.com/emuforge/harness/blob/main/guides/commandments.md#the-base) shared by
emuforge emulators alongside Bandai WonderSwan, WonderSwan Color, and SwanCrystal hardware
emulation. Pocket Challenge V2 is out of scope. **State** is *done*, *started*, *planned*, or
*not for this console* with the reason.

## The base

| Feature | State |
|---|---|
| Standalone app, `--control`, `--core`, `forge-c` C API (v0.2), libretro core, and WebAssembly core | done: standalone (`apps/wsemu`), dual-export libretro + `forge-c` (`apps/wsemu-libretro`), and zero-import Wasm (`apps/wsemu-wasm`) are published on CI releases ([Releasing](releasing.md)) |
| Open games from file picker or command line | done: `.ws`, `.wsc`, or `.zip` archives |
| Shared `forge-app` menu overlay: pause, savestates, controls, settings, reset, quit | done |
| Window, fullscreen, native aspect ratio (`224:144` / `144:224`), integer scaling, VSync, FPS display, screenshots | done |
| Audio output and volume control (48 kHz stereo, headphones/speaker output selection) | done |
| Gamepad (hot-plugged) and keyboard input with automatic 90-degree CCW control rotation | done |
| Standard emuforge button mapping, customizable in menu | done ([Using wsemu](using.md#controls-and-orientation)) |
| Console saves (cartridge SRAM and Microwire EEPROM) | done ([Memory, cartridges, EEPROM, and RTC](hw/memory-and-cartridges.md)) |
| Ten savestate slots per game with thumbnails, `--state` boot, and exposed system RAM (`16 KiB` / `64 KiB`) | done: 5-section versioned `forge-state` format ([Savestates](savestates.md)) |
| Settings persisted between runs and applied live where hardware allows | done: Orientation, Auto-Rotate Controls, Audio Output, System Language, and extras apply live; Console Model applies on reset ([Using wsemu](using.md#settings)) |
| Fast forward and rewind | started: fast forward is done (`Tab`); rewind is planned once wired in `forge-app` |
| 3D picture options, widescreen, rumble, disc speed, CPU choice, host performance profile | not for this console: 2D cartridge handheld with one NEC V30MZ CPU and low host CPU usage ([Performance](performance.md)) |

## The console's hardware

| Hardware | State |
|---|---|
| File formats: `.ws`, `.wsc`, and `.zip` archives | done ([Memory, cartridges, EEPROM, and RTC](hw/memory-and-cartridges.md)) |
| NEC V30MZ 16-bit CPU (3.072 MHz, 80186/V30MZ ISA, `HLT` wake with `IF == 0`, ROM bank-switch prefetch) | done ([NEC V30MZ CPU](hw/cpu.md)) |
| ASWAN (16 KiB RAM) and SPHINX / SPHINX2 (64 KiB RAM) memory map and WSC GDMA | done ([Memory, cartridges, EEPROM, and RTC](hw/memory-and-cartridges.md)) |
| Display controller: 224x144 LCD, mono 8-shade and WSC 4,096-color 2bpp/4bpp planar and packed modes, Screen 1/2, windows, 128 sprites, VBlank OAM latch, `LCD_ICON` (`0x15`) orientation | done ([Display controller](hw/display.md)) |
| Audio engine: 4 wavetable channels, Channel 2 PCM voice, Channel 3 sweep, Channel 4 15-bit LFSR noise, WSC Sound DMA, HyperVoice, headphones/speaker output | done ([Audio engine](hw/audio.md)) |
| Interrupt controller (8 prioritized sources), HBlank/VBlank timers, and `0xB5` keypad multiplexing (`X1..X4`, `Y1..Y4`, `A`, `B`, `Start`) | done ([Architecture](architecture.md)) |
| Internal Microwire EEPROM (`93LC46` / `93LC86`) with hardware write-protection latch | done ([Memory, cartridges, EEPROM, and RTC](hw/memory-and-cartridges.md)) |
| Cartridge mappers: Bandai 2001 and Bandai 2003 (ROM banking, 8 to 512 KiB SRAM, 1/8/16 Kbit cartridge EEPROM, deterministic Seiko S-3511A RTC) | done ([Memory, cartridges, EEPROM, and RTC](hw/memory-and-cartridges.md)) |
| Built-in boot ROM replacement (documented ASWAN/SPHINX hand-off and internal EEPROM defaults) | done ([Built-in boot ROM replacement](hw/boot.md)) |
| Bandai 2003 WonderWitch flash programming | planned |
| Serial / link port | started: single-console TX-ready stub; multi-instance link cable planned |
| Pocket Challenge V2 (KARNAK mapper) | not for this console: explicitly out of scope |

## Extras

[Extras](https://github.com/emuforge/harness/blob/main/guides/commandments.md#extras) are optional
features outside the core hardware rules that plug in at the app layer (`apps/wsemu/Cargo.toml`).
All extras below are built by default and do zero extra work when set to `Off` / `Greyscale`:

| Extra | Feature flag | State |
|---|---|---|
| WonderSwan Color and SwanCrystal LCD color correction and frame blending (`forge-extra-lcd`) | `lcd` | done |
| 7 monochrome palette presets (Greyscale, WonderSwan, WonderSwan Color, SwanCrystal, GB DMG, GB Pocket, Virtual Boy) | `palettes` | done |
| Hardware LCD status icon strip (`0x15` Sleep/Vertical/Horizontal/Aux1..3 + Headphones) | `lcd_icons` | done |
| Audio low-pass smoothing filter | `audio_filter` | done |
| Custom shaders, cheats, HD texture packs | none | planned |
