//! Bandai WonderSwan and WonderSwan Color audio engine (APU + HyperVoice + Sound DMA).
//!
//! Emulates the 4 wavetable channels (`0x80..=0x95`), Channel 2 direct 8-bit
//! PCM voice mode (`0x94`), Channel 3 hardware frequency sweep (`0x8C..=0x8D`),
//! Channel 4 15-bit LFSR noise generator (`0x8E`), WonderSwan Color Sound DMA
//! (`0x4A..=0x52`), and WonderSwan Color HyperVoice (`0x64..=0x6B`), downsampled
//! cleanly to 48 kHz interleaved stereo `i16` PCM.
//!
//! Uses exact event-bounded lazy catch-up and cached stereo mixing: while no
//! oscillator, Sound DMA, sweep, sample boundary, audio register write, or
//! active wavetable RAM write occurs, `current_mix` is constant and cycles
//! accumulate with O(1) integer addition.
//!
//! Source: WSdev Wiki (<https://ws.nesdev.org/>), "Audio", "Sound DMA", "Hyper Voice".

/// Output audio sample rate in Hz.
pub const SAMPLE_RATE: u32 = 48_000;
/// Master CPU / audio clock rate in Hz (3.072 MHz).
pub const MASTER_CLOCK: u32 = 3_072_000;
/// Exact master cycles per 48 kHz stereo output sample (`3_072_000 / 48_000 = 64`).
const CYCLES_PER_SAMPLE: u32 = MASTER_CLOCK / SAMPLE_RATE;

/// 15-bit LFSR secondary feedback tap bit per `0x8E` bits `0..=2`.
const NOISE_TAPS: [u8; 8] = [14, 10, 13, 4, 8, 6, 9, 11];

/// Sound DMA transfer period in master cycles for `0x52` rate bits `0..=1`:
/// 4000 Hz, 6000 Hz, 12000 Hz, 24000 Hz.
const SDMA_PERIODS: [u32; 4] = [768, 512, 256, 128];

/// State of the WonderSwan audio subsystem.
#[derive(Clone, Debug)]
pub struct Audio {
    /// `0x80..=0x87`: 11-bit period values for channels 1..=4.
    pub freq: [u16; 4],
    /// `0x88..=0x8B`: Stereo volume registers (high nibble = left, low nibble = right;
    /// `vol[1]` doubles as Channel 2 direct PCM sample in voice mode).
    pub vol: [u8; 4],
    /// `0x8C`: Channel 3 sweep signed frequency delta.
    pub sweep_step: i8,
    /// `0x8D`: Channel 3 sweep period (`0..=31`, ticks every `8192 * (val + 1)` cycles).
    pub sweep_time: u8,
    /// `0x8E`: Channel 4 noise control (bits `0..=2` tap, bit 3 reset, bit 4 enable).
    pub noise_ctrl: u8,
    /// `0x8F`: Wavetable base address in internal RAM (`val << 6`).
    pub wave_base: u8,
    /// `0x90`: Channel enable & mode control (bits `0..=3` ch1..4 on,
    /// bit 5 = ch2 voice, bit 6 = ch3 sweep, bit 7 = ch4 noise).
    pub ctrl: u8,
    /// `0x91`: Output control (bit 0 = speaker, bits `1..=2` = speaker shift,
    /// bit 3 = headphones, bit 7 = headphones connected).
    pub output_ctrl: u8,
    /// `0x94`: Channel 2 PCM voice volume (bits `0..=1` right, bits `2..=3` left).
    pub voice_vol: u8,
    /// `0x64..=0x69`: HyperVoice left/right output latches.
    pub hyper_left: i16,
    /// HyperVoice right channel latch.
    pub hyper_right: i16,
    /// `0x6A`: HyperVoice control (`bit 7` = enable, bits `0..=1` = shift,
    /// bits `2..=3` = mode, bits `5..=6` = scaling).
    pub hyper_ctrl: u8,
    /// `0x6B`: HyperVoice channel mode / stereo control.
    pub hyper_mode: u8,
    /// Pending HyperVoice stereo half-sample toggle for 8-bit SDMA streaming.
    pub hyper_toggle: bool,

