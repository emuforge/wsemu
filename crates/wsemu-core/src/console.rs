//! Complete Bandai WonderSwan and WonderSwan Color console machine.
//!
//! Joins the NEC V30MZ CPU, 16/64 KiB internal RAM, display PPU, 4-channel APU +
//! Sound DMA + HyperVoice, interrupt controller, HBlank/VBlank timers, GDMA,
//! internal Microwire EEPROM, keypad scanner, and cartridge mapper into a single
//! deterministic, stepped machine.
//!
//! Sources: WSdev Wiki (<https://ws.nesdev.org/>).

use crate::audio::{Audio, MASTER_CLOCK, SAMPLE_RATE};
use crate::boot;
use crate::cartridge::{Cartridge, Header, Orientation};
use crate::cpu::{Bus, V30mz};
use crate::display::{CYCLES_PER_LINE, Display, SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::eeprom::{Eeprom, EepromKind};
use crate::input::Input;

/// Console hardware model selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Model {
    /// Default to WonderSwan Color hardware, which runs both WonderSwan Color
    /// cartridges (including colour titles whose footer byte `0x07` is `0` so
    /// they can display a mono-console warning screen on original WonderSwan)
    /// and backwards-compatible monochrome WonderSwan cartridges.
    #[default]
    Auto,
    /// Original monochrome Bandai WonderSwan (ASWAN, 16 KiB RAM, 1 Kbit internal EEPROM).
    WonderSwan,
    /// Bandai WonderSwan Color / SwanCrystal (SPHINX, 64 KiB RAM, 16 Kbit internal EEPROM).
    WonderSwanColor,
}

/// Interrupt bit positions in `0xB2` (`INT_ENABLE`), `0xB4` (`INT_STATUS`), and `0xB6` (`INT_ACK`).
pub mod irq {
    /// Bit 0: Serial transmit buffer empty.
    pub const SERIAL_TX: u8 = 1 << 0;
    /// Bit 1: Keypad button pressed.
    pub const KEYPAD: u8 = 1 << 1;
    /// Bit 2: Cartridge / RTC interrupt.
    pub const CARTRIDGE: u8 = 1 << 2;
    /// Bit 3: Serial receive ready.
    pub const SERIAL_RX: u8 = 1 << 3;
    /// Bit 4: Scanline compare match (`cur_line == line_compare`).
    pub const LINE_COMPARE: u8 = 1 << 4;
    /// Bit 5: VBlank timer expired.
    pub const VBLANK_TIMER: u8 = 1 << 5;
    /// Bit 6: VBlank start (scanline 144).
    pub const VBLANK: u8 = 1 << 6;
    /// Bit 7: HBlank timer expired.
    pub const HBLANK_TIMER: u8 = 1 << 7;
}

/// All non-CPU console hardware behind the [`Bus`] trait so `V30mz::step` can
/// borrow the bus cleanly with zero `unsafe` or interior mutability.
#[derive(Clone, Debug)]
pub struct Hardware {
    /// True when emulating WonderSwan Color hardware (SPHINX).
    pub is_color_hw: bool,
    /// Internal RAM (64 KiB backing buffer; masked to 16 KiB in mono mode).
    pub ram: Vec<u8>,
    /// Loaded cartridge (ROM, mapper, SRAM, cartridge EEPROM, RTC).
    pub cart: Cartridge,
    /// Display controller (PPU) and RGBA framebuffer.
    pub display: Display,
    /// Audio engine (APU, Sound DMA, HyperVoice).
    pub audio: Audio,
    /// Internal Microwire EEPROM (1 Kbit on mono WS, 16 Kbit on WSC).
    pub ieep: Eeprom,

