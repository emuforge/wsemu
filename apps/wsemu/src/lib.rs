//! wsemu's standalone mode. The app is forge's: this describes the Bandai
//! WonderSwan / WonderSwan Color and joins its core to it.
#![deny(unsafe_code)]

use forge_app::screen::Screen;
use forge_app::standalone::{
    Button, Console, Core, Emulator, Input, Opens, PLAYERS, Setting, Start, Values,
};
#[cfg(feature = "lcd")]
use forge_extra_lcd::{BLEND_CHOICES, BlendMode, ColorProfile, FrameBlender, LcdColorCorrector};
use wsemu_core::input::button as ws_btn;
use wsemu_core::{Input as Held, Model, Orientation, SCREEN_HEIGHT, SCREEN_WIDTH, WonderSwan};

const fn button(name: &'static str, pad: &'static str) -> Button {
    Button { name, pad }
}

/// All 11 physical WonderSwan controls mapped onto emuforge's standard gamepad layout.
static BUTTONS: [Button; 11] = [
    button("x1 (up)", "up"),
    button("x2 (right)", "right"),
    button("x3 (down)", "down"),
    button("x4 (left)", "left"),
    button("a", "east"),
    button("b", "south"),
    button("start", "start"),
    button("y1", "north"),
    button("y2", "r1"),
    button("y3", "west"),
    button("y4", "l1"),
];

const HORIZ_BITS: [u16; 11] = [
    ws_btn::X1,
    ws_btn::X2,
    ws_btn::X3,
    ws_btn::X4,
    ws_btn::A,
    ws_btn::B,
    ws_btn::START,
    ws_btn::Y1,
    ws_btn::Y2,
    ws_btn::Y3,
    ws_btn::Y4,
];

/// In vertical orientation (rotated 90° CCW), the left-hand `Y` cluster sits under
/// the D-pad (`Y2` = up, `Y3` = right, `Y4` = down, `Y1` = left), the right-hand `X`
/// cluster sits under the four face buttons by position (`X2` = north, `X3` = east,
/// `X4` = south, `X1` = west), and `A`/`B` (at the top of the rotated handheld) move
/// to `r1`/`l1`.
const VERT_BITS: [u16; 11] = [
    ws_btn::Y2,
    ws_btn::Y3,
    ws_btn::Y4,
    ws_btn::Y1,
    ws_btn::X3,
    ws_btn::X4,
    ws_btn::START,
    ws_btn::X2,
    ws_btn::A,
    ws_btn::X1,
    ws_btn::B,
];

const fn setting(
    name: &'static str,
    label: &'static str,
    values: Values,
    default: i32,
    at_reset: bool,
) -> Setting {
    Setting {
        name,
        label,
        values,
        default,
        at_reset,
        on_controls: false,
        excludes: "",
        per_game: false,
    }
}

/// Height in pixels of the optional hardware LCD status indicator strip.
#[cfg(feature = "lcd_icons")]
const LCD_ICON_STRIP_HEIGHT: u32 = 8;

/// Flat player-first settings list (most-used at the top, hardware/audio options below).
const SETTINGS: &[Setting] = &[
    setting(
        "orientation",
        "Orientation",
        Values::Choice(&["Auto", "Horizontal", "Vertical (90° CCW)"]),
        0,
        false,
    ),
    setting("rotate_controls", "Auto-Rotate Controls", Values::Toggle, 1, false),
    setting(
        "model",
        "Console Model",
        Values::Choice(&["Auto", "WonderSwan (Mono)", "WonderSwan Color", "SwanCrystal"]),
        0,
        true,
    ),
    #[cfg(feature = "lcd")]
    setting(
        "color_correction",
        "LCD Color Correction",
        Values::Choice(ColorProfile::WONDERSWAN_CHOICES),
        0,
        false,
    ),
    #[cfg(feature = "lcd")]
    setting("frame_blending", "Frame Blending", Values::Choice(BLEND_CHOICES), 0, false),
    #[cfg(feature = "palettes")]
    setting(
        "mono_palette",
        "Monochrome Palette",
        Values::Choice(&[
            "Greyscale",
            "WonderSwan",
            "WonderSwan Color",
            "SwanCrystal",
            "GB DMG",
            "GB Pocket",
            "Virtual Boy",
        ]),
        0,
        false,
    ),
    #[cfg(feature = "lcd_icons")]
    setting("lcd_icons", "LCD Status Icons", Values::Toggle, 0, false),
    setting(
        "audio_output",
        "Audio Output",
        Values::Choice(&["Headphones (Stereo)", "Speaker (Mono)"]),
        0,
        false,
    ),
    #[cfg(feature = "audio_filter")]
    setting("audio_lowpass", "Audio Low-Pass Filter", Values::Toggle, 0, false),
    setting("language", "System Language", Values::Choice(&["English", "Japanese"]), 0, false),
];