    // Sound DMA registers (`0x4A..=0x52`)
    /// Current 20-bit Sound DMA source address.
    pub sdma_src: u32,
    /// Reload 20-bit Sound DMA source address (for loop mode).
    pub sdma_src_reload: u32,
    /// Remaining 20-bit Sound DMA transfer length.
    pub sdma_len: u32,
    /// Reload 20-bit Sound DMA transfer length (for loop mode).
    pub sdma_len_reload: u32,
    /// `0x52`: Sound DMA control register.
    pub sdma_ctrl: u8,
    /// Master cycles until next Sound DMA byte transfer.
    pub sdma_timer: u32,

    // Internal oscillators & timing state
    /// Per-channel cycle countdown to next wavetable step.
    pub ch_timer: [u32; 4],
    /// Per-channel 5-bit wavetable sample index (`0..=31`).
    pub ch_pos: [u8; 4],
    /// Channel 3 sweep countdown in master cycles.
    pub sweep_timer: u32,
    /// Channel 4 15-bit LFSR shift register.
    pub lfsr: u16,
    /// Cycle accumulator for 48 kHz stereo output downsampling.
    pub sample_accum: u32,
    /// Running stereo sample sums over the current 64-cycle window.
    pub mix_l: i32,
    /// Running right-channel sum over the current 64-cycle window.
    pub mix_r: i32,
    /// Count of master cycles accumulated in `mix_l` / `mix_r`.
    pub mix_count: u32,
    /// Output stereo PCM samples generated for the current frame (`[L, R, L, R, ...]`).
    pub samples: Vec<i16>,
    /// Whether stereo headphones are plugged into the headphone adapter (`0x91` bit 7).
    pub headphones_connected: bool,

    // Derived cache (not serialized; invalidated on any state change or load_state).
    cached_mix: (i32, i32),
    mix_dirty: bool,
    /// Cached upper bound on cycles until next audio event (`1..=64`, recomputed on state change).
    next_event_cycles: u32,
}

impl Default for Audio {
    fn default() -> Self {
        Self::new()
    }
}

impl Audio {
    /// Create a fresh audio engine in power-on state.
    pub fn new() -> Self {
        Self {
            freq: [0; 4],
            vol: [0; 4],
            sweep_step: 0,
            sweep_time: 0,
            noise_ctrl: 0,
            wave_base: 0,
            ctrl: 0,
            output_ctrl: 0x89, // headphones connected + enabled + speaker enabled
            voice_vol: 0,
            hyper_left: 0,
            hyper_right: 0,
            hyper_ctrl: 0,
            hyper_mode: 0,
            hyper_toggle: false,
            sdma_src: 0,
            sdma_src_reload: 0,
            sdma_len: 0,
            sdma_len_reload: 0,
            sdma_ctrl: 0,
            sdma_timer: 0,
            ch_timer: [1; 4],
            ch_pos: [0; 4],
            sweep_timer: 8192,
            lfsr: 0,
            sample_accum: 0,
            mix_l: 0,
            mix_r: 0,
            mix_count: 0,
            samples: Vec::with_capacity(1400),
            headphones_connected: true,
            cached_mix: (0, 0),
            mix_dirty: true,
            next_event_cycles: CYCLES_PER_SAMPLE,
        }
    }

    /// Reset audio state.
    pub fn reset(&mut self) {
        let headphones_connected = self.headphones_connected;
        *self = Self::new();
        self.headphones_connected = headphones_connected;
    }

    /// Clear per-frame output buffer before running the next frame.
    pub fn clear_frame_samples(&mut self) {
        self.samples.clear();
    }

    /// Invalidate cached mix and event bound (called after wavetable RAM write or savestate load).
    #[inline]
    pub fn invalidate_cache(&mut self) {
        self.mix_dirty = true;
        self.recompute_next_event();
    }

    /// Return true if `ram_off` lies inside the active 64-byte wavetable window.
    #[inline]
    pub const fn touches_wavetable(&self, ram_off: usize, ram_mask: usize) -> bool {
        let base = (self.wave_base as usize) << 6;
        ram_off.wrapping_sub(base) & ram_mask < 64
    }