    // System control, GDMA, timers, interrupts, serial, keypad
    /// `0xA0`: System control 1 (bit 0 = boot lockout, bit 1 = WSC model,
    /// bit 2 = 8-bit ROM bus, bit 3 = 1-cycle ROM waitstate).
    pub sys_ctrl1: u8,
    /// `0x62`: WSC system control 3 (power off / miscellaneous).
    pub sys_ctrl3: u8,
    /// `0x40..=0x42`: 20-bit GDMA source address.
    pub gdma_src: u32,
    /// `0x44..=0x45`: 16-bit GDMA destination offset in internal RAM.
    pub gdma_dst: u16,
    /// `0x46..=0x47`: 16-bit GDMA transfer length in bytes.
    pub gdma_len: u16,
    /// `0x48`: GDMA control register.
    pub gdma_ctrl: u8,
    /// Pending CPU stall cycles accumulated by GDMA transfers.
    pub dma_stall_cycles: u32,

    /// `0xA2`: Timer control (bit 0 HBlank en, bit 1 HBlank repeat, bit 2 VBlank en, bit 3 VBlank repeat).
    pub tmr_ctrl: u8,
    /// `0xA4..=0xA5`: HBlank timer reload value.
    pub hblank_reload: u16,
    /// `0xA6..=0xA7`: VBlank timer reload value.
    pub vblank_reload: u16,
    /// `0xA8..=0xA9`: Current HBlank timer counter.
    pub hblank_counter: u16,
    /// `0xAA..=0xAB`: Current VBlank timer counter.
    pub vblank_counter: u16,

    /// `0xB0`: Interrupt base vector (upper 5 bits).
    pub int_base: u8,
    /// `0xB2`: Interrupt enable bitmask.
    pub int_enable: u8,
    /// `0xB4`: Pending interrupt status bitmask.
    pub int_status: u8,
    /// `0xB7`: NMI control register.
    pub nmi_ctrl: u8,

    /// `0xB1`: Serial data byte.
    pub ser_data: u8,
    /// `0xB3`: Serial status / control register.
    pub ser_ctrl: u8,

    /// `0xB5` upper bits (`0x10`/`0x20`/`0x40`): selected keypad scan groups.
    pub key_select: u8,
    /// Current frame's held physical buttons.
    pub input: Input,
    /// Previous frame's held physical buttons (for rising-edge keypad IRQ).
    pub prev_input: Input,

    /// Cycles elapsed within the current horizontal scanline (`0..256`).
    pub line_cycles: u32,
    /// Total frames completed since reset.
    pub frame_count: u64,
}

impl Hardware {
    /// True if internal RAM is currently in 64 KiB WSC colour mode (`0x60` bit 7).
    #[inline]
    pub fn ram_is_64k(&self) -> bool {
        self.is_color_hw && self.display.is_color_mode()
    }

    /// Read from the 20-bit physical address space without side effects on ROM/RAM.
    #[inline]
    pub fn read_mem(&self, addr: u32) -> u8 {
        let addr = addr & 0xF_FFFF;
        if addr < 0x1_0000 {
            let off = addr as usize;
            if self.ram_is_64k() || off < 0x4000 {
                self.ram[off]
            } else {
                // Mono mode / 16 KiB RAM: reads from 0x4000..=0xFFFF return 0x90 (NOP).
                0x90
            }
        } else {
            self.cart.read_mem(addr)
        }
    }

    /// Write to the 20-bit physical address space.
    #[inline]
    pub fn write_mem(&mut self, addr: u32, val: u8) {
        let addr = addr & 0xF_FFFF;
        if addr < 0x1_0000 {
            let off = addr as usize;
            if self.ram_is_64k() || off < 0x4000 {
                self.ram[off] = val;
            }
        } else {
            self.cart.write_mem(addr, val);
        }
    }

    /// Execute a WonderSwan Color GDMA transfer (`0x48` bit 7 set).
    fn run_gdma(&mut self) {
        let len = self.gdma_len & !1;
        if len == 0 {
            self.gdma_ctrl &= !0x80;
            return;
        }
        let dec = self.gdma_ctrl & 0x40 != 0;
        let words = u32::from(len / 2);
        let mut src = self.gdma_src & 0xF_FFFE;
        let mut dst = self.gdma_dst & 0xFFFE;
        for _ in 0..words {
            let lo = self.read_mem(src);
            let hi = self.read_mem((src + 1) & 0xF_FFFF);
            self.write_mem(u32::from(dst), lo);
            self.write_mem(u32::from(dst.wrapping_add(1)), hi);
            if dec {
                src = src.wrapping_sub(2) & 0xF_FFFF;
                dst = dst.wrapping_sub(2);
            } else {
                src = src.wrapping_add(2) & 0xF_FFFF;
                dst = dst.wrapping_add(2);
            }
        }
        self.gdma_src = src;
        self.gdma_dst = dst;
        self.gdma_len = 0;
        self.gdma_ctrl &= !0x80;
        self.dma_stall_cycles += 5 + words;
    }