fn setting_value(values: &[i32], name: &str) -> i32 {
    SETTINGS
        .iter()
        .position(|s| s.name == name)
        .and_then(|idx| values.get(idx).copied())
        .unwrap_or_else(|| SETTINGS.iter().find(|s| s.name == name).map_or(0, |s| s.default))
}

#[cfg(feature = "palettes")]
const fn mono_palette_endpoints(index: i32) -> Option<([u8; 3], [u8; 3])> {
    match index {
        1 => Some(([0x1C, 0x26, 0x1A], [0xC8, 0xD2, 0xB4])), // WonderSwan FSTN
        2 => Some(([0x1A, 0x20, 0x1E], [0xD6, 0xDC, 0xCC])), // WonderSwan Color
        3 => Some(([0x10, 0x14, 0x18], [0xEC, 0xF0, 0xEA])), // SwanCrystal
        4 => Some(([0x0F, 0x38, 0x0F], [0x9B, 0xBC, 0x0F])), // GB DMG
        5 => Some(([0x18, 0x22, 0x1C], [0xC4, 0xCF, 0xA1])), // GB Pocket
        6 => Some(([0x18, 0x00, 0x00], [0xFF, 0x1E, 0x1E])), // Virtual Boy
        _ => None,
    }
}

#[cfg(feature = "palettes")]
fn apply_mono_palette(rgba: &mut [u8], palette_index: i32) {
    let Some((dark, light)) = mono_palette_endpoints(palette_index) else {
        return;
    };
    let dr = i32::from(light[0]) - i32::from(dark[0]);
    let dg = i32::from(light[1]) - i32::from(dark[1]);
    let db = i32::from(light[2]) - i32::from(dark[2]);
    for px in rgba.as_chunks_mut::<4>().0 {
        let luma = i32::from(px[0]);
        px[0] = (i32::from(dark[0]) + (dr * luma + 127) / 255) as u8;
        px[1] = (i32::from(dark[1]) + (dg * luma + 127) / 255) as u8;
        px[2] = (i32::from(dark[2]) + (db * luma + 127) / 255) as u8;
        px[3] = 0xFF;
    }
}

/// Draws a subtle 8px hardware LCD status icon strip (port `0x15` bits 0..=5 + headphones).
#[cfg(feature = "lcd_icons")]
fn draw_lcd_icon_strip(strip: &mut [u8], width: usize, lcd_icons: u8, headphones: bool) {
    const BG: [u8; 4] = [0x14, 0x18, 0x16, 0xFF];
    const DIM: [u8; 4] = [0x2C, 0x34, 0x30, 0xFF];
    const LIT: [u8; 4] = [0xC8, 0xDC, 0xCC, 0xFF];
    // 7 small 5x5 glyphs: Sleep, Vertical, Horizontal, Aux1, Aux2, Aux3, Headphones.
    const GLYPHS: [[u8; 5]; 7] = [
        [0b11110, 0b00010, 0b00100, 0b01000, 0b11110], // Sleep (Z)
        [0b01110, 0b01010, 0b01010, 0b01010, 0b01110], // Vertical
        [0b00000, 0b11111, 0b10001, 0b11111, 0b00000], // Horizontal
        [0b00100, 0b01110, 0b11111, 0b01110, 0b00100], // Aux 1 (diamond)
        [0b01110, 0b11111, 0b11111, 0b11111, 0b01110], // Aux 2 (circle)
        [0b00100, 0b01110, 0b01110, 0b11111, 0b11111], // Aux 3 (triangle)
        [0b01110, 0b10001, 0b10001, 0b11011, 0b11011], // Headphones
    ];

    for px in strip.as_chunks_mut::<4>().0 {
        *px = BG;
    }
    let states = [
        lcd_icons & 0x01 != 0,
        lcd_icons & 0x02 != 0,
        lcd_icons & 0x04 != 0,
        lcd_icons & 0x08 != 0,
        lcd_icons & 0x10 != 0,
        lcd_icons & 0x20 != 0,
        headphones,
    ];
    let slot_w = width / GLYPHS.len();
    for (idx, (glyph, active)) in GLYPHS.iter().zip(states).enumerate() {
        let color = if active { LIT } else { DIM };
        let origin_x = idx * slot_w + slot_w.saturating_sub(5) / 2;
        for (gy, &bits) in glyph.iter().enumerate() {
            let y = gy + 2;
            if y >= LCD_ICON_STRIP_HEIGHT as usize {
                continue;
            }
            for gx in 0..5 {
                if (bits & (1 << (4 - gx))) != 0 {
                    let x = origin_x + gx;
                    if x < width {
                        let off = (y * width + x) * 4;
                        if off + 4 <= strip.len() {
                            strip[off..off + 4].copy_from_slice(&color);
                        }
                    }
                }
            }
        }
    }
}