    /// True if Sound DMA is enabled and actively reading from internal RAM (`< 0x10000`).
    #[inline]
    pub const fn sdma_reads_ram(&self) -> bool {
        (self.sdma_ctrl & 0x80 != 0) && self.sdma_len > 0 && self.sdma_src < 0x1_0000
    }

    /// Number of master cycles until the earliest audio event (sample boundary,
    /// active channel oscillator step, Sound DMA byte, or Channel 3 sweep).
    /// Always `>= 1`.
    #[inline]
    pub const fn cycles_to_next_event(&self) -> u32 {
        self.next_event_cycles
    }

    /// True when every channel, Sound DMA, and HyperVoice is disabled (output is exact 0).
    #[inline]
    pub const fn is_completely_silent(&self) -> bool {
        (self.ctrl & 0x0F == 0)
            && (self.sdma_ctrl & 0x80 == 0 || self.sdma_len == 0)
            && (self.hyper_ctrl & 0x80 == 0)
    }

    #[inline]
    fn recompute_next_event(&mut self) {
        let mut bound = CYCLES_PER_SAMPLE.saturating_sub(self.sample_accum).max(1);
        if self.sdma_ctrl & 0x80 != 0 && self.sdma_len > 0 {
            bound = bound.min(self.sdma_timer.max(1));
        }
        if (self.ctrl & 0x44) == 0x44 {
            bound = bound.min(self.sweep_timer.max(1));
        }
        let ch_mask = self.ctrl & 0x0F;
        if ch_mask != 0 && (self.output_ctrl & 0x09 != 0) {
            for ch in 0..4usize {
                if ch_mask & (1 << ch) != 0
                    && !(ch == 1 && (self.ctrl & 0x20 != 0))
                    && self.vol[ch] != 0
                {
                    bound = bound.min(self.ch_timer[ch].max(1));
                }
            }
        }
        self.next_event_cycles = bound;
    }

    /// Read an APU, HyperVoice, or Sound DMA register.
    pub fn read_port(&self, port: u8) -> u8 {
        match port {
            0x4A => self.sdma_src as u8,
            0x4B => (self.sdma_src >> 8) as u8,
            0x4C => ((self.sdma_src >> 16) & 0x0F) as u8,
            0x4E => self.sdma_len as u8,
            0x4F => (self.sdma_len >> 8) as u8,
            0x50 => ((self.sdma_len >> 16) & 0x0F) as u8,
            0x52 => self.sdma_ctrl,
            0x6A => self.hyper_ctrl,
            0x6B => self.hyper_mode,
            0x80..=0x87 => {
                let ch = usize::from((port - 0x80) >> 1);
                if port & 1 == 0 { self.freq[ch] as u8 } else { (self.freq[ch] >> 8) as u8 }
            }
            0x88..=0x8B => self.vol[usize::from(port - 0x88)],
            0x8C => self.sweep_step as u8,
            0x8D => self.sweep_time,
            0x8E => self.noise_ctrl,
            0x8F => self.wave_base,
            0x90 => self.ctrl,
            0x91 => {
                if self.headphones_connected {
                    self.output_ctrl | 0x80
                } else {
                    self.output_ctrl & !0x80
                }
            }
            0x92 => self.lfsr as u8,
            0x93 => ((self.lfsr >> 8) & 0x7F) as u8,
            0x94 => self.voice_vol,
            _ => 0,
        }
    }