    /// Advance scanline, timers, audio, and RTC by `cycles` master cycles.
    /// Returns `true` when the frame wraps back to scanline 0.
    pub fn tick(&mut self, cycles: u32) -> bool {
        let ram_mask = if self.ram_is_64k() { 0xFFFF } else { 0x3FFF };
        // Step audio (using a borrow-safe ROM/RAM read closure for Sound DMA).
        let is_64k = self.ram_is_64k();
        let ram_ref = &self.ram;
        let cart_ref = &self.cart;
        self.audio.tick(cycles, ram_ref, ram_mask, |addr| {
            let a = addr & 0xF_FFFF;
            if a < 0x1_0000 {
                let off = a as usize;
                if is_64k || off < 0x4000 { ram_ref[off] } else { 0x90 }
            } else {
                cart_ref.read_mem(a)
            }
        });

        self.cart.rtc.tick(cycles);

        let mut frame_finished = false;
        self.line_cycles += cycles;
        while self.line_cycles >= CYCLES_PER_LINE {
            self.line_cycles -= CYCLES_PER_LINE;
            if self.end_scanline() {
                frame_finished = true;
            }
        }
        frame_finished
    }

    /// Handle end-of-scanline rendering, timers, and raster interrupts.
    fn end_scanline(&mut self) -> bool {
        let y = usize::from(self.display.cur_line);
        if y < SCREEN_HEIGHT {
            self.display.render_scanline(y, &self.ram);
        }

        // HBlank timer (`0xA2` bit 0 = enable, bit 1 = auto-reload).
        if self.tmr_ctrl & 0x01 != 0 && self.hblank_counter > 0 {
            self.hblank_counter -= 1;
            if self.hblank_counter == 0 {
                self.int_status |= irq::HBLANK_TIMER;
                if self.tmr_ctrl & 0x02 != 0 {
                    self.hblank_counter = self.hblank_reload;
                }
            }
        }

        // Advance to next scanline.
        let mut wrapped = false;
        if self.display.cur_line >= self.display.lcd_vtotal {
            self.display.cur_line = 0;
            self.frame_count += 1;
            wrapped = true;
        } else {
            self.display.cur_line += 1;
        }

        // Line compare interrupt (`0x02 == 0x03`).
        if self.display.cur_line == self.display.line_compare {
            self.int_status |= irq::LINE_COMPARE;
        }

        // VBlank start at scanline 144.
        if usize::from(self.display.cur_line) == SCREEN_HEIGHT {
            self.display.latch_oam(&self.ram);
            self.int_status |= irq::VBLANK;
            if self.tmr_ctrl & 0x04 != 0 && self.vblank_counter > 0 {
                self.vblank_counter -= 1;
                if self.vblank_counter == 0 {
                    self.int_status |= irq::VBLANK_TIMER;
                    if self.tmr_ctrl & 0x08 != 0 {
                        self.vblank_counter = self.vblank_reload;
                    }
                }
            }
        }

        wrapped
    }
}

impl Bus for Hardware {
    #[inline]
    fn read_u8(&mut self, addr: u32) -> u8 {
        self.read_mem(addr)
    }

    #[inline]
    fn write_u8(&mut self, addr: u32, val: u8) {
        self.write_mem(addr, val);
    }