fn process_audio(
    src: &[i16],
    dst: &mut Vec<i16>,
    mono: bool,
    #[cfg(feature = "audio_filter")] lowpass: bool,
    #[cfg(feature = "audio_filter")] prev: &mut [i32; 2],
) {
    dst.clear();
    dst.extend_from_slice(src);
    if mono {
        for pair in dst.as_chunks_mut::<2>().0 {
            let m = ((i32::from(pair[0]) + i32::from(pair[1])) >> 1) as i16;
            pair[0] = m;
            pair[1] = m;
        }
    }
    #[cfg(feature = "audio_filter")]
    if lowpass {
        for pair in dst.as_chunks_mut::<2>().0 {
            let l = i32::from(pair[0]);
            let r = i32::from(pair[1]);
            prev[0] += ((l - prev[0]) * 3) >> 3;
            prev[1] += ((r - prev[1]) * 3) >> 3;
            pair[0] = prev[0].clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
            pair[1] = prev[1].clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        }
    }
}

/// What `forge-app` runs.
pub static EMULATOR: Emulator = Emulator {
    name: "wsemu",
    version: env!("CARGO_PKG_VERSION"),
    commit: option_env!("EMUFORGE_BUILD_COMMIT"),
    files: &["ws", "wsc"],
    buttons: &BUTTONS,
    own_screen: true,
    settings: SETTINGS,
    help: "\
D-pad or left stick: X1-X4 (Horizontal) / Y1-Y4 (Vertical)
East / South / North / West: A, B, Y1, Y3 (Horizontal) / X3, X4, X2, X1 (Vertical)
R1 / L1 / Start: Y2, Y4 (Horizontal) or A, B (Vertical) and Start",
    load: |game, start| Ok(Box::new(Game::load(game, start)?)),
};

struct Game {
    console: WonderSwan,
    data: Vec<u8>,
    orientation_setting: i32,
    rotate_controls: bool,
    model_setting: i32,
    audio_mono: bool,
    language_japanese: bool,
    sound: Vec<i16>,
    #[cfg(feature = "lcd")]
    color_corrector: LcdColorCorrector,
    #[cfg(feature = "lcd")]
    blend_mode: BlendMode,
    #[cfg(feature = "lcd")]
    blender: FrameBlender,
    #[cfg(feature = "palettes")]
    mono_palette: i32,
    #[cfg(feature = "audio_filter")]
    audio_lowpass: bool,
    #[cfg(feature = "audio_filter")]
    lowpass_prev: [i32; 2],
    #[cfg(feature = "lcd_icons")]
    show_lcd_icons: bool,
}

impl Game {
    fn model_from(setting: i32) -> Model {
        match setting {
            1 => Model::WonderSwan,
            2 => Model::WonderSwanColor,
            3 => Model::SwanCrystal,
            _ => Model::Auto,
        }
    }

