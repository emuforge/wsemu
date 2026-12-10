# Development

You need the Rust toolchain named in `rust-toolchain.toml`.

```
cargo build --release
cargo test --workspace
tools/check.sh          # everything CI runs; run before every push
tools/check.sh clippy   # one part only: format, clippy, tests, licenses, or markdown
```

`tools/check.sh` also requires `cargo-deny` and `forge-docs`:

```
cargo install --locked cargo-deny
cargo install --locked --git https://github.com/emuforge/forge forge-docs
```

## Playing

Run the standalone app with a `.ws`, `.wsc`, or `.zip` cartridge:

```
cargo run --release -p wsemu -- /path/to/game.wsc
```

Default controls map `X1–X4` to the D-pad (`up/right/down/left`), `A`/`B`/`Start`
to `east`/`south`/`start`, and `Y1–Y4` to `north`/`r1`/`west`/`l1`. In vertical
mode (90° CCW), the D-pad rotates onto the left-hand `Y` cluster (`Y2/Y3/Y4/Y1`),
the four face buttons map by position onto the right-hand `X` cluster
(`north=X2`, `east=X3`, `south=X4`, `west=X1`), and `A`/`B` move to `r1`/`l1`. All controls can be remapped in the
overlay menu (`F1` / `Escape` / `guide`). Settings in the menu select
**Orientation** (`Auto`, `Horizontal`, `Vertical (90° CCW)`) and **Console Model**
(`Auto`, `WonderSwan (Mono)`, `WonderSwan Color`, applied at reset).

Build the libretro and WebAssembly cores:

```
cargo build --release -p wsemu-libretro
cargo build --release -p wsemu-wasm --target wasm32-unknown-unknown
```

## Without a window (`wsemu-dev`)

`wsemu-dev` runs cartridges headlessly for testing, timing (see [Performance](performance.md)), and debugging:

```
cargo run --release -p wsemu-dev -- run    /path/to/game.wsc 180   # run + per-frame pic/snd/ram hashes
cargo run --release -p wsemu-dev -- core   /path/to/game.wsc 180   # pure core timing (no per-frame hashing)
cargo run --release -p wsemu-dev -- verify /path/to/game.wsc 180
cargo run --release -p wsemu-dev -- reload /path/to/game.wsc 180
cargo run --release -p wsemu-dev -- shot   /path/to/game.wsc 180 shot.ppm
cargo run --release -p wsemu-dev -- diag   /path/to/game.wsc 180
cargo run --release -p wsemu-dev -- trace  /path/to/game.wsc 80
cargo run --release -p wsemu-dev -- state-diag /path/to/game.wsc /path/to/slot0.state [out.ppm]
cargo run --release -p wsemu-dev -- wav    /path/to/game.wsc 180 out.wav
```

## The lab (`wsemu-lab`)

`wsemu-lab` wraps `forge-sweep` for unattended library runs. Each title is
identified by the lowercase SHA-1 digest of its raw `.ws` / `.wsc` ROM image:

```
cargo run --release -p wsemu-lab -- identify /path/to/game.wsc
cargo run --release -p wsemu-lab -- steady   /path/to/game.wsc
cargo run --release -p wsemu-lab -- sweep    /path/to/roms
cargo run --release -p wsemu-lab -- summary
```

## This documentation

The site at `emuforge.org/emulators/wsemu/docs/` builds directly from `docs/`.
`forge-docs check .` (run by `tools/check.sh markdown`) validates every page,
heading, and link.