    fn in_u8(&mut self, port: u16) -> u8 {
        let p = (port & 0xFF) as u8;
        match p {
            0x00..=0x3F | 0x60 => self.display.read_port(p),
            0x40 => self.gdma_src as u8,
            0x41 => (self.gdma_src >> 8) as u8,
            0x42 => ((self.gdma_src >> 16) & 0x0F) as u8,
            0x44 => self.gdma_dst as u8,
            0x45 => (self.gdma_dst >> 8) as u8,
            0x46 => self.gdma_len as u8,
            0x47 => (self.gdma_len >> 8) as u8,
            0x48 => self.gdma_ctrl,
            0x4A..=0x52 | 0x6A..=0x6B | 0x80..=0x94 => self.audio.read_port(p),
            0x62 => self.sys_ctrl3,
            0xA0 => self.sys_ctrl1,
            0xA2 => self.tmr_ctrl,
            0xA4 => self.hblank_reload as u8,
            0xA5 => (self.hblank_reload >> 8) as u8,
            0xA6 => self.vblank_reload as u8,
            0xA7 => (self.vblank_reload >> 8) as u8,
            0xA8 => self.hblank_counter as u8,
            0xA9 => (self.hblank_counter >> 8) as u8,
            0xAA => self.vblank_counter as u8,
            0xAB => (self.vblank_counter >> 8) as u8,
            0xB0 => self.int_base,
            0xB1 => self.ser_data,
            0xB2 => self.int_enable,
            0xB3 => (self.ser_ctrl & 0xC0) | 0x04, // bit 2 = TX empty
            0xB4 => self.int_status,
            0xB5 => self.input.scan(self.key_select),
            0xB6 => 0,
            0xB7 => self.nmi_ctrl,
            0xBA => self.ieep.reg_data as u8,
            0xBB => (self.ieep.reg_data >> 8) as u8,
            0xBC => self.ieep.reg_cmd as u8,
            0xBD => (self.ieep.reg_cmd >> 8) as u8,
            0xBE => self.ieep.read_ctrl(),
            0xC0..=0xFF => self.cart.read_port(p),
            _ => 0,
        }
    }

    fn out_u8(&mut self, port: u16, val: u8) {
        let p = (port & 0xFF) as u8;
        match p {
            0x00..=0x3F | 0x60 => self.display.write_port(p, val, self.is_color_hw),
            0x40 if self.is_color_hw => {
                self.gdma_src = (self.gdma_src & 0xF_FF00) | u32::from(val & !1);
            }
            0x41 if self.is_color_hw => {
                self.gdma_src = (self.gdma_src & 0xF_00FF) | (u32::from(val) << 8);
            }
            0x42 if self.is_color_hw => {
                self.gdma_src = (self.gdma_src & 0x0_FFFF) | (u32::from(val & 0x0F) << 16);
            }
            0x44 if self.is_color_hw => {
                self.gdma_dst = (self.gdma_dst & 0xFF00) | u16::from(val & !1);
            }
            0x45 if self.is_color_hw => {
                self.gdma_dst = (self.gdma_dst & 0x00FF) | (u16::from(val) << 8);
            }
            0x46 if self.is_color_hw => {
                self.gdma_len = (self.gdma_len & 0xFF00) | u16::from(val & !1);
            }
            0x47 if self.is_color_hw => {
                self.gdma_len = (self.gdma_len & 0x00FF) | (u16::from(val) << 8);
            }
            0x48 if self.is_color_hw => {
                self.gdma_ctrl = val & 0xC0;
                if self.gdma_ctrl & 0x80 != 0 {
                    self.run_gdma();
                }
            }
            0x4A..=0x52 | 0x69..=0x6B | 0x80..=0x94 => {
                self.audio.write_port(p, val, self.is_color_hw);
            }
            0x62 if self.is_color_hw => self.sys_ctrl3 = val,
            0xA0 => {
                // Bit 0 (boot ROM lockout) latches to 1; bits 1 and 7 are read-only hardware flags.
                let fixed = (self.sys_ctrl1 & 0x83) | (val & 0x01);
                self.sys_ctrl1 = fixed | (val & 0x0C);
            }
            0xA2 => self.tmr_ctrl = val & 0x0F,
            0xA4 => {
                self.hblank_reload = (self.hblank_reload & 0xFF00) | u16::from(val);
                self.hblank_counter = self.hblank_reload;
            }
            0xA5 => {
                self.hblank_reload = (self.hblank_reload & 0x00FF) | (u16::from(val) << 8);
                self.hblank_counter = self.hblank_reload;
            }
            0xA6 => {
                self.vblank_reload = (self.vblank_reload & 0xFF00) | u16::from(val);
                self.vblank_counter = self.vblank_reload;
            }
            0xA7 => {
                self.vblank_reload = (self.vblank_reload & 0x00FF) | (u16::from(val) << 8);
                self.vblank_counter = self.vblank_reload;
            }
            0xB0 => self.int_base = val & 0xF8,
            0xB1 => self.ser_data = val,
            0xB2 => self.int_enable = val,
            0xB3 => {
                self.ser_ctrl = val & 0xE0;
                if self.ser_ctrl & 0x80 != 0 {
                    self.int_status |= irq::SERIAL_TX;
                } else {
                    self.int_status &= !irq::SERIAL_TX;
                }
            }
            0xB5 => self.key_select = val & 0x70,
            0xB6 => self.int_status &= !val,
            0xB7 => self.nmi_ctrl = val,
            0xBA => self.ieep.reg_data = (self.ieep.reg_data & 0xFF00) | u16::from(val),
            0xBB => self.ieep.reg_data = (self.ieep.reg_data & 0x00FF) | (u16::from(val) << 8),
            0xBC => self.ieep.reg_cmd = (self.ieep.reg_cmd & 0xFF00) | u16::from(val),
            0xBD => self.ieep.reg_cmd = (self.ieep.reg_cmd & 0x00FF) | (u16::from(val) << 8),
            0xBE => self.ieep.write_ctrl(val),
            0xC0..=0xFF => self.cart.write_port(p, val),
            _ => {}
        }
    }