    fn load(game: &[u8], start: &Start) -> Result<Self, String> {
        let settings = start.settings();
        let orientation_setting = setting_value(settings, "orientation");
        let rotate_controls = setting_value(settings, "rotate_controls") != 0;
        let model_setting = setting_value(settings, "model");
        let audio_mono = setting_value(settings, "audio_output") == 1;
        let language_japanese = setting_value(settings, "language") == 1;

        let mut console = WonderSwan::load_with_model(game, Self::model_from(model_setting))
            .map_err(|e| e.to_string())?;
        console.set_headphones_connected(!audio_mono);
        console.set_language_japanese(language_japanese);
        if let Some(saved) = start.battery(game)? {
            console.load_save(&saved);
        }
        Ok(Self {
            console,
            data: game.to_vec(),
            orientation_setting,
            rotate_controls,
            model_setting,
            audio_mono,
            language_japanese,
            sound: Vec::new(),
            #[cfg(feature = "lcd")]
            color_corrector: LcdColorCorrector::with_settings(
                ColorProfile::from_wonderswan_index(
                    setting_value(settings, "color_correction").max(0) as usize,
                ),
                0,
            ),
            #[cfg(feature = "lcd")]
            blend_mode: BlendMode::from_blend_index(
                setting_value(settings, "frame_blending").max(0) as usize,
            ),
            #[cfg(feature = "lcd")]
            blender: FrameBlender::new(),
            #[cfg(feature = "palettes")]
            mono_palette: setting_value(settings, "mono_palette"),
            #[cfg(feature = "audio_filter")]
            audio_lowpass: setting_value(settings, "audio_lowpass") != 0,
            #[cfg(feature = "audio_filter")]
            lowpass_prev: [0; 2],
            #[cfg(feature = "lcd_icons")]
            show_lcd_icons: setting_value(settings, "lcd_icons") != 0,
        })
    }

    fn active_orientation(&self) -> Orientation {
        match self.orientation_setting {
            1 => Orientation::Horizontal,
            2 => Orientation::Vertical,
            _ => self.console.orientation(),
        }
    }

    fn audio_transformed(&self) -> bool {
        #[cfg(feature = "audio_filter")]
        {
            self.audio_mono || self.audio_lowpass
        }
        #[cfg(not(feature = "audio_filter"))]
        {
            self.audio_mono
        }
    }
}

impl Console for Game {
    fn data(&self) -> Vec<u8> {
        self.data.clone()
    }

    fn about(&self) -> (&'static str, String) {
        let hw = match self.console.model {
            Model::SwanCrystal => "SwanCrystal",
            _ if self.console.is_color_hardware() => "WonderSwan Color",
            _ => "WonderSwan",
        };
        let orient = match self.active_orientation() {
            Orientation::Horizontal => "horizontal",
            Orientation::Vertical => "vertical",
        };
        ("System", format!("Bandai {hw} ({orient})"))
    }

    fn step(&mut self, input: &[Input; PLAYERS]) -> Result<(), String> {
        let raw = input[0].buttons;
        let table = if self.rotate_controls && self.active_orientation() == Orientation::Vertical {
            &VERT_BITS
        } else {
            &HORIZ_BITS
        };
        let bits = table
            .iter()
            .enumerate()
            .fold(0u16, |all, (i, &bit)| if raw & (1 << i) != 0 { all | bit } else { all });
        self.console.run_frame(Held { bits });
        if self.audio_transformed() {
            process_audio(
                self.console.audio(),
                &mut self.sound,
                self.audio_mono,
                #[cfg(feature = "audio_filter")]
                self.audio_lowpass,
                #[cfg(feature = "audio_filter")]
                &mut self.lowpass_prev,
            );
        }
        Ok(())
    }

    fn reset(&mut self) -> bool {
        let save = self.console.save_data().to_vec();
        if let Ok(mut next) =
            WonderSwan::load_with_model(&self.data, Self::model_from(self.model_setting))
        {
            if !save.is_empty() {
                next.load_save(&save);
            }
            next.set_headphones_connected(!self.audio_mono);
            next.set_language_japanese(self.language_japanese);
            self.console = next;
        } else {
            self.console.reset();
        }
        #[cfg(feature = "lcd")]
        self.blender.reset();
        #[cfg(feature = "audio_filter")]
        {
            self.lowpass_prev = [0; 2];
        }
        true
    }

    fn present(&mut self, screen: &mut Screen<'_>) -> Result<(), String> {
        let orient = self.active_orientation();
        let (w, h) = WonderSwan::dimensions(orient);
        #[cfg(feature = "lcd_icons")]
        let out_h = if self.show_lcd_icons { h + LCD_ICON_STRIP_HEIGHT } else { h };
        #[cfg(not(feature = "lcd_icons"))]
        let out_h = h;

        let into = screen.pixels(w, out_h);
        let frame_bytes = (w as usize) * (h as usize) * 4;
        let game_area = &mut into[..frame_bytes];
        self.console.write_picture_rgba(orient, game_area);

        #[cfg(feature = "palettes")]
        if self.mono_palette != 0 && !self.console.hw.display.is_color_mode() {
            apply_mono_palette(game_area, self.mono_palette);
        }
        #[cfg(feature = "lcd")]
        {
            self.blender.apply_rgba(game_area, self.blend_mode);
            self.color_corrector.apply_rgba(game_area);
        }
        #[cfg(feature = "lcd_icons")]
        if self.show_lcd_icons {
            draw_lcd_icon_strip(
                &mut into[frame_bytes..],
                w as usize,
                self.console.hw.display.lcd_icons,
                !self.audio_mono,
            );
        }
        Ok(())
    }

