//! WonderSwan keypad input multiplexing (`0xB5`).
//!
//! The WonderSwan provides 11 gameplay buttons arranged for both horizontal and
//! 90°-counter-clockwise vertical play:
//! - `X1..X4`: left-lower 4-way cluster (clockwise from top in horizontal view:
//!   `X1` = up, `X2` = right, `X3` = down, `X4` = left).
//! - `Y1..Y4`: left-upper 4-way cluster (clockwise from top in horizontal view:
//!   `Y1` = up, `Y2` = right, `Y3` = down, `Y4` = left).
//! - `Start`, `A`, `B`: right-side action buttons.
//!
//! Port `0xB5` selects which group(s) to poll via bits 4..=6 (`0x10` = Y,
//! `0x20` = X, `0x40` = buttons) and reads active-high button states in bits
//! 0..=3:
//! - bit 0: `X1`, `Y1`
//! - bit 1: `X2`, `Y2`, `Start`
//! - bit 2: `X3`, `Y3`, `A`
//! - bit 3: `X4`, `Y4`, `B`
//!
//! Source: WSdev Wiki (<https://ws.nesdev.org/>), "Keypad" (`0xB5`).

/// Bit flags representing physical WonderSwan buttons.
pub mod button {
    /// X1 (horizontal up / 90°-CCW vertical left).
    pub const X1: u16 = 1 << 0;
    /// X2 (horizontal right / 90°-CCW vertical up).
    pub const X2: u16 = 1 << 1;
    /// X3 (horizontal down / 90°-CCW vertical right).
    pub const X3: u16 = 1 << 2;
    /// X4 (horizontal left / 90°-CCW vertical down).
    pub const X4: u16 = 1 << 3;
    /// Y1 (horizontal up / 90°-CCW vertical left).
    pub const Y1: u16 = 1 << 4;
    /// Y2 (horizontal right / 90°-CCW vertical up).
    pub const Y2: u16 = 1 << 5;
    /// Y3 (horizontal down / 90°-CCW vertical right).
    pub const Y3: u16 = 1 << 6;
    /// Y4 (horizontal left / 90°-CCW vertical down).
    pub const Y4: u16 = 1 << 7;
    /// Start button.
    pub const START: u16 = 1 << 8;
    /// A button (outer right).
    pub const A: u16 = 1 << 9;
    /// B button (inner right).
    pub const B: u16 = 1 << 10;
}

/// Snapshot of held physical WonderSwan buttons for one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Input {
    /// Bitmask of `button::*` flags currently pressed.
    pub bits: u16,
}

impl Input {
    /// Empty input with no buttons pressed.
    pub const NONE: Self = Self { bits: 0 };

    /// Compute the value read back from I/O port `0xB5` given the latched select mask.
    pub fn scan(&self, select: u8) -> u8 {
        let mut low = 0u8;
        if select & 0x10 != 0 {
            // Y1..Y4 in bits 0..=3
            low |= ((self.bits >> 4) & 0x0F) as u8;
        }
        if select & 0x20 != 0 {
            // X1..X4 in bits 0..=3
            low |= (self.bits & 0x0F) as u8;
        }
        if select & 0x40 != 0 {
            // bit 1 = Start, bit 2 = A, bit 3 = B
            if self.bits & button::START != 0 {
                low |= 0x02;
            }
            if self.bits & button::A != 0 {
                low |= 0x04;
            }
            if self.bits & button::B != 0 {
                low |= 0x08;
            }
        }
        (select & 0x70) | low
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keypad_port_b5_multiplexes_y_x_and_action_groups() {
        let inp = Input { bits: button::X1 | button::Y3 | button::START | button::A | button::B };
        assert_eq!(inp.scan(0x10), 0x10 | 0x04); // Y3 = bit 2
        assert_eq!(inp.scan(0x20), 0x20 | 0x01); // X1 = bit 0
        assert_eq!(inp.scan(0x40), 0x40 | 0x0E); // Start(1) + A(2) + B(3)
        assert_eq!(inp.scan(0x30), 0x30 | 0x05); // X1 | Y3
    }
}
