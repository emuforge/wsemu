//! Developer CLI for `wsemu`: runs WonderSwan and WonderSwan Color ROMs
//! headless, checks determinism (`verify`) and savestate reloads (`reload`),
//! times the core (`run` / `core`), inspects hardware state (`diag`), and dumps
//! PPM screenshots (`shot`) or WAV audio (`wav`).
#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use forge_app::files;
use wsemu_core::cpu::seg;
use wsemu_core::input::button as ws_btn;
use wsemu_core::{Input, WonderSwan};

const EXTENSIONS: &[&str] = &["ws", "wsc"];

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h = 0xCBF2_9CE4_8422_2325u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

fn write_ppm(path: &Path, width: u32, height: u32, rgb: &[u8]) -> Result<(), String> {
    let mut out = format!("P6\n{width} {height}\n255\n").into_bytes();
    out.extend_from_slice(rgb);
    fs::write(path, out).map_err(|e| format!("write {}: {e}", path.display()))
}

fn write_wav(path: &Path, sample_rate: u32, samples: &[i16]) -> Result<(), String> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let byte_rate = sample_rate * 4;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    fs::write(path, out).map_err(|e| format!("write {}: {e}", path.display()))
}

fn unique_colors(rgba: &[u8]) -> usize {
    let mut colors: Vec<[u8; 3]> =
        rgba.as_chunks::<4>().0.iter().map(|p| [p[0], p[1], p[2]]).collect();
    colors.sort_unstable();
    colors.dedup();
    colors.len()
}

