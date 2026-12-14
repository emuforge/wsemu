# Audio Engine (APU, Sound DMA, and HyperVoice)

The Bandai WonderSwan audio engine runs off the **3.072 MHz** master clock and produces interleaved
**48 kHz** 16-bit stereo PCM (exact `3,072,000 / 48,000 = 64` master cycles per stereo sample pair,
box-averaged across each 64-cycle window). `wsemu` implements the APU, WSC Sound DMA, and WSC
HyperVoice in `crates/wsemu-core/src/audio.rs`.

## Audio, Sound DMA, and HyperVoice register map

### Sound DMA (`0x4A..=0x52`, WSC / SwanCrystal only)

| Port | Purpose |
|---|---|
| `0x4A..=0x4C` | 20-bit Sound DMA source address (writes also update `sdma_src_reload` for loop mode) |
| `0x4E..=0x50` | 20-bit Sound DMA byte count (writes also update `sdma_len_reload` for loop mode) |
| `0x52` | Control: bits `0..=1` rate (`00` = 4 kHz / 768 cyc, `01` = 6 kHz / 512 cyc, `10` = 12 kHz / 256 cyc, `11` = 24 kHz / 128 cyc), bit 2 hold (outputs 0 without advancing), bit 3 loop (reloads source/length at 0), bit 4 target (`0` Channel 2 PCM `0x89`, `1` HyperVoice `0x69`), bit 6 direction (`0` increment, `1` decrement), bit 7 enable |

### HyperVoice (`0x69..=0x6B`, WSC / SwanCrystal only)

| Port | Purpose |
|---|---|
| `0x69` | Direct 8-bit HyperVoice sample input (also written by Sound DMA when `0x52` bit 4 = `1`) |
| `0x6A` | HyperVoice control: bits `0..=1` right shift (`0..=3`), bits `2..=3` sample format (`0` unsigned, `1` offset/negated, `2`/`3` signed 8-bit), bit 7 enable |
| `0x6B` | HyperVoice routing mode (bits `5..=6`: `0` alternating stereo L/R, `1` left only, `2` right only, `3` mono both channels); writing resets the stereo L/R toggle |

### Core 4-channel APU (`0x80..=0x94`)

| Port | Purpose |
|---|---|
| `0x80..=0x87` | 11-bit period values for Channels 1..=4 (2 bytes each, low then high masked to `0x07`) |
| `0x88..=0x8B` | Stereo volume for Channels 1..=4 (high nibble = left `0..=15`, low nibble = right `0..=15`; `0x89` doubles as Channel 2 direct 8-bit PCM sample in voice mode) |
| `0x8C` | Channel 3 sweep signed frequency delta (`i8`) |
| `0x8D` | Channel 3 sweep period (`0..=31`, ticks every `8,192 * (val + 1)` master cycles) |
| `0x8E` | Channel 4 noise control: bits `0..=2` tap index (`0..=7`), bit 3 LFSR reset (clears `lfsr = 0` and self-clears), bit 4 noise enable |
| `0x8F` | Wavetable base address in internal RAM (`val << 6`, 64-byte aligned window covering 4 x 16 bytes) |
| `0x90` | Channel enable and modes: bits `0..=3` Ch1..Ch4 enable, bit 5 Ch2 PCM voice mode, bit 6 Ch3 sweep enable, bit 7 Ch4 noise mode |
| `0x91` | Output control: bit 0 speaker enable, bits `1..=2` speaker shift, bit 3 headphones enable, bit 7 read-only headphones-connected status (driven by `Audio::headphones_connected`) |
| `0x92..=0x93` | Read-only 15-bit Channel 4 noise LFSR value |
| `0x94` | Channel 2 PCM voice volume: bits `2..=3` left scaling, bits `0..=1` right scaling (`00` = 0%, `01` = 100%, `10` = 50%, `11` = 25%) |

## Synthesis channels

