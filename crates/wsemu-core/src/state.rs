//! Versioned savestates for `wsemu-core`, built on `forge-state`.
//!
//! Every mutable subsystem is stored in its own tagged, versioned section so
//! layouts can evolve cleanly without breaking older savestates. The ROM itself
//! is never stored in a savestate; [`forge_state::pack`] / [`forge_state::unpack`]
//! bind each state to `"wsemu"` and the cartridge's SHA-1 identifier.

use forge_state::{StateIo, Stateful};

use crate::audio::Audio;
use crate::cartridge::Cartridge;
use crate::console::{Hardware, WonderSwan};
use crate::cpu::V30mz;
use crate::display::Display;
use crate::eeprom::Eeprom;
use crate::rtc::Rtc;

const EMULATOR_ID: &str = "wsemu";

impl Stateful for V30mz {
    fn state(&mut self, io: &mut StateIo) {
        self.gpr.state(io);
        self.sreg.state(io);
        self.ip.state(io);
        self.flags.state(io);
        self.halted.state(io);
        self.irq_inhibit.state(io);
    }
}

impl Stateful for Eeprom {
    fn state(&mut self, io: &mut StateIo) {
        io.blob(&mut self.data);
        self.reg_data.state(io);
        self.reg_cmd.state(io);
        self.reg_ctrl.state(io);
        self.write_enabled.state(io);
        self.protected.state(io);
    }
}

impl Stateful for Rtc {
    fn state(&mut self, io: &mut StateIo) {
        self.status.state(io);
        self.time.state(io);
        self.alarm.state(io);
        self.command.state(io);
        self.buf.state(io);
        self.index.state(io);
        self.len.state(io);
        self.writing.state(io);
        self.sub_cycles.state(io);
    }
}

impl Stateful for Display {
    fn state(&mut self, io: &mut StateIo) {
        self.disp_ctrl.state(io);
        self.bg_color.state(io);
        self.cur_line.state(io);
        self.line_compare.state(io);
        self.spr_base.state(io);
        self.spr_first.state(io);
        self.spr_count.state(io);
        self.map_base.state(io);
        self.scr2_win.state(io);
        self.spr_win.state(io);
        self.scr1_scroll.state(io);
        self.scr2_scroll.state(io);
        self.lcd_ctrl.state(io);
        self.lcd_icons.state(io);
        self.lcd_vtotal.state(io);
        self.lcd_vsync.state(io);
        self.lcd_seg.state(io);
        self.mono_shades.state(io);
        self.mono_palettes.state(io);
        self.video_mode_reg.state(io);
        self.oam_latch.state(io);
        io.blob(&mut self.framebuffer);
    }
}

impl Stateful for Audio {
    fn state(&mut self, io: &mut StateIo) {
        self.freq.state(io);
        self.vol.state(io);
        self.sweep_step.state(io);
        self.sweep_time.state(io);
        self.noise_ctrl.state(io);
        self.wave_base.state(io);
        self.ctrl.state(io);
        self.output_ctrl.state(io);
        self.voice_vol.state(io);
        self.hyper_left.state(io);
        self.hyper_right.state(io);
        self.hyper_ctrl.state(io);
        self.hyper_mode.state(io);
        self.hyper_toggle.state(io);
        self.sdma_src.state(io);
        self.sdma_src_reload.state(io);
        self.sdma_len.state(io);
        self.sdma_len_reload.state(io);
        self.sdma_ctrl.state(io);
        self.sdma_timer.state(io);
        self.ch_timer.state(io);
        self.ch_pos.state(io);
        self.sweep_timer.state(io);
        self.lfsr.state(io);
        self.sample_accum.state(io);
        self.mix_l.state(io);
        self.mix_r.state(io);
        self.mix_count.state(io);
    }
}

fn state_cart(cart: &mut Cartridge, io: &mut StateIo) {
    cart.bank_linear.state(io);
    cart.bank_sram.state(io);
    cart.bank_rom0.state(io);
    cart.bank_rom1.state(io);
    cart.gpio_ctrl.state(io);
    cart.gpio_data.state(io);
    io.blob(&mut cart.sram);
    let mut has_ee = cart.eeprom.is_some();
    has_ee.state(io);
    if has_ee && let Some(ee) = &mut cart.eeprom {
        ee.state(io);
    }
    cart.rtc.state(io);
}

fn state_hw(hw: &mut Hardware, io: &mut StateIo) {
    io.section(*b"SYS ", 1, |io, _| {
        hw.is_color_hw.state(io);
        if io.loading() {
            let mut ram_buf = Vec::new();
            io.blob(&mut ram_buf);
            if io.failed().is_none() {
                if ram_buf.len() == 65_536 {
                    hw.ram.copy_from_slice(&ram_buf);
                } else {
                    io.fail("invalid internal RAM size in savestate");
                }
            }
        } else {
            let mut ram_buf = hw.ram.to_vec();
            io.blob(&mut ram_buf);
        }
        hw.sys_ctrl1.state(io);
        hw.sys_ctrl3.state(io);
        hw.gdma_src.state(io);
        hw.gdma_dst.state(io);
        hw.gdma_len.state(io);
        hw.gdma_ctrl.state(io);
        hw.dma_stall_cycles.state(io);
        hw.tmr_ctrl.state(io);
        hw.hblank_reload.state(io);
        hw.vblank_reload.state(io);
        hw.hblank_counter.state(io);
        hw.vblank_counter.state(io);
        hw.int_base.state(io);
        hw.int_enable.state(io);
        hw.int_status.state(io);
        hw.nmi_ctrl.state(io);
        hw.ser_data.state(io);
        hw.ser_ctrl.state(io);
        hw.key_select.state(io);
        hw.input.bits.state(io);
        hw.prev_input.bits.state(io);
        hw.line_cycles.state(io);
        hw.frame_count.state(io);
        hw.ieep.state(io);
    });
    io.section(*b"DISP", 1, |io, _| hw.display.state(io));
    io.section(*b"AUDI", 1, |io, _| hw.audio.state(io));
    io.section(*b"CART", 1, |io, _| state_cart(&mut hw.cart, io));
}

