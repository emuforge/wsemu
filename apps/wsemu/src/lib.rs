//! wsemu's standalone mode. The app is forge's: this describes the Bandai
//! WonderSwan / WonderSwan Color and joins its core to it.
#![deny(unsafe_code)]

use std::path::Path;

use forge_app::files;
use forge_app::screen::Screen;
use forge_app::standalone::{
    Button, Console, Core, Emulator, Input, Opens, PLAYERS, Setting, Start, Values,
};
use wsemu_core::input::button as ws_btn;
use wsemu_core::{Input as Held, Model, Orientation, SCREEN_HEIGHT, SCREEN_WIDTH, WonderSwan};

const fn button(name: &'static str, pad: &'static str) -> Button {
    Button { name, pad }
}

/// Cartridge extensions recognised on disk and inside `.zip` archives.
const EXTENSIONS: &[&str] = &["ws", "wsc"];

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

static SETTINGS: [Setting; 2] = [
    Setting {
        name: "orientation",
        label: "Orientation",
        values: Values::Choice(&["Auto", "Horizontal", "Vertical (90° CCW)"]),
        default: 0,
        at_reset: false,
        on_controls: false,
        excludes: "",
    },
    Setting {
        name: "model",
        label: "Console Model",
        values: Values::Choice(&["Auto", "WonderSwan (Mono)", "WonderSwan Color"]),
        default: 0,
        at_reset: true,
        on_controls: false,
        excludes: "",
    },
];

/// What `forge-app` runs.
pub static EMULATOR: Emulator = Emulator {
    name: "wsemu",
    version: env!("CARGO_PKG_VERSION"),
    commit: option_env!("EMUFORGE_BUILD_COMMIT"),
    files: &["ws", "wsc", "zip"],
    buttons: &BUTTONS,
    own_screen: true,
    settings: &SETTINGS,
    help: "\
D-pad or left stick: X1–X4 (Horizontal) / Y1–Y4 (Vertical)
East / South / North / West: A, B, Y1, Y3 (Horizontal) / X3, X4, X2, X1 (Vertical)
R1 / L1 / Start: Y2, Y4 (Horizontal) or A, B (Vertical) and Start",
    load: |game, start| Ok(Box::new(Game::load(game, start)?)),
};

struct Game {
    console: WonderSwan,
    data: Vec<u8>,
    orientation_setting: i32,
    model_setting: i32,
}

impl Game {
    fn open(path: &Path, start: &Start) -> Result<Box<dyn Console>, String> {
        let game = files::read_game(path, EXTENSIONS)?;
        Ok(Box::new(Self::load(&game, start)?))
    }

    fn model_from(setting: i32) -> Model {
        match setting {
            1 => Model::WonderSwan,
            2 => Model::WonderSwanColor,
            _ => Model::Auto,
        }
    }

    fn load(game: &[u8], start: &Start) -> Result<Self, String> {
        let settings = start.settings();
        let orientation_setting = settings.first().copied().unwrap_or(0);
        let model_setting = settings.get(1).copied().unwrap_or(0);
        let mut console = WonderSwan::load_with_model(game, Self::model_from(model_setting))
            .map_err(|e| e.to_string())?;
        if let Some(saved) = start.battery(game)? {
            console.load_save(&saved);
        }
        Ok(Self { console, data: game.to_vec(), orientation_setting, model_setting })
    }

    fn active_orientation(&self) -> Orientation {
        match self.orientation_setting {
            1 => Orientation::Horizontal,
            2 => Orientation::Vertical,
            _ => self.console.orientation(),
        }
    }
}

impl Console for Game {
    fn data(&self) -> Vec<u8> {
        self.data.clone()
    }

    fn about(&self) -> (&'static str, String) {
        let hw = if self.console.is_color_hardware() { "WonderSwan Color" } else { "WonderSwan" };
        let orient = match self.active_orientation() {
            Orientation::Horizontal => "horizontal",
            Orientation::Vertical => "vertical",
        };
        ("System", format!("Bandai {hw} ({orient})"))
    }

    fn step(&mut self, input: &[Input; PLAYERS]) -> Result<(), String> {
        let raw = input[0].buttons;
        let table = match self.active_orientation() {
            Orientation::Horizontal => &HORIZ_BITS,
            Orientation::Vertical => &VERT_BITS,
        };
        let bits = table
            .iter()
            .enumerate()
            .fold(0u16, |all, (i, &bit)| if raw & (1 << i) != 0 { all | bit } else { all });
        self.console.run_frame(Held { bits });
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
            self.console = next;
        } else {
            self.console.reset();
        }
        true
    }

    fn present(&mut self, screen: &mut Screen<'_>) -> Result<(), String> {
        let orient = self.active_orientation();
        let (w, h) = WonderSwan::dimensions(orient);
        let into = screen.pixels(w, h);
        self.console.write_picture_rgba(orient, into);
        Ok(())
    }

    fn square(&self) -> f64 {
        match self.active_orientation() {
            Orientation::Horizontal => SCREEN_WIDTH as f64 / SCREEN_HEIGHT as f64,
            Orientation::Vertical => SCREEN_HEIGHT as f64 / SCREEN_WIDTH as f64,
        }
    }

    fn sound(&self) -> &[i16] {
        self.console.audio()
    }

    fn sound_rate(&self) -> f64 {
        self.console.sound_rate()
    }

    fn frame_rate(&self) -> f64 {
        self.console.frame_rate()
    }

    fn set(&mut self, setting: usize, value: i32) {
        match setting {
            0 => self.orientation_setting = value,
            1 => self.model_setting = value,
            _ => {}
        }
    }

    fn save_state(&mut self) -> Vec<u8> {
        self.console.save_state()
    }

    fn load_state(&mut self, state: &[u8]) -> Result<(), String> {
        self.console.load_state(state)
    }

    fn battery(&self) -> Option<&[u8]> {
        let data = self.console.save_data();
        if data.is_empty() { None } else { Some(data) }
    }
}

/// The core as a front end takes it.
pub static CORE: Core = Core { emulator: &EMULATOR, opens: Opens::Paths(Game::open) };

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
    forge_app::standalone::main_with_paths(&EMULATOR, Game::open)
}

/// Android entry point.
#[cfg(all(target_os = "android", feature = "activity"))]
#[allow(unsafe_code, reason = "the activity finds the app by this name")]
#[unsafe(no_mangle)]
fn android_main(app: forge_app::standalone::AndroidApp) {
    forge_app::standalone::android_main_with_paths(&EMULATOR, Game::open, app);
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