    /// Write an APU, HyperVoice, or Sound DMA register.
    pub fn write_port(&mut self, port: u8, val: u8, is_wsc: bool) {
        match port {
            0x4A if is_wsc => {
                self.sdma_src = (self.sdma_src & 0xF_FF00) | u32::from(val);
                self.sdma_src_reload = self.sdma_src;
            }
            0x4B if is_wsc => {
                self.sdma_src = (self.sdma_src & 0xF_00FF) | (u32::from(val) << 8);
                self.sdma_src_reload = self.sdma_src;
            }
            0x4C if is_wsc => {
                self.sdma_src = (self.sdma_src & 0x0_FFFF) | (u32::from(val & 0x0F) << 16);
                self.sdma_src_reload = self.sdma_src;
            }
            0x4E if is_wsc => {
                self.sdma_len = (self.sdma_len & 0xF_FF00) | u32::from(val);
                self.sdma_len_reload = self.sdma_len;
            }
            0x4F if is_wsc => {
                self.sdma_len = (self.sdma_len & 0xF_00FF) | (u32::from(val) << 8);
                self.sdma_len_reload = self.sdma_len;
            }
            0x50 if is_wsc => {
                self.sdma_len = (self.sdma_len & 0x0_FFFF) | (u32::from(val & 0x0F) << 16);
                self.sdma_len_reload = self.sdma_len;
            }
            0x52 if is_wsc => {
                let was_on = self.sdma_ctrl & 0x80 != 0;
                self.sdma_ctrl = val;
                if !was_on && (val & 0x80 != 0) {
                    self.sdma_timer = SDMA_PERIODS[usize::from(val & 0x03)];
                }
            }
            0x69 if is_wsc => self.push_hyper_byte(val),
            0x6A if is_wsc => self.hyper_ctrl = val,
            0x6B if is_wsc => {
                self.hyper_mode = val;
                self.hyper_toggle = false;
            }
            0x80..=0x87 => {
                let ch = usize::from((port - 0x80) >> 1);
                if port & 1 == 0 {
                    self.freq[ch] = (self.freq[ch] & 0x0700) | u16::from(val);
                } else {
                    self.freq[ch] = (self.freq[ch] & 0x00FF) | (u16::from(val & 0x07) << 8);
                }
            }
            0x88..=0x8B => self.vol[usize::from(port - 0x88)] = val,
            0x8C => self.sweep_step = val as i8,
            0x8D => {
                self.sweep_time = val & 0x1F;
                self.sweep_timer = (u32::from(self.sweep_time) + 1) * 8192;
            }
            0x8E => {
                self.noise_ctrl = val & 0x1F;
                if val & 0x08 != 0 {
                    self.lfsr = 0;
                    self.noise_ctrl &= !0x08;
                }
            }
            0x8F => self.wave_base = val,
            0x90 => self.ctrl = val,
            0x91 => self.output_ctrl = (val & 0x0F) | 0x80,
            0x94 => self.voice_vol = val & 0x0F,
            _ => return,
        }
        self.mix_dirty = true;
        self.recompute_next_event();
    }

    fn push_hyper_byte(&mut self, byte: u8) {
        let mode = (self.hyper_ctrl >> 2) & 0x03;
        let sample = match mode {
            0 => i16::from(byte) << 7,                   // unsigned 8-bit
            1 => i16::from(byte.wrapping_sub(128)) << 7, // negated/offset
            2 => i16::from(byte as i8) << 7,             // signed 8-bit
            _ => i16::from(byte as i8) << 7,
        };
        let shift = self.hyper_ctrl & 0x03;
        let scaled = sample >> shift;
        match (self.hyper_mode >> 5) & 0x03 {
            0 => {
                // Stereo alternating left/right
                if !self.hyper_toggle {
                    self.hyper_left = scaled;
                } else {
                    self.hyper_right = scaled;
                }
                self.hyper_toggle = !self.hyper_toggle;
            }
            1 => {
                self.hyper_left = scaled;
                self.hyper_right = 0;
            }
            2 => {
                self.hyper_left = 0;
                self.hyper_right = scaled;
            }
            _ => {
                self.hyper_left = scaled;
                self.hyper_right = scaled;
            }
        }
        self.mix_dirty = true;
    }

    /// Flush `pending` deferred quiet cycles followed immediately by `cycles`,
    /// recomputing `next_event_cycles` only once.
    pub fn tick_deferred<F>(
        &mut self,
        pending: u32,
        cycles: u32,
        ram: &[u8],
        ram_mask: usize,
        mut read_dma: F,
    ) where
        F: FnMut(u32) -> u8,
    {
        if self.is_completely_silent() {
            self.tick(pending + cycles, ram, ram_mask, read_dma);
            return;
        }
        if pending > 0 {
            self.tick_active(pending, ram, ram_mask, &mut read_dma);
        }
        if cycles > 0 {
            self.tick_active(cycles, ram, ram_mask, &mut read_dma);
        }
        self.recompute_next_event();
    }