impl WonderSwan {
    fn visit_state(&mut self, io: &mut StateIo) {
        io.section(*b"CPU ", 1, |io, _| self.cpu.state(io));
        state_hw(&mut self.hw, io);
    }

    /// Serialize the full mutable machine state into a checksummed `forge-state` blob.
    pub fn save_state(&mut self) -> Vec<u8> {
        self.hw.flush_audio();
        self.hw.flush_rtc();
        let mut io = StateIo::save();
        self.visit_state(&mut io);
        forge_state::pack(EMULATOR_ID, &self.rom_sha1, &io.into_bytes())
    }

    /// Restore machine state from a `forge-state` blob without mutating `self` on failure.
    pub fn load_state(&mut self, bytes: &[u8]) -> Result<(), String> {
        let payload = forge_state::unpack(bytes, EMULATOR_ID, &self.rom_sha1)?;
        forge_state::check(payload)?;
        let mut candidate = self.clone();
        let mut io = StateIo::load(payload.to_vec());
        candidate.visit_state(&mut io);
        if let Some(err) = io.failed() {
            return Err(err.to_owned());
        }
        // Validate invariants that could otherwise panic on malformed states.
        if candidate.hw.display.framebuffer.len()
            != crate::display::SCREEN_WIDTH * crate::display::SCREEN_HEIGHT * 4
        {
            return Err("invalid framebuffer size in savestate".into());
        }
        if candidate.hw.display.lcd_vtotal < 144 {
            candidate.hw.display.lcd_vtotal = 144;
        }
        candidate.cpu.clear_prefetch();
        candidate.hw.cart.rebuild_seg_table();
        candidate.hw.display.invalidate_palettes();
        candidate.hw.display.rebuild_oam_cache();
        candidate.hw.audio.invalidate_cache();
        candidate.hw.audio_pending = 0;
        candidate.hw.rtc_pending = 0;
        *self = candidate;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Input;

    fn test_rom() -> Vec<u8> {
        let mut rom = vec![0x90; 65_536];
        // Simple loop incrementing AX and writing to RAM[0x0100].
        let code: &[u8] = &[
            0x31, 0xC0, // XOR AX, AX
            0x8E, 0xD8, // MOV DS, AX
            0x40, // INC AX
            0xA3, 0x00, 0x01, // MOV [0x0100], AX
            0xEB, 0xFA, // JMP -6
        ];
        rom[0..code.len()].copy_from_slice(code);
        let f = 0xFFF0;
        rom[f..f + 5].copy_from_slice(&[0xEA, 0x00, 0x00, 0x00, 0xF0]);
        rom[f + 7] = 0x01;
        rom
    }

    #[test]
    fn savestate_round_trip_produces_identical_future_frames() {
        let rom = test_rom();
        let mut a = WonderSwan::load(&rom).unwrap();
        for _ in 0..4 {
            a.run_frame(Input::NONE);
        }
        let saved = a.save_state();

        let mut b = WonderSwan::load(&rom).unwrap();
        b.load_state(&saved).unwrap();

        for _ in 0..5 {
            a.run_frame(Input::NONE);
            b.run_frame(Input::NONE);
        }
        assert_eq!(a.cpu, b.cpu);
        assert_eq!(a.ram_hash(), b.ram_hash());
        assert_eq!(a.framebuffer(), b.framebuffer());
        assert_eq!(a.audio(), b.audio());
    }

    #[test]
    fn savestate_layout_probe_is_pinned() {
        let rom = test_rom();
        let mut ws = WonderSwan::load(&rom).unwrap();
        let mut probe = StateIo::probe();
        ws.visit_state(&mut probe);
        assert!(probe.failed().is_none());
        let shape = probe.shape().to_owned();
        assert!(shape.starts_with("CPU v1{"));
        assert!(shape.contains("SYS v1{"));
        assert!(shape.contains("DISP v1{") || shape.contains("DISPv1{"));
        assert!(shape.contains("AUDIv1{"));
        assert!(shape.contains("CARTv1{"));
    }

    #[test]
    fn damaged_savestate_fails_without_modifying_console() {
        let rom = test_rom();
        let mut ws = WonderSwan::load(&rom).unwrap();
        ws.run_frame(Input::NONE);
        let before_cpu = ws.cpu.clone();
        let mut bad = ws.save_state();
        let last = bad.len() - 1;
        bad[last] ^= 0xFF;
        assert!(ws.load_state(&bad).is_err());
        assert_eq!(ws.cpu, before_cpu);
    }
}
