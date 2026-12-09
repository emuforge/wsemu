//! Seiko S-3511A real-time clock interface for Bandai 2003 cartridges.
//!
//! Selected WonderSwan Color cartridges include a Seiko S-3511A serial RTC
//! accessed through I/O ports `0xCA` (command/status) and `0xCB` (data).
//! To keep emulation strictly deterministic, the RTC starts from a fixed
//! power-on timestamp and advances strictly from emulated frame ticks rather
//! than reading the host wall clock.
//!
//! Sources:
//! - WSdev Wiki (<https://ws.nesdev.org/>), "Bandai 2003" / "RTC" (`0xCA`
//!   command codes `0x10..=0x1B`, `0xCB` packed-BCD transfer order: year,
//!   month, day, weekday, hour, minute, second).
//! - Seiko Instruments S-3511A public data sheet.

/// State of the Seiko S-3511A cartridge RTC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rtc {
    /// True if the cartridge carries an RTC chip.
    pub present: bool,
    /// Status register (`bit 6` = 24-hour mode, `bit 7` = power-on flag).
    pub status: u8,
    /// Date and time fields in decimal: `[year (0..99), month (1..12), day (1..31), weekday (0..6), hour (0..23), minute (0..59), second (0..59)]`.
    pub time: [u8; 7],
    /// Alarm bytes (2 bytes for alarm time/interrupt configuration).
    pub alarm: [u8; 2],
    /// Active command latched via `0xCA`.
    pub command: u8,
    /// Transfer buffer for multi-byte `0xCB` reads/writes.
    pub buf: [u8; 7],
    /// Current byte index within `buf`.
    pub index: u8,
    /// Number of bytes expected for the active command.
    pub len: u8,
    /// True when the active command is a write (host -> RTC).
    pub writing: bool,
    /// Sub-second cycle accumulator (3,072,000 CPU cycles = 1 second).
    pub sub_cycles: u32,
}

impl Rtc {
    /// CPU clock cycles per second on WonderSwan (3.072 MHz).
    const CYCLES_PER_SECOND: u32 = 3_072_000;

    /// Create a deterministic RTC initialized to 2001-01-01 00:00:00 (Monday, 24h mode).
    pub const fn new(present: bool) -> Self {
        Self {
            present,
            status: 0x40, // 24-hour mode
            time: [1, 1, 1, 1, 0, 0, 0],
            alarm: [0, 0],
            command: 0,
            buf: [0; 7],
            index: 0,
            len: 0,
            writing: false,
            sub_cycles: 0,
        }
    }

    /// Advance the deterministic RTC clock by `cycles` CPU cycles.
    pub fn tick(&mut self, cycles: u32) {
        if !self.present {
            return;
        }
        self.sub_cycles += cycles;
        while self.sub_cycles >= Self::CYCLES_PER_SECOND {
            self.sub_cycles -= Self::CYCLES_PER_SECOND;
            self.increment_second();
        }
    }

    fn increment_second(&mut self) {
        self.time[6] += 1;
        if self.time[6] < 60 {
            return;
        }
        self.time[6] = 0;
        self.time[5] += 1;
        if self.time[5] < 60 {
            return;
        }
        self.time[5] = 0;
        self.time[4] += 1;
        if self.time[4] < 24 {
            return;
        }
        self.time[4] = 0;
        self.time[3] = (self.time[3] + 1) % 7;
        let max_day = days_in_month(self.time[0], self.time[1]);
        self.time[2] += 1;
        if self.time[2] <= max_day {
            return;
        }
        self.time[2] = 1;
        self.time[1] += 1;
        if self.time[1] <= 12 {
            return;
        }
        self.time[1] = 1;
        self.time[0] = (self.time[0] + 1) % 100;
    }

    /// Read RTC command/status port (`0xCA`).
    pub fn read_ctrl(&self) -> u8 {
        if !self.present {
            return 0xFF;
        }
        // Bit 7 (0x80) = ready for next byte/command.
        (self.command & 0x1F) | 0x80
    }