    #[inline]
    fn tick_active<F>(&mut self, mut cycles: u32, ram: &[u8], ram_mask: usize, read_dma: &mut F)
    where
        F: FnMut(u32) -> u8,
    {
        while cycles > 0 {
            let chunk = cycles.min(CYCLES_PER_SAMPLE - self.sample_accum);
            self.step_channels(chunk, read_dma);
            if self.mix_dirty {
                self.cached_mix = self.compute_mix(ram, ram_mask);
                self.mix_dirty = false;
            }
            let (l, r) = self.cached_mix;
            self.mix_l += l * (chunk as i32);
            self.mix_r += r * (chunk as i32);
            self.mix_count += chunk;
            self.sample_accum += chunk;
            cycles -= chunk;

            if self.sample_accum >= CYCLES_PER_SAMPLE {
                let (avg_l, avg_r) = if self.mix_count == CYCLES_PER_SAMPLE {
                    (
                        self.mix_l / (CYCLES_PER_SAMPLE as i32),
                        self.mix_r / (CYCLES_PER_SAMPLE as i32),
                    )
                } else {
                    let denom = self.mix_count.max(1) as i32;
                    (self.mix_l / denom, self.mix_r / denom)
                };
                let out_l = avg_l.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
                let out_r = avg_r.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
                self.samples.push(out_l);
                self.samples.push(out_r);
                self.sample_accum = 0;
                self.mix_l = 0;
                self.mix_r = 0;
                self.mix_count = 0;
            }
        }
    }

    /// Advance the audio engine by `cycles` master CPU cycles, reading wavetable
    /// samples from `ram` and fetching Sound DMA bytes via `read_dma`.
    pub fn tick<F>(&mut self, cycles: u32, ram: &[u8], ram_mask: usize, mut read_dma: F)
    where
        F: FnMut(u32) -> u8,
    {
        if cycles == 0 {
            return;
        }

        // Fast path: when all audio channels, SDMA, and HyperVoice are disabled,
        // output is guaranteed 0 and no channel timers advance.
        if self.is_completely_silent() {
            let total = self.sample_accum + cycles;
            if total < CYCLES_PER_SAMPLE {
                self.sample_accum = total;
                self.mix_count += cycles;
                self.next_event_cycles = CYCLES_PER_SAMPLE - total;
                return;
            }
            // Finish any partially accumulated sample window first.
            let first = CYCLES_PER_SAMPLE - self.sample_accum;
            self.mix_count += first;
            let (avg_l, avg_r) = if self.mix_count == CYCLES_PER_SAMPLE {
                (self.mix_l / (CYCLES_PER_SAMPLE as i32), self.mix_r / (CYCLES_PER_SAMPLE as i32))
            } else {
                let denom = self.mix_count.max(1) as i32;
                (self.mix_l / denom, self.mix_r / denom)
            };
            let out_l = avg_l.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
            let out_r = avg_r.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
            self.samples.push(out_l);
            self.samples.push(out_r);
            self.mix_l = 0;
            self.mix_r = 0;
            self.mix_count = 0;

            let rem = cycles - first;
            let whole = (rem / CYCLES_PER_SAMPLE) as usize;
            if whole > 0 {
                self.samples.resize(self.samples.len() + whole * 2, 0);
            }
            let tail = rem % CYCLES_PER_SAMPLE;
            self.sample_accum = tail;
            self.mix_count = tail;
            self.cached_mix = (0, 0);
            self.mix_dirty = false;
            self.next_event_cycles = CYCLES_PER_SAMPLE - tail;
            return;
        }

        self.tick_active(cycles, ram, ram_mask, &mut read_dma);
        self.recompute_next_event();
    }

