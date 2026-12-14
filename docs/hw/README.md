# The hardware

Hardware reference pages for `wsemu`, covering the Bandai WonderSwan (**ASWAN**), WonderSwan Color
(**SPHINX**), and SwanCrystal (**SPHINX2**) SoCs. Each page documents what the real hardware does,
what `wsemu`'s code implements, its public sources, and what is simplified or not yet emulated.
[Architecture](../architecture.md) explains how these subsystems run and communicate together.

## Console revisions

| Feature | WonderSwan (ASWAN) | WonderSwan Color (SPHINX) | SwanCrystal (SPHINX2) |
|---|---|---|---|
| CPU | NEC V30MZ @ 3.072 MHz | NEC V30MZ @ 3.072 MHz | NEC V30MZ @ 3.072 MHz |
| Internal RAM | 16 KiB (`0x0000..=0x3FFF`) | 64 KiB (16 KiB in mono mode, 64 KiB in color mode) | 64 KiB (same as SPHINX) |
| Display | 224x144 reflective FSTN LCD, 8 monochrome shades | 224x144 reflective FSTN LCD, 4,096 colors (2bpp/4bpp planar & packed) | 224x144 active-matrix TFT LCD, 4,096 colors |
| Internal EEPROM | 1 Kbit (128 B, 93LC46) | 16 Kbit (2,048 B, 93LC86) | 16 Kbit (2,048 B, 93LC86) |
| DMA & extra audio | None | General DMA (`0x40..=0x48`), Sound DMA (`0x4A..=0x52`), HyperVoice (`0x69..=0x6B`) | Same as SPHINX |
| Internal boot ROM | 4 KiB (replaced by `boot.rs`) | 4 KiB (replaced by `boot.rs`) | 8 KiB (replaced by `boot.rs`) |

In `wsemu`, `Model::WonderSwanColor` and `Model::SwanCrystal` share identical digital SoC behavior;
SwanCrystal's faster TFT LCD response and color profile are offered as optional display extras in
`apps/wsemu` ([Using wsemu](../using.md#settings)). Pocket Challenge V2 (KARNAK) is out of scope.

## Subsystem pages

- **[NEC V30MZ CPU](cpu.md):** 16-bit 80186-compatible ISA, registers, `FLAGS`, interrupt delivery
  and shadows, WonderSwan `HLT` wake-up, and ROM bank-switch prefetch snapshotting.
- **[Memory, cartridges, EEPROM, and RTC](memory-and-cartridges.md):** 20-bit physical memory map,
  WSC GDMA, 16-byte cartridge footer, Bandai 2001/2003 banking, Microwire 93LCx6 internal and
  cartridge EEPROMs, deterministic Seiko S-3511A RTC, timers, interrupts, and `0xB5` keypad
  multiplexing.
- **[Display controller (PPU)](display.md):** 224x144 LCD timing, register map (`0x00..=0x3F`,
  `0x60`), all four video modes, tilemap/sprite formats, inside/outside windows, VBlank OAM latch,
  and horizontal/vertical orientation.
- **[Audio engine (APU)](audio.md):** 4 wavetable channels, Channel 2 8-bit PCM voice, Channel 3
  frequency sweep, Channel 4 15-bit LFSR noise, WSC Sound DMA, HyperVoice, and 48 kHz stereo
  downsampling.
- **[Built-in boot ROM replacement](boot.md):** documented post-boot hand-off state, internal
  Microwire EEPROM layout, and reset-to-cartridge startup walkthrough.