- **Channels 1 to 4 (wavetable):** Each channel plays a 32-sample, 4-bit unsigned waveform stored
  packed (2 samples per byte, low nibble first) in internal RAM at `(wave_base << 6) + ch * 16`.
  Each channel's period is `max(2048 - (freq[ch] & 0x07FF), 1)` master cycles per step, advancing
  its 5-bit sample index `ch_pos[ch]` modulo 32.
- **Channel 2 PCM voice (`0x90` bit 5):** Stops clocking Channel 2's wavetable and outputs `vol[1]`
  (`0x89`) directly as an 8-bit unsigned PCM sample scaled independently for left and right by
  `0x94`.
- **Channel 3 hardware sweep (`0x90` bit 6 + bit 2):** Every `8,192 * (sweep_time + 1)` master
  cycles, adds signed `sweep_step` (`0x8C`) to `freq[2]` wrapped to 11 bits (`& 0x07FF`).
- **Channel 4 15-bit LFSR noise (`0x90` bit 7):** Clocks a 15-bit LFSR at Channel 4's step rate
  using feedback `1 ^ ((lfsr >> 7) & 1) ^ ((lfsr >> tap) & 1)` where `tap` comes from `0x8E` bits
  `0..=2` via the 8-entry table `[14, 10, 13, 4, 8, 6, 9, 11]`. Output bit 0 selects full
  amplitude (`15`) or `0`.

## Step-by-step: Sound DMA to HyperVoice and 48 kHz mixing

1. Software writes a 20-bit ROM or RAM address to `0x4A..=0x4C`, byte length to `0x4E..=0x50`,
   configures HyperVoice format/shift in `0x6A` (with bit 7 enabled) and stereo routing in `0x6B`,
   then writes `0x52` with bit 7 (enable), bit 4 (HyperVoice target), and a rate code (for example
   `0x02` for 12 kHz = 256 cycles/byte).
2. As the CPU runs, `Hardware::tick` checks `audio.cycles_to_next_event()`. Whenever `sdma_timer`
   reaches `0`, `Audio::step_channels` reloads `sdma_timer` from `SDMA_PERIODS[rate]`, fetches one
   byte via `read_dma(sdma_src)` across the 20-bit bus (or `0` in hold mode), and calls
   `push_hyper_byte(byte)` (or writes `vol[1]` when bit 4 is `0`).
3. `push_hyper_byte` decodes unsigned/offset/signed 8-bit PCM into a 16-bit value, applies the
   right shift from `0x6A` bits `0..=1`, and routes it into `hyper_left` and/or `hyper_right`
   according to `0x6B` bits `5..=6` (toggling `hyper_toggle` on alternating stereo mode).
4. `sdma_src` increments (or decrements if bit 6 is set) modulo 1 MiB and `sdma_len` decrements;
   upon reaching `0`, Sound DMA either reloads `sdma_src_reload`/`sdma_len_reload` (if loop bit 3
   is set) or clears `sdma_ctrl` bit 7.
5. For every chunk of master cycles within the current 64-cycle sample window, `tick_active`
   accumulates `cached_mix * chunk` into `mix_l` and `mix_r`. When `sample_accum` reaches `64`,
   it divides by `64`, clamps to `i16`, appends `[out_l, out_r]` to `samples`, and resets the
   window accumulators.

## Sources and known simplifications

- **Sources:** WSdev Wiki (`ws.nesdev.org`, "Audio", "Sound DMA", "Hyper Voice").
- **Known simplifications:**
  - The core downsamples via exact 64-cycle box-averaging directly to 48 kHz stereo without
    modeling physical speaker or headphone analog filter circuits. An optional 1-pole low-pass
    filter extra (`Audio Low-Pass Filter`) and mono speaker downmix (`Audio Output`) live in
    `apps/wsemu`.
  - Channel mixing uses direct linear summation with fixed headroom; exact internal DAC saturation
    curves on ASWAN vs SPHINX hardware have not been measured on a physical unit.
