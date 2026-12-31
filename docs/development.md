# Development

You need the Rust toolchain named in `rust-toolchain.toml`.

```sh
cargo build --release
cargo test --workspace
tools/check.sh          # everything CI runs; run before every push
tools/check.sh clippy   # one part only: format, clippy, tests, bins, licenses, or markdown
```

`tools/check.sh` also requires `cargo-deny` and `forge-docs`:

```sh
cargo install --locked cargo-deny
cargo install --locked --git https://github.com/emuforge/forge forge-docs
```

Rustdoc is not published on the site; `cargo doc --workspace --no-deps --open` builds it locally.

## Playing and building cores

Run the standalone app with a `.ws`, `.wsc`, or `.zip` cartridge:

```sh
cargo run --release -p wsemu -- /path/to/game.wsc
```

See [Using wsemu](using.md) for the complete control mapping, vertical control rotation, settings,
and default-built extras.

**Libretro and `forge-c` core (`apps/wsemu-libretro`):** dual-exports both the libretro API
(`retro_*`) via `forge-libretro` and the emuforge C API (`emuforge_*`) via `forge-c`, with
embedded icon, controller layout/SVG assets, and cartridge footer identification:

```sh
cargo build --release -p wsemu -p wsemu-libretro
target/release/wsemu --install-libretro DIR
```

**WebAssembly core (`apps/wsemu-wasm`):** builds a zero-import `wasm32-unknown-unknown` core:

```sh
cargo build --release -p wsemu-wasm --target wasm32-unknown-unknown
```

For full multi-platform release packaging (Linux x86-64/arm64 glibc and musl, universal macOS,
iOS arm64, Windows x86-64, Android arm64, and WebAssembly), see [Releasing](releasing.md).

## Without a window (`wsemu-dev`)

`wsemu-dev` runs cartridges headlessly for testing, timing ([Performance](performance.md)), and
debugging. It only reads game files:

```sh
cargo run --release -p wsemu-dev -- run        /path/to/game.wsc 180
cargo run --release -p wsemu-dev -- core       /path/to/game.wsc 180
cargo run --release -p wsemu-dev -- verify     /path/to/game.wsc 180
cargo run --release -p wsemu-dev -- reload     /path/to/game.wsc 180
cargo run --release -p wsemu-dev -- shot       /path/to/game.wsc 180 shot.ppm
cargo run --release -p wsemu-dev -- diag       /path/to/game.wsc 180
cargo run --release -p wsemu-dev -- trace      /path/to/game.wsc 80
cargo run --release -p wsemu-dev -- state-diag /path/to/game.wsc /path/to/slot0.state [out.ppm]
cargo run --release -p wsemu-dev -- wav        /path/to/game.wsc 180 out.wav
```

| Subcommand | What it does |
|---|---|
| `run` | Runs `N` frames with scripted `Start` / `A` inputs and prints timing (`us`), cumulative framebuffer (`pic`), audio (`snd`), and final RAM (`ram`) FNV-1a hashes |
| `core` | Times `WonderSwan::run_frame` alone with no per-frame hashing overhead |
| `verify` | Runs the same cartridge twice from power-on and asserts identical output hashes |
| `reload` | Saves a savestate mid-run, loads it into a separate console, and verifies bit-exact future frames |
| `shot` | Renders `N` frames and writes the final frame as a `P6` `.ppm` image |
| `diag` | Prints detailed CPU, PPU, APU, timer, IRQ, and mapper diagnostic state after `N` frames |
| `trace` | Traces execution and hardware state changes over `N` frames |
| `state-diag` | Loads a `.state` file into a cartridge, prints full diagnostic state, and optionally dumps a `.ppm` |
| `wav` | Captures 48 kHz 16-bit stereo PCM audio across `N` frames into a `.wav` file |

## The lab (`wsemu-lab`)

`wsemu-lab` wraps `forge-sweep` for unattended library runs and interactive playtesting sessions.
Each title is identified by the lowercase SHA-1 digest of its raw `.ws` / `.wsc` ROM image:

```sh
cargo run --release -p wsemu-lab -- identify /path/to/game.wsc
cargo run --release -p wsemu-lab -- steady   /path/to/game.wsc
cargo run --release -p wsemu-lab -- sweep    /path/to/roms
cargo run --release -p wsemu-lab -- summary
```

`tools/choose-games.py` builds `apps/wsemu-lab/games.tsv` from `identify` output.

## This documentation

The site at `emuforge.org/emulators/wsemu/docs/` builds directly from `docs/`.
`forge-docs check .` (run by `tools/check.sh markdown`) validates every page, heading, and link.
Release notes live in [Releases](releases.md) and are updated on `main` before tagging a stable
release ([Releasing](releasing.md)).
