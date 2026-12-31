# Using wsemu

How to run games, use horizontal and vertical orientations and controls, configure settings and
extras, manage saves and savestates, and use wsemu across supported platforms.

## Starting a game

wsemu opens Bandai WonderSwan, WonderSwan Color, and SwanCrystal cartridges in `.ws` or `.wsc`
format, either uncompressed or inside a `.zip` archive.

- **Graphical picker:** start `wsemu` with no arguments (from your desktop menu, Finder/Dock on
  macOS, or the app icon on Android/iOS) to open a file picker.
- **Command line:**

```sh
wsemu path/to/game.ws [options]
wsemu path/to/game.wsc [options]
wsemu path/to/game.zip [options]
```

When **Console Model** is set to `Auto`, wsemu boots on WonderSwan Color hardware, which runs both
WonderSwan Color titles (including color titles whose footer byte `0x07` is `0` so they can show a
warning screen on original monochrome hardware) and backwards-compatible monochrome WonderSwan
titles.

Common command-line options (shared across `forge-app` emulators):

| Option | Effect |
|---|---|
| `--data-dir DIR` | Override the data folder (saves, states, settings, screenshots) |
| `--fullscreen` | Start in fullscreen and save the setting |
| `--volume N` | Set output volume (`0` to `100`) for this run |
| `--state N\|FILE` | Start directly from savestate slot `0`..`9` or a `.state` file |
| `--log LEVEL` | Log verbosity: `off`, `error`, `warn`, `info` (default), `debug`, `trace` |
| `--frames N` | Exit after `N` frames (for automated runs) |
| `--screenshot-at N` | Save a screenshot at frame `N` |
| `--screenshot-dir DIR` | Directory for screenshots (default: `screenshots/` in the data folder) |
| `--control[=PATH]` | Open a local Unix control socket alongside the window |
| `--core` | Run headless-menu mode driven by JSON over stdin/stdout for a front end |
| `--install-desktop` | Install the Linux desktop entry and icon in `~/.local/share` |
| `--install-libretro DIR` | Copy the libretro core library and `.info` file into `DIR` |
| `--version`, `--help` | Print build version/commit or command-line help |

## Controls and orientation

wsemu is a single-player handheld emulator supporting USB/Bluetooth gamepads (hot-plugged through
`gilrs`) and the keyboard. Every binding can be customized from the menu's **Controls** page and is
saved to `controls.txt`.

### Emulator hotkeys

| Key / Input | Action |
|---|---|
| `F1`, `Escape`, or gamepad Guide button | Open or close the menu (pauses the game) |
| `F2` / `F4` | Save / load state in the current slot |
| `F6` / `F7` | Previous / next savestate slot (`0` to `9`) |
| `Tab` (hold) | Fast forward |
| `F11`, `Alt+Enter`, or double-click | Toggle fullscreen |
| `F12` | Save a JPEG screenshot |

**Reset game** in the menu restarts the console with the current **Console Model** setting while
preserving cartridge save memory (SRAM or EEPROM).

### Horizontal and vertical (90 deg CCW) button mapping

The WonderSwan has 11 physical buttons (`X1..X4`, `Y1..Y4`, `A`, `B`, `Start`) designed for both
horizontal (`224x144`) and 90-degree counter-clockwise vertical (`144x224`) play. When
**Auto-Rotate Controls** is on (default), switching into vertical orientation automatically rotates
the gamepad mapping so directions sit on the left-hand `Y` cluster and face buttons sit on the
right-hand `X` cluster:

| Gamepad (by position) | Horizontal mapping | Vertical (90 deg CCW) mapping |
|---|---|---|
| D-pad Up / Right / Down / Left | `X1` / `X2` / `X3` / `X4` | `Y2` / `Y3` / `Y4` / `Y1` |
| North / East / South / West | `Y1` / `A` / `B` / `Y3` | `X2` / `X3` / `X4` / `X1` |
| `R1` / `L1` | `Y2` / `Y4` | `A` / `B` |
| Start | `Start` | `Start` |

When **Orientation** is set to `Auto`, orientation follows the hardware `LCD_ICON` register (`0x15`
bits 1 and 2) whenever a game explicitly lights either the vertical or horizontal icon, and falls
back to the cartridge footer orientation bit (`0x0C` bit 0) otherwise.

## Settings

Press `F1`, `Escape`, or the gamepad Guide button in standalone mode to open the shared
`forge-app` mini-frontend pause menu. It supports gamepad, keyboard, mouse, and touch navigation
across 16 languages (matching the OS locale automatically), with DPI-aware landscape and portrait
layouts, ten savestate slot cards with thumbnails, and categorized display, audio, core, controls,
and touch settings.

The menu contains shared `forge-app` settings (Fullscreen, Aspect, Integer Scale, VSync, Show FPS,
Volume) plus the WonderSwan settings below (defined in `apps/wsemu/src/lib.rs`). Because the
WonderSwan is a handheld, **Aspect** defaults to the screen's native shape (`224:144` horizontal or
`144:224` vertical, plus 8 pixels of height when **LCD Status Icons** is enabled).

