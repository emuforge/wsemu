//! The wsemu compatibility lab: forge's lab of stepped consoles for Bandai WonderSwan.
#![forbid(unsafe_code)]

use std::path::Path;
use std::process::ExitCode;

use forge_app::files;
use forge_sweep::serde_json::json;
use forge_sweep::{Buttons, Lab, Machine, NotStarted, Notes, Picture};
use wsemu_core::input::button as ws_btn;
use wsemu_core::{Input, Orientation, WonderSwan, sha1_hex};

/// Cartridge file extensions recognised on disk and inside `.zip` archives.
const GAMES: &[&str] = &["ws", "wsc"];

static LAB: Lab = Lab {
    emulator: "wsemu",
    system: "ws",
    commit: env!("LAB_COMMIT"),
    games: include_str!("../games.tsv"),
    kinds: GAMES,
    identify,
    start,
};

fn identify(path: &Path) -> Result<String, String> {
    Ok(sha1_hex(&files::read_game(path, GAMES)?))
}

fn start(path: &Path) -> Result<Box<dyn Machine>, NotStarted> {
    let game = files::read_game(path, GAMES).map_err(|_| NotStarted::File)?;
    let console = WonderSwan::load(&game).map_err(|e| NotStarted::Game(e.to_string()))?;
    Ok(Box::new(Console { console }))
}

struct Console {
    console: WonderSwan,
}

fn held(buttons: Buttons, orientation: Orientation) -> Input {
    let Buttons { start, yes, no, right, left, up, down } = buttons;
    let dirs = match orientation {
        Orientation::Horizontal => {
            [(up, ws_btn::X1), (right, ws_btn::X2), (down, ws_btn::X3), (left, ws_btn::X4)]
        }
        Orientation::Vertical => {
            [(up, ws_btn::Y2), (right, ws_btn::Y3), (down, ws_btn::Y4), (left, ws_btn::Y1)]
        }
    };
    let mut bits = 0u16;
    for (on, bit) in dirs {
        if on {
            bits |= bit;
        }
    }
    if start {
        bits |= ws_btn::START;
    }
    let (yes_bit, no_bit) = match orientation {
        Orientation::Horizontal => (ws_btn::A, ws_btn::B),
        Orientation::Vertical => (ws_btn::X3, ws_btn::X4),
    };
    if yes {
        bits |= yes_bit;
    }
    if no {
        bits |= no_bit;
    }
    Input { bits }
}

impl Machine for Console {
    fn rate(&self) -> f64 {
        self.console.frame_rate()
    }

    fn run_frame(&mut self, buttons: Buttons) -> Result<(), String> {
        let orientation = self.console.orientation();
        self.console.run_frame(held(buttons, orientation));
        Ok(())
    }

    fn picture(&self) -> Picture {
        let (width, height, rgb) = self.console.picture_rgb(self.console.orientation());
        Picture { width: width as usize, height: height as usize, rgb }
    }

    fn save_state(&mut self) -> Vec<u8> {
        self.console.save_state()
    }

    fn load_state(&mut self, state: &[u8]) -> Result<(), String> {
        self.console.load_state(state)
    }

    fn notes(&self) -> Option<Notes> {
        let h = self.console.header();
        let what = json!({
            "color": h.is_color,
            "orientation": format!("{:?}", self.console.orientation()),
            "save": format!("{:?}", h.save_kind),
            "rtc": h.has_rtc,
            "video_mode": format!("{:?}", self.console.hw.display.video_mode()),
            "disp_ctrl": self.console.hw.display.disp_ctrl,
        });
        Some(Notes { look: false, what })
    }
}

fn main() -> ExitCode {
    forge_sweep::main(&LAB)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_list_is_valid() {
        forge_sweep::games::check(LAB.games).unwrap();
    }

    #[test]
    fn each_button_is_its_own() {
        for orientation in [Orientation::Horizontal, Orientation::Vertical] {
            let press = |change: fn(&mut Buttons)| {
                let mut b = Buttons::default();
                change(&mut b);
                held(b, orientation)
            };
            let all = [
                press(|b| b.start = true),
                press(|b| b.yes = true),
                press(|b| b.no = true),
                press(|b| b.right = true),
                press(|b| b.left = true),
                press(|b| b.up = true),
                press(|b| b.down = true),
            ];
            let mut seen = 0u16;
            for inp in all {
                assert_eq!(inp.bits.count_ones(), 1);
                assert_eq!(seen & inp.bits, 0);
                seen |= inp.bits;
            }
            assert_eq!(seen.count_ones(), 7);
            assert_eq!(held(Buttons::default(), orientation), Input::NONE);
        }
        assert_eq!(
            held(Buttons { up: true, ..Default::default() }, Orientation::Vertical).bits,
            ws_btn::Y2
        );
        assert_eq!(
            held(Buttons { right: true, ..Default::default() }, Orientation::Vertical).bits,
            ws_btn::Y3
        );
        assert_eq!(
            held(Buttons { down: true, ..Default::default() }, Orientation::Vertical).bits,
            ws_btn::Y4
        );
        assert_eq!(
            held(Buttons { left: true, ..Default::default() }, Orientation::Vertical).bits,
            ws_btn::Y1
        );
        assert_eq!(
            held(Buttons { yes: true, ..Default::default() }, Orientation::Vertical).bits,
            ws_btn::X3
        );
        assert_eq!(
            held(Buttons { no: true, ..Default::default() }, Orientation::Vertical).bits,
            ws_btn::X4
        );
    }
}