    fn step_channels<F>(&mut self, cycles: u32, read_dma: &mut F)
    where
        F: FnMut(u32) -> u8,
    {
        // Step Sound DMA if enabled.
        if self.sdma_ctrl & 0x80 != 0 && self.sdma_len > 0 {
            let mut rem = cycles;
            while rem >= self.sdma_timer {
                rem -= self.sdma_timer;
                self.sdma_timer = SDMA_PERIODS[usize::from(self.sdma_ctrl & 0x03)];
                let byte = if self.sdma_ctrl & 0x04 != 0 {
                    0 // hold mode outputs silence
                } else {
                    read_dma(self.sdma_src)
                };
                if self.sdma_ctrl & 0x10 != 0 {
                    self.push_hyper_byte(byte);
                } else {
                    self.vol[1] = byte;
                    self.mix_dirty = true;
                }
                if self.sdma_ctrl & 0x04 == 0 {
                    if self.sdma_ctrl & 0x40 != 0 {
                        self.sdma_src = self.sdma_src.wrapping_sub(1) & 0xF_FFFF;
                    } else {
                        self.sdma_src = self.sdma_src.wrapping_add(1) & 0xF_FFFF;
                    }
                    self.sdma_len -= 1;
                    if self.sdma_len == 0 {
                        if self.sdma_ctrl & 0x08 != 0 {
                            self.sdma_src = self.sdma_src_reload;
                            self.sdma_len = self.sdma_len_reload;
                        } else {
                            self.sdma_ctrl &= !0x80;
                            break;
                        }
                    }
                }
            }
            if self.sdma_ctrl & 0x80 != 0 {
                self.sdma_timer = self.sdma_timer.saturating_sub(rem);
            }
        }

        // Step Channel 3 frequency sweep.
        if (self.ctrl & 0x44) == 0x44 {
            if cycles >= self.sweep_timer {
                self.sweep_timer = (u32::from(self.sweep_time) + 1) * 8192;
                let next = i32::from(self.freq[2]) + i32::from(self.sweep_step);
                self.freq[2] = (next & 0x07FF) as u16;
            } else {
                self.sweep_timer -= cycles;
            }
        }

        // Step wavetable oscillators for enabled channels.
        let ch_mask = self.ctrl & 0x0F;
        if ch_mask == 0 {
            return;
        }
        for ch in 0..4usize {
            if ch_mask & (1 << ch) == 0 {
                continue;
            }
            if ch == 1 && (self.ctrl & 0x20 != 0) {
                continue; // Channel 2 in direct PCM voice mode does not clock wavetable
            }
            if cycles >= self.ch_timer[ch] {
                let period = (2048u32 - u32::from(self.freq[ch] & 0x07FF)).max(1);
                let elapsed = cycles - self.ch_timer[ch];
                let steps = if elapsed < period {
                    self.ch_timer[ch] = period - elapsed;
                    1
                } else {
                    self.ch_timer[ch] = period - (elapsed % period);
                    1 + elapsed / period
                };
                self.ch_pos[ch] = self.ch_pos[ch].wrapping_add(steps as u8) & 0x1F;
                if ch == 3 && (self.ctrl & 0x80 != 0) && (self.noise_ctrl & 0x10 != 0) {
                    let tap = NOISE_TAPS[usize::from(self.noise_ctrl & 0x07)];
                    if steps == 1 {
                        let fb = ((self.lfsr >> 7) ^ (self.lfsr >> tap) ^ 1) & 1;
                        self.lfsr = ((self.lfsr << 1) | fb) & 0x7FFF;
                    } else {
                        for _ in 0..steps.min(64) {
                            let fb = ((self.lfsr >> 7) ^ (self.lfsr >> tap) ^ 1) & 1;
                            self.lfsr = ((self.lfsr << 1) | fb) & 0x7FFF;
                        }
                    }
                }
                if (self.output_ctrl & 0x09 != 0) && self.vol[ch] != 0 {
                    self.mix_dirty = true;
                }
            } else {
                self.ch_timer[ch] -= cycles;
            }
        }
    }

