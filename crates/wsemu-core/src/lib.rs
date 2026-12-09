//! Bandai WonderSwan and WonderSwan Color emulator core.
#![forbid(unsafe_code)]

pub mod audio;
pub mod boot;
pub mod cartridge;
pub mod console;
pub mod cpu;
pub mod display;
pub mod eeprom;
pub mod input;
pub mod rtc;
pub mod state;

pub use cartridge::{Header, Orientation, SaveKind};
pub use console::{Model, WonderSwan, sha1_hex};
pub use display::{SCREEN_HEIGHT, SCREEN_WIDTH};
pub use input::Input;