    fn poll_irq(&mut self) -> Option<u8> {
        let active = self.int_enable & self.int_status;
        if active == 0 {
            return None;
        }
        // Highest bit index has highest priority on WonderSwan (7 down to 0).
        let bit = 7 - active.leading_zeros() as u8;
        Some((self.int_base & 0xF8) | bit)
    }
}

/// Top-level Bandai WonderSwan / WonderSwan Color console.
#[derive(Clone, Debug)]
pub struct WonderSwan {
    /// NEC V30MZ 16-bit CPU.
    pub cpu: V30mz,
    /// Bus, memory, PPU, APU, timers, interrupts, EEPROM, RTC, and cartridge.
    pub hw: Hardware,
    /// Configured model selection.
    pub model: Model,
    /// Deterministic SHA-1 title identifier of the loaded ROM (40 hex chars).
    pub rom_sha1: String,
}

impl WonderSwan {
    /// Load a WonderSwan / WonderSwan Color ROM image with automatic model selection.
    pub fn load(rom: &[u8]) -> Result<Self, &'static str> {
        Self::load_with_model(rom, Model::Auto)
    }

    /// Load a WonderSwan / WonderSwan Color ROM image with an explicit [`Model`].
    pub fn load_with_model(rom: &[u8], model: Model) -> Result<Self, &'static str> {
        let cart = Cartridge::load(rom)?;
        let is_color_hw = match model {
            Model::Auto | Model::WonderSwanColor => true,
            Model::WonderSwan => false,
        };
        let ieep_kind = if is_color_hw { EepromKind::Kbit16 } else { EepromKind::Kbit1 };
        let mut ieep = Eeprom::new(ieep_kind, true);
        boot::init_internal_eeprom(&mut ieep, is_color_hw);

        let mut cpu = V30mz::new();
        let mut ram = vec![0u8; 65_536];
        let mut display = Display::new();
        let sys_ctrl1 = boot::apply_handoff(
            &mut cpu,
            &mut ram,
            &mut display,
            &mut ieep,
            &cart.header,
            is_color_hw,
        );

        let hw = Hardware {
            is_color_hw,
            ram,
            cart,
            display,
            audio: Audio::new(),
            ieep,
            sys_ctrl1,
            sys_ctrl3: 0,
            gdma_src: 0,
            gdma_dst: 0,
            gdma_len: 0,
            gdma_ctrl: 0,
            dma_stall_cycles: 0,
            tmr_ctrl: 0,
            hblank_reload: 0,
            vblank_reload: 0,
            hblank_counter: 0,
            vblank_counter: 0,
            int_base: 0x08,
            int_enable: 0,
            int_status: 0,
            nmi_ctrl: 0,
            ser_data: 0,
            ser_ctrl: 0,
            key_select: 0,
            input: Input::NONE,
            prev_input: Input::NONE,
            line_cycles: 0,
            frame_count: 0,
        };

        Ok(Self { cpu, hw, model, rom_sha1: sha1_hex(rom) })
    }

    /// Reset the console (preserving cartridge save memory and internal EEPROM contents).
    pub fn reset(&mut self) {
        self.hw.cart.reset();
        self.hw.audio.reset();
        self.hw.sys_ctrl1 = boot::apply_handoff(
            &mut self.cpu,
            &mut self.hw.ram,
            &mut self.hw.display,
            &mut self.hw.ieep,
            &self.hw.cart.header,
            self.hw.is_color_hw,
        );
        self.hw.sys_ctrl3 = 0;
        self.hw.gdma_src = 0;
        self.hw.gdma_dst = 0;
        self.hw.gdma_len = 0;
        self.hw.gdma_ctrl = 0;
        self.hw.dma_stall_cycles = 0;
        self.hw.tmr_ctrl = 0;
        self.hw.hblank_reload = 0;
        self.hw.vblank_reload = 0;
        self.hw.hblank_counter = 0;
        self.hw.vblank_counter = 0;
        self.hw.int_base = 0x08;
        self.hw.int_enable = 0;
        self.hw.int_status = 0;
        self.hw.nmi_ctrl = 0;
        self.hw.ser_data = 0;
        self.hw.ser_ctrl = 0;
        self.hw.key_select = 0;
        self.hw.input = Input::NONE;
        self.hw.prev_input = Input::NONE;
        self.hw.line_cycles = 0;
        self.hw.frame_count = 0;
    }

    /// Run exactly one video frame (`lcd_vtotal + 1` scanlines) with the given held [`Input`].
    pub fn run_frame(&mut self, input: Input) {
        self.hw.audio.clear_frame_samples();
        let newly_pressed = input.bits & !self.hw.prev_input.bits;
        self.hw.prev_input = input;
        self.hw.input = input;
        if newly_pressed != 0 {
            self.hw.int_status |= irq::KEYPAD;
        }

        // Guard against pathological vtotal settings while running until frame wrap.
        let max_cycles = (u32::from(self.hw.display.lcd_vtotal) + 2) * CYCLES_PER_LINE * 2;
        let mut ran = 0u32;
        while ran < max_cycles {
            let cyc = self.cpu.step(&mut self.hw);
            let stall = self.hw.dma_stall_cycles;
            self.hw.dma_stall_cycles = 0;
            let step_total = cyc + stall;
            ran += step_total;
            if self.hw.tick(step_total) {
                break;
            }
        }
    }

    /// Parsed 16-byte cartridge header.
    pub const fn header(&self) -> &Header {
        &self.hw.cart.header
    }

    /// Default orientation declared by the cartridge footer.
    pub const fn orientation(&self) -> Orientation {
        self.hw.cart.header.orientation
    }

    /// True if currently running as WonderSwan Color hardware.
    pub const fn is_color_hardware(&self) -> bool {
        self.hw.is_color_hw
    }

    /// Exact console frame rate in Hz (`3_072_000 / (256 * (vtotal + 1))`, ~75.47 Hz default).
    pub fn frame_rate(&self) -> f64 {
        f64::from(MASTER_CLOCK)
            / (f64::from(CYCLES_PER_LINE) * f64::from(u32::from(self.hw.display.lcd_vtotal) + 1))
    }

    /// Audio output sample rate in Hz (48,000 Hz stereo).
    pub const fn sound_rate(&self) -> f64 {
        SAMPLE_RATE as f64
    }

    /// Interleaved stereo `i16` samples generated during the last frame.
    pub fn audio(&self) -> &[i16] {
        &self.hw.audio.samples
    }

    /// Native 224×144 RGBA8888 framebuffer.
    pub fn framebuffer(&self) -> &[u8] {
        &self.hw.display.framebuffer
    }

    /// Write the current picture into `dst` (RGBA8888) in horizontal (`224×144`)
    /// or 90°-CCW vertical (`144×224`) orientation.
    pub fn write_picture_rgba(&self, orientation: Orientation, dst: &mut [u8]) {
        self.hw.display.write_picture_rgba(orientation, dst);
    }

    /// Return the current picture as `(width, height, rgb24)` in the given orientation.
    pub fn picture_rgb(&self, orientation: Orientation) -> (u32, u32, Vec<u8>) {
        let (w, h) = Self::dimensions(orientation);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        self.write_picture_rgba(orientation, &mut rgba);
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for px in rgba.as_chunks::<4>().0 {
            rgb.extend_from_slice(&px[..3]);
        }
        (w, h, rgb)
    }

    /// Dimensions `(width, height)` for the given [`Orientation`].
    pub const fn dimensions(orientation: Orientation) -> (u32, u32) {
        match orientation {
            Orientation::Horizontal => (SCREEN_WIDTH as u32, SCREEN_HEIGHT as u32),
            Orientation::Vertical => (SCREEN_HEIGHT as u32, SCREEN_WIDTH as u32),
        }
    }

    /// Persistent cartridge save bytes (SRAM or cartridge EEPROM), or empty if none.
    pub fn save_data(&self) -> &[u8] {
        self.hw.cart.save_data()
    }

    /// Load persistent cartridge save bytes into SRAM or cartridge EEPROM.
    pub fn load_save(&mut self, bytes: &[u8]) {
        self.hw.cart.load_save(bytes);
    }

    /// FNV-1a hash of internal RAM + CPU registers (for determinism / steady checks).
    pub fn ram_hash(&self) -> u64 {
        let len = if self.hw.ram_is_64k() { 65_536 } else { 16_384 };
        let mut h = 0xCBF2_9CE4_8422_2325u64;
        for &b in &self.hw.ram[..len] {
            h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01B3);
        }
        h
    }
}

