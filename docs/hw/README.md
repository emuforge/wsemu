# The hardware

Hardware documentation for `wsemu`, explaining each subsystem of the Bandai
WonderSwan (ASWAN) and WonderSwan Color / SwanCrystal (SPHINX / SPHINX2), where
its facts come from, and what is simplified or not yet emulated:

- [NEC V30MZ CPU](cpu.md): 16-bit 80186-compatible CPU, registers, flags,
  interrupt shadow, and cycle timing.
- [Memory, cartridges, EEPROM, and RTC](memory-and-cartridges.md): 20-bit
  address map, cartridge footer, Bandai 2001/2003 banking, Microwire 93LCx6
  EEPROM, Seiko S-3511A RTC, and keypad multiplexing.
- [Display controller (PPU)](display.md): 224×144 LCD, mono 8-shade and WSC
  4,096-colour 2bpp/4bpp planar and packed modes, Screen 1/2, windows, sprites,
  and orientation.
- [Audio engine (APU)](audio.md): 4 wavetable channels, Channel 2 PCM voice,
  Channel 3 sweep, Channel 4 15-bit LFSR noise, Sound DMA, and HyperVoice.
- [Built-in boot ROM replacement](boot.md): post-boot hand-off state and
  internal EEPROM defaults with no external Bandai boot ROM required.