    fn compute_mix(&self, ram: &[u8], ram_mask: usize) -> (i32, i32) {
        // Respect headphones / speaker master output enable (`0x91`).
        if self.output_ctrl & 0x09 == 0 {
            return (0, 0);
        }

        let wave_base = usize::from(self.wave_base) << 6;
        let mut left = 0i32;
        let mut right = 0i32;
        let ch_mask = self.ctrl & 0x0F;

        for ch in 0..4usize {
            if ch_mask & (1 << ch) == 0 {
                continue;
            }
            if ch == 1 && (self.ctrl & 0x20 != 0) {
                // Channel 2 direct 8-bit unsigned PCM voice mode
                let sample = i32::from(self.vol[1]) - 128;
                let l_mul = voice_scale((self.voice_vol >> 2) & 0x03);
                let r_mul = voice_scale(self.voice_vol & 0x03);
                left += sample * l_mul;
                right += sample * r_mul;
                continue;
            }

            let vol = self.vol[ch];
            if vol == 0 {
                continue;
            }
            let raw_nibble = if ch == 3 && (self.ctrl & 0x80 != 0) {
                if self.lfsr & 1 != 0 { 15 } else { 0 }
            } else {
                let pos = usize::from(self.ch_pos[ch]);
                let byte = ram[(wave_base + ch * 16 + (pos >> 1)) & ram_mask];
                if pos & 1 == 0 { byte & 0x0F } else { byte >> 4 }
            };
            // Center 4-bit unsigned sample around 0 (-8..+7) and scale by 4-bit volume.
            let centered = i32::from(raw_nibble) - 8;
            let vol_l = i32::from(vol >> 4);
            let vol_r = i32::from(vol & 0x0F);
            left += centered * vol_l * 24;
            right += centered * vol_r * 24;
        }

        if self.hyper_ctrl & 0x80 != 0 {
            left += i32::from(self.hyper_left) / 2;
            right += i32::from(self.hyper_right) / 2;
        }

        (left, right)
    }
}

