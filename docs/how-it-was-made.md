# How it was made

wsemu is our own implementation in Rust under MPL-2.0, written from public
Bandai WonderSwan hardware documentation and tests rather than ported from
another emulator. See [ATTRIBUTION.md](../ATTRIBUTION.md) and
[from scratch](https://github.com/emuforge/harness/blob/main/guides/from-scratch.md)
for the source rules and credits.

## Decisions and work

| Decision or task | Who |
|---|---|
| Scope (WonderSwan and WonderSwan Color; no Pocket Challenge V2) | Owner |
| Implementation approach (from scratch) and license (MPL-2.0) | Owner |
| Logo choice (Pearl Blue handheld with `ws` icon) | Owner |
| Hardware survey, implementation, documentation, and verification | Agents, reviewed by owner |

## Build milestones

This page is updated as each milestone (NEC V30MZ CPU, memory/mappers/EEPROM/RTC,
PPU/APU, built-in boot ROM replacement, apps/lab/CI, and library testing) is
completed and verified.

## What this can and cannot show

No WonderSwan console with a debug interface or flash cart is available on the
development machine, so hardware verification rests on public documentation
(`ws.nesdev.org`), public CPU and hardware test suites, and running retail
WonderSwan and WonderSwan Color cartridge dumps.