    /// Write RTC command port (`0xCA`).
    pub fn write_ctrl(&mut self, val: u8) {
        if !self.present {
            return;
        }
        self.command = val;
        self.index = 0;
        self.len = 0;
        self.writing = false;

        match val {
            0x10 | 0x11 => {
                // Reset RTC
                self.status = 0x40;
                self.time = [0, 1, 1, 0, 0, 0, 0];
            }
            0x12 => {
                // Write status (1 byte)
                self.len = 1;
                self.writing = true;
            }
            0x13 => {
                // Read status (1 byte)
                self.buf[0] = self.status;
                self.len = 1;
            }
            0x14 => {
                // Write date & time (7 BCD bytes)
                self.len = 7;
                self.writing = true;
            }
            0x15 => {
                // Read date & time (7 BCD bytes)
                for i in 0..7 {
                    self.buf[i] = to_bcd(self.time[i]);
                }
                if self.status & 0x40 == 0 && self.time[4] >= 12 {
                    self.buf[4] = to_bcd(self.time[4] % 12) | 0x80;
                }
                self.len = 7;
            }
            0x16 => {
                // Write time only (3 BCD bytes: hour, minute, second)
                self.len = 3;
                self.writing = true;
            }
            0x17 => {
                // Read time only (3 BCD bytes: hour, minute, second)
                self.buf[0] = to_bcd(self.time[4]);
                self.buf[1] = to_bcd(self.time[5]);
                self.buf[2] = to_bcd(self.time[6]);
                self.len = 3;
            }
            0x18 => {
                // Write alarm / interrupt parameter (2 bytes)
                self.len = 2;
                self.writing = true;
            }
            0x19 => {
                // Read alarm / interrupt parameter (2 bytes)
                self.buf[0] = self.alarm[0];
                self.buf[1] = self.alarm[1];
                self.len = 2;
            }
            _ => {}
        }
    }

    /// Read RTC data port (`0xCB`).
    pub fn read_data(&mut self) -> u8 {
        if !self.present {
            return 0xFF;
        }
        if !self.writing && self.index < self.len {
            let b = self.buf[usize::from(self.index)];
            self.index += 1;
            b
        } else {
            0x00
        }
    }

    /// Write RTC data port (`0xCB`).
    pub fn write_data(&mut self, val: u8) {
        if !self.present || !self.writing || self.index >= self.len {
            return;
        }
        self.buf[usize::from(self.index)] = val;
        self.index += 1;
        if self.index == self.len {
            match self.command {
                0x12 => self.status = self.buf[0] & 0x7E,
                0x14 => {
                    self.time[0] = from_bcd(self.buf[0]).min(99);
                    self.time[1] = from_bcd(self.buf[1]).clamp(1, 12);
                    self.time[2] = from_bcd(self.buf[2]).clamp(1, 31);
                    self.time[3] = from_bcd(self.buf[3]) % 7;
                    self.time[4] = from_bcd(self.buf[4] & 0x7F).min(23);
                    self.time[5] = from_bcd(self.buf[5]).min(59);
                    self.time[6] = from_bcd(self.buf[6]).min(59);
                }
                0x16 => {
                    self.time[4] = from_bcd(self.buf[0] & 0x7F).min(23);
                    self.time[5] = from_bcd(self.buf[1]).min(59);
                    self.time[6] = from_bcd(self.buf[2]).min(59);
                }
                0x18 => {
                    self.alarm[0] = self.buf[0];
                    self.alarm[1] = self.buf[1];
                }
                _ => {}
            }
        }
    }
}

const fn to_bcd(v: u8) -> u8 {
    ((v / 10) << 4) | (v % 10)
}

const fn from_bcd(v: u8) -> u8 {
    ((v >> 4) & 0x0F) * 10 + (v & 0x0F)
}

const fn days_in_month(year: u8, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if year.is_multiple_of(4) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtc_reads_and_writes_bcd_date_time_and_ticks_deterministically() {
        let mut rtc = Rtc::new(true);
        rtc.write_ctrl(0x14); // write 7 bytes
        for b in [0x26, 0x12, 0x09, 0x03, 0x23, 0x59, 0x59] {
            rtc.write_data(b);
        }
        // Advance 1 second -> rolls over to 2026-12-10 00:00:00 (weekday 4)
        rtc.tick(3_072_000);
        rtc.write_ctrl(0x15);
        let out = [
            rtc.read_data(),
            rtc.read_data(),
            rtc.read_data(),
            rtc.read_data(),
            rtc.read_data(),
            rtc.read_data(),
            rtc.read_data(),
        ];
        assert_eq!(out, [0x26, 0x12, 0x10, 0x04, 0x00, 0x00, 0x00]);
    }
}
