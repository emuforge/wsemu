# wsemu: rules for agents and humans

wsemu is a Bandai WonderSwan and WonderSwan Color emulator in Rust, written from
public hardware documentation and tests as part of
[emuforge](https://emuforge.org). Start from the
[harness](https://github.com/emuforge/harness): it has
[the ten commandments](https://github.com/emuforge/harness/blob/main/guides/commandments.md)
that every core keeps, the
[spec](https://github.com/emuforge/harness/blob/main/guides/spec.md) every
emulator meets, the
[rules](https://github.com/emuforge/harness/blob/main/guides/rules.md), how an
emulator is written
[from scratch](https://github.com/emuforge/harness/blob/main/guides/from-scratch.md),
and how
[cores and front ends](https://github.com/emuforge/harness/blob/main/guides/frontends.md)
work together. They all hold here. MUST, SHOULD and MAY are used as in RFC 2119.

- **From-scratch source rules (MUST):** Never read or copy the source code of
  any WonderSwan emulator (including ares, Mesen2, MesenCE, Mednafen, Beetle
  Cygne, Cygne, Oswan, or BizHawk's WonderSwan core), nor any HDL/FPGA core, nor
  leaked documents, nor Bandai's internal boot ROMs or disassemblies of them.
  Every rule rests on public hardware documentation (`ws.nesdev.org`, NEC V30MZ
  and Intel 80186 reference manuals, Microchip 93LCxx and Seiko S-3511 data
  sheets), public test suites, and what games do from outside. Pass these limits
  to every subagent.
- **Scope:** Bandai WonderSwan (ASWAN), WonderSwan Color (SPHINX), and
  SwanCrystal (SPHINX2) - `.ws` and `.wsc` cartridges. Pocket Challenge V2 is
  explicitly out of scope.
- Keep `docs/` in sync with the code in the same piece of work (`docs/overview.md`, `docs/using.md`,
  `docs/status.md`, `docs/features.md`, `docs/development.md`, `docs/releasing.md`,
  `docs/releases.md`, `docs/architecture.md`, `docs/savestates.md`, `docs/performance.md`,
  `docs/how-it-was-made.md`, and `docs/hw/*.md`), along with `ROADMAP.md`. Always update
  `docs/releases.md` on `main` before tagging a stable release. Never put per-game compatibility
  counts or test outcomes in `docs/`, never use raw HTML or em dashes (U+2014), and verify with
  `forge-docs check .`.
- `ATTRIBUTION.md` credits every public document and test suite this rests on.

## Code

- Every crate has `#![forbid(unsafe_code)]` (except crates that require FFI or
  Android entry points, named here: `apps/wsemu`, `apps/wsemu-libretro`, and
  `apps/wsemu-wasm`, using forge's standard wrapping).
- `crates/wsemu-core` is a pure library core with no front-end, window, audio
  device, gamepad, clock, random, filesystem, or thread dependencies. Several
  cores can run at once, and games can be unloaded and reloaded cleanly.
- One binary for each platform (`standalone`, `--core`, C API, libretro, plus
  WebAssembly) using `forge`'s standard wrapping (`forge-app`, `forge-libretro`,
  `forge-wasm`).
- Savestates use `forge-state` with versioned sections and backward-compatible
  readers. Every section layout has a test.
- Emulate the hardware. Never recognise a game to treat it specially.
- **Built-in boot ROM replacement:** No external Bandai boot ROM is ever needed,
  shipped, or used in tests. Our own replacement initializes hardware hand-off
  state from public documentation (`ws.nesdev.org`).
- No guessed behavior without saying so: every hardware rule comments its public
  source, and any guess is marked as a guess in code and in `docs/status.md`.
- `//!` on every module and `///` on every public item.

## Tests

- Named as a sentence that must be true. Every fix comes with a test that fails
  without it. No test is weakened to make a check pass.
- Tests that need a person's own game pass with a printed note when the game is
  not present.

## Working

- Commit each milestone as it is built (scaffold/license/logo, CPU, bus/mappers,
  video/audio, boot replacement/savestates, apps/lab/packages/CI, playtest fixes
  and optimization passes) once its tests pass. Never squash these milestones.
- `tools/check.sh` (format, clippy, tests, bins, licenses, markdown) MUST pass
  before every push. Say which checks ran and which did not.
- No AI attribution lines in commits. No comparison with other emulator projects.