    fn square(&self) -> f64 {
        let (w, h) = match self.active_orientation() {
            Orientation::Horizontal => (SCREEN_WIDTH as u32, SCREEN_HEIGHT as u32),
            Orientation::Vertical => (SCREEN_HEIGHT as u32, SCREEN_WIDTH as u32),
        };
        #[cfg(feature = "lcd_icons")]
        let h = if self.show_lcd_icons { h + LCD_ICON_STRIP_HEIGHT } else { h };
        f64::from(w) / f64::from(h)
    }

    fn sound(&self) -> &[i16] {
        if self.audio_transformed() { &self.sound } else { self.console.audio() }
    }

    fn sound_rate(&self) -> f64 {
        self.console.sound_rate()
    }

    fn frame_rate(&self) -> f64 {
        self.console.frame_rate()
    }

    fn set(&mut self, setting: usize, value: i32) {
        let Some(def) = SETTINGS.get(setting) else {
            return;
        };
        match def.name {
            "orientation" => {
                if self.orientation_setting != value {
                    self.orientation_setting = value;
                    #[cfg(feature = "lcd")]
                    self.blender.reset();
                }
            }
            "rotate_controls" => self.rotate_controls = value != 0,
            "model" => self.model_setting = value,
            "audio_output" => {
                self.audio_mono = value == 1;
                self.console.set_headphones_connected(!self.audio_mono);
            }
            "language" => {
                self.language_japanese = value == 1;
                self.console.set_language_japanese(self.language_japanese);
            }
            #[cfg(feature = "lcd")]
            "color_correction" => {
                self.color_corrector
                    .set_profile(ColorProfile::from_wonderswan_index(value.max(0) as usize));
            }
            #[cfg(feature = "lcd")]
            "frame_blending" => {
                self.blend_mode = BlendMode::from_blend_index(value.max(0) as usize);
                if self.blend_mode.is_off() {
                    self.blender.reset();
                }
            }
            #[cfg(feature = "palettes")]
            "mono_palette" => self.mono_palette = value,
            #[cfg(feature = "audio_filter")]
            "audio_lowpass" => {
                self.audio_lowpass = value != 0;
                if !self.audio_lowpass {
                    self.lowpass_prev = [0; 2];
                }
            }
            #[cfg(feature = "lcd_icons")]
            "lcd_icons" => self.show_lcd_icons = value != 0,
            _ => {}
        }
    }

    fn save_state(&mut self) -> Vec<u8> {
        self.console.save_state()
    }

    fn load_state(&mut self, state: &[u8]) -> Result<(), String> {
        self.console.load_state(state)?;
        #[cfg(feature = "lcd")]
        self.blender.reset();
        #[cfg(feature = "audio_filter")]
        {
            self.lowpass_prev = [0; 2];
        }
        Ok(())
    }

    fn battery(&self) -> Option<&[u8]> {
        let data = self.console.save_data();
        if data.is_empty() { None } else { Some(data) }
    }

    fn system_ram(&mut self) -> Option<&mut [u8]> {
        let len = if self.console.is_color_hardware() { 65_536 } else { 16_384 };
        Some(&mut self.console.hw.ram[..len])
    }
}

/// The core as a front end takes it.
pub static CORE: Core = Core { emulator: &EMULATOR, opens: Opens::Files };

/// Desktop metadata (icon and desktop entry).
pub const DESKTOP: forge_app::desktop::App = forge_app::desktop::App {
    id: "wsemu",
    icon: Some(include_bytes!("../../../packaging/linux/wsemu.png")),
    entry: Some(include_str!("../../../packaging/linux/wsemu.desktop")),
};

/// Desktop standalone entry point.
#[cfg(not(target_os = "android"))]
pub fn main() -> std::process::ExitCode {
    forge_app::desktop::set(DESKTOP);
    forge_app::standalone::main(&EMULATOR)
}

