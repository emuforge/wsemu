# Audio Engine (APU, Sound DMA, and HyperVoice)

The WonderSwan audio engine runs off the 3.072 MHz master clock and outputs
interleaved 48 kHz stereo PCM (64 master cycles per stereo output sample).

## Channels (`0x80..=0x94`)

- **Channels 1–4:** Each plays a 32 × 4-bit wavetable from internal RAM at
  `(0x8F << 6) + ch * 16`, stepping every `2048 - freq` master cycles (`0x80..=0x87`)
  with independent 4-bit left and right volumes (`0x88..=0x8B`).
- **Channel 2 voice mode (`0x90` bit 5):** Outputs `0x89` directly as an 8-bit
  unsigned PCM sample scaled by `0x94` (left/right 0%, 100%, 50%, 25%).
- **Channel 3 sweep (`0x90` bit 6):** Adds signed `0x8C` to Channel 3's 11-bit
  frequency every `8192 * (0x8D + 1)` cycles.
- **Channel 4 noise (`0x90` bit 7):** Uses a 15-bit LFSR (`0x8E` selects one of
  8 feedback taps, reset, and enable) clocked at Channel 4's sample rate.

## WonderSwan Color Sound DMA (`0x4A..=0x52`) and HyperVoice (`0x69..=0x6B`)

- **Sound DMA:** Streams bytes from a 20-bit source address at 4, 6, 12, or
  24 kHz (`0x52` bits `0..=1`) into either Channel 2 PCM (`0x89`) or HyperVoice
  (`0x69`), with optional hold, loop, and reverse-direction modes.
- **HyperVoice:** Streams signed or unsigned 8-bit PCM into stereo left/right
  output latches with programmable shift scaling (`0x6A..=0x6B`).

## Sources and known simplifications

- **Sources:** WSdev Wiki (`ws.nesdev.org`), "Audio", "Sound DMA", "Hyper Voice".
- **Known simplifications:** Output mixes using box-averaged 64-cycle
  downsampling directly to 48 kHz without modeling speaker vs. headphone analog
  filtering.