#[inline]
const fn voice_scale(bits: u8) -> i32 {
    match bits {
        0 => 0,
        1 => 24, // 100%
        2 => 12, // 50%
        _ => 6,  // 25%
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wavetable_channel_generates_expected_48khz_stereo_sample_count() {
        let mut ram = vec![0u8; 65_536];
        // Fill channel 1 wavetable (at 0x0040) with alternating 0x0 and 0xF nibbles.
        ram[0x0040..0x0050].fill(0xF0);
        let mut audio = Audio::new();
        audio.write_port(0x8F, 0x01, true); // wave_base = 0x0040
        audio.write_port(0x80, 0x00, true);
        audio.write_port(0x81, 0x07, true); // freq = 0x700 -> period = 256
        audio.write_port(0x88, 0xF8, true); // L=15, R=8
        audio.write_port(0x90, 0x01, true); // Ch1 on
        // Run one full frame (40,704 cycles -> 636 stereo sample pairs = 1,272 i16 values).
        audio.tick(40_704, &ram, 0xFFFF, |_| 0);
        assert_eq!(audio.samples.len(), 636 * 2);
        assert!(audio.samples.iter().any(|&s| s != 0));
    }

    #[test]
    fn sound_dma_streams_bytes_into_channel2_voice_and_stops_at_zero() {
        let ram = vec![0u8; 65_536];
        let mut audio = Audio::new();
        audio.write_port(0x4A, 0x00, true);
        audio.write_port(0x4B, 0x10, true);
        audio.write_port(0x4C, 0x00, true); // src = 0x01000
        audio.write_port(0x4E, 0x04, true); // len = 4
        audio.write_port(0x52, 0x83, true); // enable, 24kHz (128 cycles), target Ch2

        let mut fetched = Vec::new();
        audio.tick(128 * 4, &ram, 0xFFFF, |addr| {
            fetched.push(addr);
            0xC0
        });
        assert_eq!(fetched, vec![0x01000, 0x01001, 0x01002, 0x01003]);
        assert_eq!(audio.vol[1], 0xC0);
        assert_eq!(audio.sdma_ctrl & 0x80, 0);
    }

    #[test]
    fn lazy_event_batched_audio_matches_eager_stepping_across_200_random_cases() {
        // Deterministic LCG PRNG for reproducible hardware-invariant testing.
        let mut seed = 0x1234_5678_9ABC_DEF0u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 32) as u32
        };

        let mut ram = vec![0u8; 65_536];
        for b in &mut ram[0..256] {
            *b = next() as u8;
        }

        for case in 0..200 {
            let mut eager = Audio::new();
            let mut lazy = Audio::new();

            // Randomize channels, frequencies, volumes, sweep, noise, voice, SDMA, HyperVoice.
            for port in [
                0x80u8, 0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8A, 0x8B, 0x8C,
                0x8D, 0x8E, 0x90, 0x91, 0x94, 0x6A, 0x6B,
            ] {
                let v = next() as u8;
                eager.write_port(port, v, true);
                lazy.write_port(port, v, true);
            }
            eager.write_port(0x8F, 0x00, true);
            lazy.write_port(0x8F, 0x00, true);

            // Explicitly exercise muted-volume / period=1 / LFSR-noise / muted-output edge cases.
            if case % 5 == 0 {
                eager.write_port(0x86, 0xFF, true);
                eager.write_port(0x87, 0x07, true);
                eager.write_port(0x8B, 0x00, true);
                eager.write_port(0x8E, 0x17, true);
                eager.write_port(0x90, 0x8F, true);
                lazy.write_port(0x86, 0xFF, true);
                lazy.write_port(0x87, 0x07, true);
                lazy.write_port(0x8B, 0x00, true);
                lazy.write_port(0x8E, 0x17, true);
                lazy.write_port(0x90, 0x8F, true);
            }
            if case % 7 == 0 {
                eager.write_port(0x91, 0x00, true);
                lazy.write_port(0x91, 0x00, true);
            }

            let mut pending = 0u32;
            for _ in 0..400 {
                let step = (next() % 9) + 1;
                eager.tick(step, &ram, 0xFFFF, |a| ram[(a & 0xFF) as usize]);

                let bound = lazy.cycles_to_next_event();
                if pending + step >= bound {
                    lazy.tick_deferred(pending, step, &ram, 0xFFFF, |a| ram[(a & 0xFF) as usize]);
                    pending = 0;
                } else {
                    pending += step;
                }
            }
            if pending > 0 {
                lazy.tick(pending, &ram, 0xFFFF, |a| ram[(a & 0xFF) as usize]);
            }
            assert_eq!(eager.samples, lazy.samples, "samples diverged in case {case}");
            assert_eq!(eager.ch_pos, lazy.ch_pos, "ch_pos diverged in case {case}");
            assert_eq!(eager.ch_timer, lazy.ch_timer, "ch_timer diverged in case {case}");
            assert_eq!(eager.lfsr, lazy.lfsr, "lfsr diverged in case {case}");
            assert_eq!(eager.freq, lazy.freq, "freq diverged in case {case}");
        }
    }

    #[test]
    fn channel_single_step_and_multi_step_reloads_match_exact_arithmetic() {
        let ram = [0u8; 65_536];
        for period in [1u32, 2, 7, 16, 64, 256] {
            let freq = (2048 - period) as u16;
            for elapsed in [0u32, 1, period.saturating_sub(1), period, period + 1, period * 3 + 2] {
                let mut a = Audio::new();
                a.freq[3] = freq;
                a.ch_timer[3] = 5;
                a.ch_pos[3] = 9;
                a.ctrl = 0x88; // Ch4 enabled + noise mode
                a.noise_ctrl = 0x13; // noise enabled, tap 3
                a.lfsr = 0x2A55;
                let cycles = 5 + elapsed;
                let want_steps = 1 + elapsed / period;
                let want_timer = period - (elapsed % period);
                let want_pos = 9u8.wrapping_add(want_steps as u8) & 0x1F;
                let mut want_lfsr = 0x2A55u16;
                let tap = NOISE_TAPS[3];
                for _ in 0..want_steps.min(64) {
                    let fb = ((want_lfsr >> 7) ^ (want_lfsr >> tap) ^ 1) & 1;
                    want_lfsr = ((want_lfsr << 1) | fb) & 0x7FFF;
                }
                a.step_channels(cycles, &mut |_| ram[0]);
                assert_eq!(a.ch_timer[3], want_timer, "period={period} elapsed={elapsed}");
                assert_eq!(a.ch_pos[3], want_pos, "period={period} elapsed={elapsed}");
                assert_eq!(a.lfsr, want_lfsr, "period={period} elapsed={elapsed}");
            }
        }
    }
}