/// Self-contained FIPS 180-4 SHA-1 hex digest for deterministic cartridge IDs.
pub fn sha1_hex(data: &[u8]) -> String {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for (i, &word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(word);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp =
                a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    format!("{h0:08x}{h1:08x}{h2:08x}{h3:08x}{h4:08x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a minimal runnable WonderSwan Color ROM that enables 4bpp packed mode,
    /// sets backdrop colour to bright cyan (0x00FF) in palette 0 colour 0, enables
    /// VBlank interrupts, and halts in a loop incrementing a frame counter in RAM.
    fn demo_rom() -> Vec<u8> {
        let mut rom = vec![0x90; 65_536];
        // Startup code at F000:0000 (offset 0x0000 of single 64 KiB bank):
        //   CLI
        //   MOV AX, 0000 ; MOV DS, AX ; MOV ES, AX ; MOV SS, AX ; MOV SP, 0x2000
        //   MOV AL, 0xE0 ; OUT 0x60, AL        ; 4bpp packed color mode (64K RAM)
        //   MOV WORD PTR [0xFE00], 0x00FF      ; palette 0 color 0 = cyan (R=0, G=15, B=15)
        //   MOV AL, 0x00 ; OUT 0x01, AL        ; backdrop = pal 0 col 0
        //   MOV AL, 0x01 ; OUT 0x14, AL        ; LCD on
        //   ; Install VBlank ISR (base 0x08 + bit 6 = vector 0x0E -> IVT 0x38) at F000:0100
        //   MOV WORD PTR [0x0038], 0x0100
        //   MOV WORD PTR [0x003A], 0xF000
        //   MOV AL, 0x08 ; OUT 0xB0, AL
        //   MOV AL, 0x40 ; OUT 0xB2, AL        ; enable VBlank IRQ
        //   STI
        // loop: HLT ; JMP loop
        #[rustfmt::skip]
        let code: &[u8] = &[
            0xFA,                               // CLI
            0x31, 0xC0,                         // XOR AX, AX
            0x8E, 0xD8,                         // MOV DS, AX
            0x8E, 0xC0,                         // MOV ES, AX
            0x8E, 0xD0,                         // MOV SS, AX
            0xBC, 0x00, 0x20,                   // MOV SP, 0x2000
            0xB0, 0xE0, 0xE6, 0x60,             // MOV AL, 0xE0 ; OUT 0x60, AL
            0xC7, 0x06, 0x00, 0xFE, 0xFF, 0x00, // MOV WORD [0xFE00], 0x00FF
            0xB0, 0x00, 0xE6, 0x01,             // MOV AL, 0x00 ; OUT 0x01, AL
            0xB0, 0x01, 0xE6, 0x14,             // MOV AL, 0x01 ; OUT 0x14, AL
            0xC7, 0x06, 0x38, 0x00, 0x00, 0x01, // MOV WORD [0x0038], 0x0100
            0xC7, 0x06, 0x3A, 0x00, 0x00, 0xF0, // MOV WORD [0x003A], 0xF000
            0xB0, 0x08, 0xE6, 0xB0,             // MOV AL, 0x08 ; OUT 0xB0, AL
            0xB0, 0x40, 0xE6, 0xB2,             // MOV AL, 0x40 ; OUT 0xB2, AL
            0xFB,                               // STI
            0xF4,                               // HLT
            0xEB, 0xFD,                         // JMP -3 (back to HLT)
        ];
        rom[0..code.len()].copy_from_slice(code);

        // VBlank ISR at F000:0100:
        //   INC WORD PTR [0x0200]
        //   MOV AL, 0x40 ; OUT 0xB6, AL ; IRET
        #[rustfmt::skip]
        let isr: &[u8] = &[
            0xFF, 0x06, 0x00, 0x02, // INC WORD [0x0200]
            0xB0, 0x40, 0xE6, 0xB6, // MOV AL, 0x40 ; OUT 0xB6, AL
            0xCF,                   // IRET
        ];
        rom[0x0100..0x0100 + isr.len()].copy_from_slice(isr);

        // 16-byte footer at 0xFFF0: far jump to F000:0000, WSC flag = 1.
        let f = 0xFFF0;
        rom[f..f + 5].copy_from_slice(&[0xEA, 0x00, 0x00, 0x00, 0xF0]);
        rom[f + 7] = 0x01; // WSC color
        rom
    }

    #[test]
    fn demo_wsc_rom_boots_services_vblank_and_renders_cyan_frame() {
        let rom = demo_rom();
        let mut ws = WonderSwan::load(&rom).unwrap();
        for _ in 0..3 {
            ws.run_frame(Input::NONE);
        }
        // VBlank ISR must have fired 3 times.
        let count = u16::from_le_bytes([ws.hw.ram[0x0200], ws.hw.ram[0x0201]]);
        assert_eq!(count, 3);
        // Screen pixel (0, 0) must be bright cyan (0x00, 0xFF, 0xFF, 0xFF).
        assert_eq!(&ws.framebuffer()[0..4], &[0x00, 0xFF, 0xFF, 0xFF]);
    }

    #[test]
    fn sha1_matches_known_fips_test_vector() {
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }

    #[test]
    fn auto_model_reports_wsc_hardware_and_bus_flags_in_sys_ctrl1() {
        let mut rom = demo_rom();
        // Set footer color byte to 0 (like WSC games that embed a mono-console warning screen).
        rom[0xFFF7] = 0x00;
        let auto = WonderSwan::load(&rom).unwrap();
        assert!(auto.is_color_hardware());
        assert_eq!(auto.hw.sys_ctrl1 & 0x87, 0x87); // bus OK (0x80) | 16-bit (0x04) | WSC (0x02) | lockout (0x01)

        let mono = WonderSwan::load_with_model(&rom, Model::WonderSwan).unwrap();
        assert!(!mono.is_color_hardware());
        assert_eq!(mono.hw.sys_ctrl1 & 0x87, 0x85); // WSC bit 1 cleared
    }
}
