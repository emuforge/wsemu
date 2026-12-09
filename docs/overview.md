# Bandai WonderSwan and WonderSwan Color games

wsemu runs Bandai WonderSwan and WonderSwan Color cartridges straight from `.ws`,
`.wsc`, or `.zip` files with no external boot ROM required. [Status](status.md)
says what works today.

## Where it comes from

wsemu is our own implementation in Rust under MPL-2.0, written from public
Bandai WonderSwan hardware documentation and tests (not a port of another
emulator). [How it was made](how-it-was-made.md) and
[the credits](../ATTRIBUTION.md) list every source used.

## What we added

- **Built-in boot ROM replacement:** initializes the ASWAN/SPHINX hardware state
  and internal EEPROM defaults so cartridges start without an external boot ROM.
- **Dual-orientation display and controls:** supports both horizontal and
  90°-rotated vertical WonderSwan play from cartridge orientation metadata, with
  live manual override in the menu.
- **Standard emuforge modes:** built from the start around emuforge's stepped
  core architecture, versioned savestates, standalone app, libretro, WebAssembly,
  compatibility lab, and headless developer CLI.