### Hardware and system settings

| Setting | Values (default first unless noted) | Applies |
|---|---|---|
| Orientation | Auto, Horizontal, Vertical (90° CCW) | Immediately |
| Auto-Rotate Controls | On (default), Off | Immediately |
| Console Model | Auto, WonderSwan (Mono), WonderSwan Color, SwanCrystal | On reset |
| Audio Output | Headphones (Stereo), Speaker (Mono) | Immediately |
| System Language | English, Japanese | Immediately |

Switching **Audio Output** between `Headphones (Stereo)` and `Speaker (Mono)` updates hardware port
`0x91` bit 7 (headphones-connected status) live and downmixes stereo to mono in Speaker mode.

### Default-built extras

These optional extras are built into the standard app and core (`apps/wsemu/Cargo.toml`) and do no
extra work when set to `Off` / `Greyscale`:

| Setting | Values (default first) | Applies |
|---|---|---|
| LCD Color Correction | Off, WonderSwan Color, SwanCrystal (`forge-extra-lcd`) | Immediately |
| Frame Blending | Off, Simple (50:50), Smart, LCD Ghosting (`forge-extra-lcd`) | Immediately |
| Monochrome Palette | Greyscale, WonderSwan, WonderSwan Color, SwanCrystal, GB DMG, GB Pocket, Virtual Boy (applied only in monochrome mode) | Immediately |
| LCD Status Icons | Off, On (draws an 8 px hardware status strip below the screen for `0x15` Sleep, Vertical, Horizontal, Aux1..3, and Headphones) | Immediately |
| Audio Low-Pass Filter | Off, On (1-pole low-pass smoothing filter on 48 kHz output) | Immediately |

## Data directory, saves, and savestates

Default location: `$XDG_DATA_HOME/wsemu` (or `~/.local/share/wsemu`) on Linux, standard app data
paths on macOS/Windows, and app-private storage on Android/iOS.

| Path | Contents |
|---|---|
| `settings.txt`, `controls.txt` | Saved menu settings and controller bindings (`name = value`) |
| `saves/<game id>.sav` | Cartridge save memory (8 to 512 KiB SRAM, or 1/8/16 Kbit cartridge EEPROM) |
| `screenshots/` | Screenshots captured with `F12` |
| `states/<game id>/` | Ten savestate slots (`slotN.state` and `slotN.bmp` thumbnails) |

See [Savestates](savestates.md) for the exact savestate format and compatibility guarantees.

## Platform notes and the emuforge ecosystem

- **Linux (x86-64 and arm64, glibc and musl):** Published as `.AppImage` and `.tar.gz` archives
  plus standalone libretro/C core zips. Wayland, X11, and audio backends are loaded at run time.
- **macOS (universal arm64 + x86-64):** Unpack `wsemu.app` from the `.zip`. Pre-releases are
  ad-hoc signed; allow the app once in System Settings > Privacy & Security or remove the
  quarantine attribute (`xattr -dr com.apple.quarantine /Applications/wsemu.app`).
- **Windows (x86-64):** Portable `.zip` with static MSVC CRT (`wsemu.exe` and `wsemu_libretro.dll`).
- **Android (arm64):** Install the `.apk`. Picked files are opened through Android's document
  provider.
- **iOS (arm64):** Published as an unsigned/ad-hoc `.ipa` for sideloading and an iOS core
  framework archive (`-arm64-ios-core.zip`).
- **WebAssembly (`wasm32`) and [wasmemu](https://emuforge.org/web/):** Zero-import `wsemu.wasm`
  module paired with `forge`'s shared `emuforge-worker.mjs` runtime and `wasmemu-ui.wasm`
  in-game overlay, capable of loading `.ws`, `.wsc`, and `.zip` files directly in a browser.
  Published automatically to the `stable` and `nightly` channels at `wasmemu.emuforge.org` for
  embedding with `<emuforge-player>` or bundling with `wasmemu-pack`.
- **[emuforge frontend](https://emuforge.org/frontend/):** Multi-system desktop and mobile app
  that downloads wsemu's SHA-256-verified `forge-c` core on demand and shares cartridge saves and
  savestates with standalone builds.
- **[emuserver](https://emuforge.org/server/):** Self-hosted library server that plays your games
  in any browser via WebAssembly or streams them from the server, pairs with the emuforge app for
  native playback, and syncs saves and savestates across devices.
- **Libretro and `forge-c` front ends:** `apps/wsemu-libretro` dual-exports both the libretro API
  (`retro_*`) and the emuforge C API (`emuforge_*` with embedded icon, controller layout/SVG,
  and footer-based game identification). Use the platform `-libretro.zip` archive or run
  `wsemu --install-libretro DIR`.