fn script_input(frame: usize) -> Input {
    match frame {
        90..=92 | 210..=212 => Input { bits: ws_btn::START },
        150..=152 | 270..=272 => Input { bits: ws_btn::A },
        _ => Input::NONE,
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: wsemu-dev <run|core|verify|reload|shot|diag|wav> <rom> [frames] [out]");
        return ExitCode::from(2);
    }

    let cmd = args[0].as_str();
    let rom_path = Path::new(&args[1]);
    let frames: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(180);

    let data = match files::read_game(rom_path, EXTENSIONS) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("error reading {}: {e}", rom_path.display());
            return ExitCode::FAILURE;
        }
    };

    match cmd {
        "run" | "core" => {
            let mut ws = match WonderSwan::load(&data) {
                Ok(w) => w,
                Err(e) => {
                    eprintln!("load error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let t0 = Instant::now();
            let mut pic_hash = 0u64;
            let mut snd_hash = 0u64;
            let mut peak = 0i32;
            for f in 0..frames {
                ws.run_frame(script_input(f));
                pic_hash ^= fnv1a(ws.framebuffer()).rotate_left((f % 63) as u32);
                let audio_bytes: Vec<u8> =
                    ws.audio().iter().flat_map(|s| s.to_le_bytes()).collect();
                snd_hash ^= fnv1a(&audio_bytes).rotate_left((f % 63) as u32);
                for &s in ws.audio() {
                    peak = peak.max(i32::from(s).abs());
                }
            }
            let elapsed = t0.elapsed();
            let us = elapsed.as_secs_f64() * 1e6 / frames.max(1) as f64;
            let colors = unique_colors(ws.framebuffer());
            println!(
                "ok color={} orient={:?} cs:ip={:04X}:{:04X} frames={} colors={} disp={:02X} vmode={:?} peak={} us={:.1} pic={:016x} snd={:016x} ram={:016x}",
                ws.is_color_hardware(),
                ws.orientation(),
                ws.cpu.sreg[seg::CS],
                ws.cpu.ip,
                frames,
                colors,
                ws.hw.display.disp_ctrl,
                ws.hw.display.video_mode(),
                peak,
                us,
                pic_hash,
                snd_hash,
                ws.ram_hash(),
            );
            ExitCode::SUCCESS
        }
        "verify" => {
            let mut a = WonderSwan::load(&data).expect("load a");
            let mut b = WonderSwan::load(&data).expect("load b");
            for f in 0..frames {
                let inp = script_input(f);
                a.run_frame(inp);
                b.run_frame(inp);
                if a.ram_hash() != b.ram_hash()
                    || a.framebuffer() != b.framebuffer()
                    || a.audio() != b.audio()
                {
                    eprintln!("non-deterministic at frame {f}");
                    return ExitCode::FAILURE;
                }
            }
            println!("verify ok: {frames} frames identical");
            ExitCode::SUCCESS
        }
        "reload" => {
            let mut a = WonderSwan::load(&data).expect("load a");
            let mut b = WonderSwan::load(&data).expect("load b");
            let half = frames / 2;
            for f in 0..half {
                a.run_frame(script_input(f));
            }
            let state = a.save_state();
            if let Err(e) = b.load_state(&state) {
                eprintln!("reload failed: {e}");
                return ExitCode::FAILURE;
            }
            for f in half..frames {
                let inp = script_input(f);
                a.run_frame(inp);
                b.run_frame(inp);
                if a.ram_hash() != b.ram_hash()
                    || a.framebuffer() != b.framebuffer()
                    || a.audio() != b.audio()
                {
                    eprintln!("reload mismatch at frame {f}");
                    return ExitCode::FAILURE;
                }
            }
            println!("reload ok: {frames} frames matched after reload at frame {half}");
            ExitCode::SUCCESS
        }
        "shot" => {
            let out_path = Path::new(args.get(3).map_or("shot.ppm", String::as_str));
            let mut ws = WonderSwan::load(&data).expect("load");
            for f in 0..frames {
                ws.run_frame(script_input(f));
            }
            let orient = ws.orientation();
            let (w, h, rgb) = ws.picture_rgb(orient);
            if let Err(e) = write_ppm(out_path, w, h, &rgb) {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
            let colors = unique_colors(ws.framebuffer());
            println!(
                "shot {} ({w}x{h}) color={} colors={} disp={:02X} vmode={:?} cs:ip={:04X}:{:04X}",
                out_path.display(),
                ws.is_color_hardware(),
                colors,
                ws.hw.display.disp_ctrl,
                ws.hw.display.video_mode(),
                ws.cpu.sreg[seg::CS],
                ws.cpu.ip,
            );
            ExitCode::SUCCESS
        }
        "diag" => {
            let mut ws = WonderSwan::load(&data).expect("load");
            for f in 0..frames {
                ws.run_frame(script_input(f));
            }
            println!(
                "CPU CS:IP={:04X}:{:04X} SS:SP={:04X}:{:04X} DS={:04X} ES={:04X} FLAGS={:04X} HLT={}",
                ws.cpu.sreg[seg::CS],
                ws.cpu.ip,
                ws.cpu.sreg[seg::SS],
                ws.cpu.gpr[4],
                ws.cpu.sreg[seg::DS],
                ws.cpu.sreg[seg::ES],
                ws.cpu.flags,
                ws.cpu.halted,
            );
            println!(
                "IRQ base={:02X} en={:02X} st={:02X} TMR ctrl={:02X} hb={}/{} vb={}/{}",
                ws.hw.int_base,
                ws.hw.int_enable,
                ws.hw.int_status,
                ws.hw.tmr_ctrl,
                ws.hw.hblank_counter,
                ws.hw.hblank_reload,
                ws.hw.vblank_counter,
                ws.hw.vblank_reload,
            );
            println!(
                "DISP ctrl={:02X} lcd={:02X} mode={:02X} ({:?}) map={:02X} spr={:02X}/{}+{} colors={}",
                ws.hw.display.disp_ctrl,
                ws.hw.display.lcd_ctrl,
                ws.hw.display.video_mode_reg,
                ws.hw.display.video_mode(),
                ws.hw.display.map_base,
                ws.hw.display.spr_base,
                ws.hw.display.spr_first,
                ws.hw.display.spr_count,
                unique_colors(ws.framebuffer()),
            );
            println!(
                "CART lin={:04X} sram={:04X} rom0={:04X} rom1={:04X} save={:?} rtc={}",
                ws.hw.cart.bank_linear,
                ws.hw.cart.bank_sram,
                ws.hw.cart.bank_rom0,
                ws.hw.cart.bank_rom1,
                ws.hw.cart.header.save_kind,
                ws.hw.cart.header.has_rtc,
            );
            ExitCode::SUCCESS
        }
        "wav" => {
            let out_path = Path::new(args.get(3).map_or("out.wav", String::as_str));
            let mut ws = WonderSwan::load(&data).expect("load");
            let mut pcm = Vec::with_capacity(frames * 1400);
            for f in 0..frames {
                ws.run_frame(script_input(f));
                pcm.extend_from_slice(ws.audio());
            }
            if let Err(e) = write_wav(out_path, ws.sound_rate() as u32, &pcm) {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
            let peak = pcm.iter().map(|&s| i32::from(s).abs()).max().unwrap_or(0);
            println!("wav {} samples={} peak={peak}", out_path.display(), pcm.len() / 2);
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("unknown subcommand: {cmd}");
            ExitCode::from(2)
        }
    }
}