/// Android entry point.
#[cfg(all(target_os = "android", feature = "activity"))]
#[allow(unsafe_code, reason = "the activity finds the app by this name")]
#[unsafe(no_mangle)]
fn android_main(app: forge_app::standalone::AndroidApp) {
    forge_app::standalone::android_main(&EMULATOR, app);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_ws_rom() -> Vec<u8> {
        let mut rom = vec![0x90u8; 65_536];
        rom[0xFFF0..0xFFF5].copy_from_slice(&[0xEA, 0x00, 0x00, 0x00, 0xF0]);
        rom[0xFFF7] = 0x01;
        rom[0] = 0xEB; // JMP -2
        rom[1] = 0xFE;
        rom
    }

    #[test]
    fn vertical_button_table_matches_90_degree_ccw_console_rotation() {
        // Rotating the WonderSwan 90° CCW places horizontal Right at Top (Up),
        // Down at Right, Left at Bottom (Down), and Up at Left. The Y diamond sits
        // under the D-pad, the X diamond sits under the four face buttons (north/east/
        // south/west = X2/X3/X4/X1), and A/B move to the top shoulders (r1/l1).
        assert_eq!(&VERT_BITS[0..4], &[ws_btn::Y2, ws_btn::Y3, ws_btn::Y4, ws_btn::Y1]);
        assert_eq!(VERT_BITS[4], ws_btn::X3); // east
        assert_eq!(VERT_BITS[5], ws_btn::X4); // south
        assert_eq!(VERT_BITS[6], ws_btn::START);
        assert_eq!(VERT_BITS[7], ws_btn::X2); // north
        assert_eq!(VERT_BITS[8], ws_btn::A); // r1
        assert_eq!(VERT_BITS[9], ws_btn::X1); // west
        assert_eq!(VERT_BITS[10], ws_btn::B); // l1
    }

    #[test]
    fn settings_defaults_and_zero_cost_when_off() {
        for s in SETTINGS {
            let expected = if s.name == "rotate_controls" { 1 } else { 0 };
            assert_eq!(s.default, expected, "unexpected default for {}", s.name);
        }
        let defaults: Vec<i32> = SETTINGS.iter().map(|s| s.default).collect();
        let start = Start::for_tests(&defaults);
        let mut game = Game::load(&minimal_ws_rom(), &start).unwrap();
        assert_eq!(game.system_ram().unwrap().len(), 65_536);
        assert!(game.rotate_controls);
        assert!(!game.audio_transformed());
        assert_eq!(Game::model_from(3), Model::SwanCrystal);

        #[cfg(feature = "lcd")]
        {
            assert!(game.color_corrector.is_off());
            assert!(!game.color_corrector.has_lut());
            assert!(game.blend_mode.is_off());
            assert!(!game.blender.has_history());
        }
        #[cfg(feature = "palettes")]
        assert_eq!(game.mono_palette, 0);
        #[cfg(feature = "lcd_icons")]
        assert!(!game.show_lcd_icons);
    }

    #[test]
    fn extras_transforms_work_when_enabled() {
        #[cfg(feature = "palettes")]
        {
            let mut px = [0u8, 0, 0, 255, 255, 255, 255, 255];
            let orig = px;
            apply_mono_palette(&mut px, 0);
            assert_eq!(px, orig);
            apply_mono_palette(&mut px, 4); // GB DMG
            assert_eq!(&px[0..4], &[0x0F, 0x38, 0x0F, 0xFF]);
            assert_eq!(&px[4..8], &[0x9B, 0xBC, 0x0F, 0xFF]);
        }

        #[cfg(feature = "lcd_icons")]
        {
            let mut strip = vec![0u8; SCREEN_WIDTH * LCD_ICON_STRIP_HEIGHT as usize * 4];
            draw_lcd_icon_strip(&mut strip, SCREEN_WIDTH, 0x05, true);
            assert!(strip.as_chunks::<4>().0.contains(&[0xC8, 0xDC, 0xCC, 0xFF]));
        }

        let src = [10_000i16, -2_000, 10_000, -2_000];
        let mut dst = Vec::new();
        #[cfg(feature = "audio_filter")]
        let mut prev = [0i32; 2];
        process_audio(
            &src,
            &mut dst,
            true,
            #[cfg(feature = "audio_filter")]
            false,
            #[cfg(feature = "audio_filter")]
            &mut prev,
        );
        assert_eq!(dst, [4_000, 4_000, 4_000, 4_000]);
    }
}
