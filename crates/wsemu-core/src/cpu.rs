//! NEC V30MZ 16-bit processor core.
//!
//! The Bandai WonderSwan, WonderSwan Color, and SwanCrystal use a custom NEC
//! V30MZ CPU core clocked at 3.072 MHz inside the ASWAN / SPHINX / SPHINX2 SoC.
//! The V30MZ implements the documented Intel 80186 real-mode instruction set
//! (plus undocumented `SALC` / `0xD6` and `0x82` / `0xF6..0xF7` aliases) with a
//! pipelined, higher-IPC execution unit and omits the NEC V20/V30 extensions.
//!
//! Sources:
//! - WSdev Wiki (<https://ws.nesdev.org/>), "CPU" / "V30MZ" (power-on state
//!   `FLAGS = 0xF002`, `CS = 0xFFFF`, `IP = 0x0000`, 80186 compatibility, fast
//!   cycle timings, interrupt-shadow rules).
//! - Intel 80186 / NEC V30MZ public programmer's reference manuals.

/// Bit positions in the 16-bit processor status word (`FLAGS`).
pub mod flag {
    /// Carry flag (bit 0).
    pub const CF: u16 = 1 << 0;
    /// Parity flag (bit 2).
    pub const PF: u16 = 1 << 2;
    /// Auxiliary carry flag (bit 4).
    pub const AF: u16 = 1 << 4;
    /// Zero flag (bit 6).
    pub const ZF: u16 = 1 << 6;
    /// Sign flag (bit 7).
    pub const SF: u16 = 1 << 7;
    /// Trap / single-step flag (bit 8).
    pub const TF: u16 = 1 << 8;
    /// Interrupt enable flag (bit 9).
    pub const IF: u16 = 1 << 9;
    /// Direction flag (bit 10).
    pub const DF: u16 = 1 << 10;
    /// Overflow flag (bit 11).
    pub const OF: u16 = 1 << 11;
    /// Bits forced to 1 in `FLAGS` on V30MZ / 80186 (bits 12..=15 and bit 1).
    pub const FIXED_ONE: u16 = 0xF002;
    /// Writable flag bits in `FLAGS`.
    pub const WRITABLE: u16 = CF | PF | AF | ZF | SF | TF | IF | DF | OF;
}

/// General-purpose 16-bit register indices matching ModR/M encoding.
pub mod reg16 {
    /// Accumulator (`AX`).
    pub const AX: usize = 0;
    /// Counter (`CX`).
    pub const CX: usize = 1;
    /// Data (`DX`).
    pub const DX: usize = 2;
    /// Base (`BX`).
    pub const BX: usize = 3;
    /// Stack pointer (`SP`).
    pub const SP: usize = 4;
    /// Base pointer (`BP`).
    pub const BP: usize = 5;
    /// Source index (`SI`).
    pub const SI: usize = 6;
    /// Destination index (`DI`).
    pub const DI: usize = 7;
}

/// Segment register indices matching ModR/M and prefix encoding.
pub mod seg {
    /// Extra segment (`ES`).
    pub const ES: usize = 0;
    /// Code segment (`CS`).
    pub const CS: usize = 1;
    /// Stack segment (`SS`).
    pub const SS: usize = 2;
    /// Data segment (`DS`).
    pub const DS: usize = 3;
}

/// Memory and I/O bus interface driven by the V30MZ CPU.
pub trait Bus {
    /// Read one byte from the 20-bit physical address space.
    fn read_u8(&mut self, addr: u32) -> u8;

    /// Write one byte to the 20-bit physical address space.
    fn write_u8(&mut self, addr: u32, val: u8);

    /// Read a little-endian 16-bit word at `addr` (within a segment, the CPU
    /// handles offset `0xFFFF` wraparound explicitly).
    fn read_u16(&mut self, addr: u32) -> u16 {
        let lo = self.read_u8(addr);
        let hi = self.read_u8((addr + 1) & 0xF_FFFF);
        u16::from_le_bytes([lo, hi])
    }

    /// Write a little-endian 16-bit word at `addr`.
    fn write_u16(&mut self, addr: u32, val: u16) {
        let [lo, hi] = val.to_le_bytes();
        self.write_u8(addr, lo);
        self.write_u8((addr + 1) & 0xF_FFFF, hi);
    }

    /// Read one byte from a 16-bit I/O port address.
    fn in_u8(&mut self, port: u16) -> u8;

    /// Write one byte to a 16-bit I/O port address.
    fn out_u8(&mut self, port: u16, val: u8);

    /// Read a 16-bit word from `port` (low byte at `port`, high byte at `port + 1`).
    fn in_u16(&mut self, port: u16) -> u16 {
        let lo = self.in_u8(port);
        let hi = self.in_u8(port.wrapping_add(1));
        u16::from_le_bytes([lo, hi])
    }

    /// Write a 16-bit word to `port`.
    fn out_u16(&mut self, port: u16, val: u16) {
        let [lo, hi] = val.to_le_bytes();
        self.out_u8(port, lo);
        self.out_u8(port.wrapping_add(1), hi);
    }

    /// Return the interrupt vector number if an unmasked hardware interrupt is
    /// pending, or `None` if no interrupt is ready.
    fn poll_irq(&mut self) -> Option<u8> {
        None
    }

    /// Return true if a non-maskable interrupt is pending (unused on WonderSwan).
    fn poll_nmi(&mut self) -> bool {
        false
    }

    /// Optional fast bulk fill for `REP STOS` (`DF == 0`, no segment wraparound,
    /// executing outside internal RAM). Returns `true` if `count` elements (bytes
    /// when `!word`, little-endian words when `word`) were filled without observable
    /// side effects; `false` falls back to single-iteration stepping.
    fn try_rep_stos(&mut self, _dst_phys: u32, _val: u16, _word: bool, _count: usize) -> bool {
        false
    }

    /// Optional fast bulk copy for `REP MOVS` (`DF == 0`, no segment wraparound,
    /// executing outside internal RAM). Returns `true` if `count` elements were
    /// copied without observable side effects; `false` falls back to single-iteration
    /// stepping.
    fn try_rep_movs(&mut self, _src_phys: u32, _dst_phys: u32, _word: bool, _count: usize) -> bool {
        false
    }
}

/// Precomputed `SF | ZF | PF` flags for every 8-bit result `0..=255`.
const SZP8_TABLE: [u16; 256] = {
    let mut table = [0u16; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut f = 0u16;
        if i == 0 {
            f |= flag::ZF;
        }
        if i & 0x80 != 0 {
            f |= flag::SF;
        }
        if (i as u8).count_ones() & 1 == 0 {
            f |= flag::PF;
        }
        table[i] = f;
        i += 1;
    }
    table
};

/// Active `REP` prefix mode for string instructions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RepMode {
    None,
    RepNe,
    RepE,
}

/// Decoded ModR/M operand location.
#[derive(Clone, Copy, Debug)]
enum RmLoc {
    Reg(usize),
    Mem { seg: usize, off: u16 },
}

/// State of the NEC V30MZ 16-bit CPU.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V30mz {
    /// General-purpose 16-bit registers (`AX`, `CX`, `DX`, `BX`, `SP`, `BP`, `SI`, `DI`).
    pub gpr: [u16; 8],
    /// Segment registers (`ES`, `CS`, `SS`, `DS`).
    pub sreg: [u16; 4],
    /// Instruction pointer (`IP`).
    pub ip: u16,
    /// Processor status word (`FLAGS`), always keeping `flag::FIXED_ONE`.
    pub flags: u16,
    /// True while halted by `HLT` waiting for an unmasked interrupt.
    pub halted: bool,
    /// Interrupt-inhibition shadow (set after `STI`, `MOV SS`, `POP SS`).
    pub irq_inhibit: bool,
    /// Snapshot of up to 8 prefetched instruction bytes captured when an `OUT`
    /// instruction switches the cartridge ROM bank currently being executed.
    prefetch: [u8; 8],
    prefetch_cs: u16,
    prefetch_ip: u16,
    prefetch_pos: u8,
    prefetch_len: u8,
}

impl Default for V30mz {
    fn default() -> Self {
        Self::new()
    }
}

impl V30mz {
    /// Create a new V30MZ in hardware power-on reset state (`CS = 0xFFFF`, `IP = 0x0000`, `FLAGS = 0xF002`).
    pub const fn new() -> Self {
        Self {
            gpr: [0; 8],
            sreg: [0, 0xFFFF, 0, 0],
            ip: 0x0000,
            flags: flag::FIXED_ONE,
            halted: false,
            irq_inhibit: false,
            prefetch: [0; 8],
            prefetch_cs: 0,
            prefetch_ip: 0,
            prefetch_pos: 0,
            prefetch_len: 0,
        }
    }

    /// Clear any buffered instruction-prefetch snapshot (e.g. on savestate load).
    #[inline]
    pub fn clear_prefetch(&mut self) {
        self.prefetch = [0; 8];
        self.prefetch_cs = 0;
        self.prefetch_ip = 0;
        self.prefetch_pos = 0;
        self.prefetch_len = 0;
    }

    /// Snapshot up to 8 bytes of the V30MZ instruction prefetch queue when an
    /// `OUT` instruction switches the cartridge ROM bank currently executing at
    /// `CS:IP` (e.g. `OUT 0xC0, AL` immediately followed by `JMP FAR`).
    #[cold]
    fn capture_rom_prefetch<B: Bus>(&mut self, bus: &mut B, port: u16, is_word: bool) {
        let switches_seg = |p: u8, exec_seg: u32| -> bool {
            match p {
                0xC2 | 0xD2 | 0xD3 => exec_seg == 2,
                0xC3 | 0xD4 | 0xD5 => exec_seg == 3,
                0xC0 | 0xD0 | 0xD1 => exec_seg >= 4,
                _ => false,
            }
        };
        let exec_seg = Self::phys(self.sreg[seg::CS], self.ip) >> 16;
        let p0 = (port & 0xFF) as u8;
        let p1 = (port.wrapping_add(1) & 0xFF) as u8;
        if switches_seg(p0, exec_seg) || (is_word && switches_seg(p1, exec_seg)) {
            let cs = self.sreg[seg::CS];
            let ip = self.ip;
            for (i, slot) in self.prefetch.iter_mut().enumerate() {
                *slot = bus.read_u8(Self::phys(cs, ip.wrapping_add(i as u16)));
            }
            self.prefetch_cs = cs;
            self.prefetch_ip = ip;
            self.prefetch_pos = 0;
            self.prefetch_len = 8;
        }
    }

    /// Reset CPU registers to hardware power-on defaults.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Read an 8-bit general-purpose register (`0..=3` = `AL..BL`, `4..=7` = `AH..BH`).
    #[inline]
    pub fn r8(&self, idx: usize) -> u8 {
        let word = self.gpr[idx & 3];
        if idx & 4 == 0 { word as u8 } else { (word >> 8) as u8 }
    }

    /// Write an 8-bit general-purpose register.
    #[inline]
    pub fn set_r8(&mut self, idx: usize, val: u8) {
        let r = &mut self.gpr[idx & 3];
        if idx & 4 == 0 {
            *r = (*r & 0xFF00) | u16::from(val);
        } else {
            *r = (*r & 0x00FF) | (u16::from(val) << 8);
        }
    }

    /// Read a 16-bit general-purpose register.
    #[inline]
    pub fn r16(&self, idx: usize) -> u16 {
        self.gpr[idx & 7]
    }

    /// Write a 16-bit general-purpose register.
    #[inline]
    pub fn set_r16(&mut self, idx: usize, val: u16) {
        self.gpr[idx & 7] = val;
    }

    /// Set `FLAGS`, preserving fixed V30MZ bits.
    #[inline]
    pub fn set_flags(&mut self, val: u16) {
        self.flags = (val & flag::WRITABLE) | flag::FIXED_ONE;
    }

    /// Test whether a flag bit is set.
    #[inline]
    pub fn has_flag(&self, bit: u16) -> bool {
        self.flags & bit != 0
    }

    /// Set or clear a single flag bit.
    #[inline]
    pub fn put_flag(&mut self, bit: u16, set: bool) {
        if set {
            self.flags |= bit;
        } else {
            self.flags &= !bit;
        }
    }

    /// Compute the 20-bit physical address `((seg << 4) + off) & 0xFFFFF`.
    #[inline]
    pub const fn phys(seg_val: u16, off: u16) -> u32 {
        (((seg_val as u32) << 4) + (off as u32)) & 0xF_FFFF
    }

    #[inline]
    fn mem_read_u8<B: Bus>(&self, bus: &mut B, s: usize, off: u16) -> u8 {
        bus.read_u8(Self::phys(self.sreg[s], off))
    }

    #[inline]
    fn mem_write_u8<B: Bus>(&self, bus: &mut B, s: usize, off: u16, val: u8) {
        bus.write_u8(Self::phys(self.sreg[s], off), val);
    }

    #[inline]
    fn mem_read_u16<B: Bus>(&self, bus: &mut B, s: usize, off: u16) -> u16 {
        if off == 0xFFFF {
            let lo = self.mem_read_u8(bus, s, 0xFFFF);
            let hi = self.mem_read_u8(bus, s, 0x0000);
            u16::from_le_bytes([lo, hi])
        } else {
            bus.read_u16(Self::phys(self.sreg[s], off))
        }
    }

    #[inline]
    fn mem_write_u16<B: Bus>(&self, bus: &mut B, s: usize, off: u16, val: u16) {
        if off == 0xFFFF {
            let [lo, hi] = val.to_le_bytes();
            self.mem_write_u8(bus, s, 0xFFFF, lo);
            self.mem_write_u8(bus, s, 0x0000, hi);
        } else {
            bus.write_u16(Self::phys(self.sreg[s], off), val);
        }
    }

    #[inline(always)]
    fn fetch_u8<B: Bus>(&mut self, bus: &mut B) -> u8 {
        if self.prefetch_len != 0 {
            if self.sreg[seg::CS] == self.prefetch_cs && self.ip == self.prefetch_ip {
                let v = self.prefetch[usize::from(self.prefetch_pos)];
                self.prefetch_pos += 1;
                self.prefetch_ip = self.prefetch_ip.wrapping_add(1);
                self.ip = self.ip.wrapping_add(1);
                if self.prefetch_pos >= self.prefetch_len {
                    self.clear_prefetch();
                }
                return v;
            }
            self.clear_prefetch();
        }
        let v = self.mem_read_u8(bus, seg::CS, self.ip);
        self.ip = self.ip.wrapping_add(1);
        v
    }

    #[inline(always)]
    fn fetch_u16<B: Bus>(&mut self, bus: &mut B) -> u16 {
        if self.prefetch_len != 0 {
            let lo = self.fetch_u8(bus);
            let hi = self.fetch_u8(bus);
            return u16::from_le_bytes([lo, hi]);
        }
        let v = self.mem_read_u16(bus, seg::CS, self.ip);
        self.ip = self.ip.wrapping_add(2);
        v
    }

    #[inline]
    fn push<B: Bus>(&mut self, bus: &mut B, val: u16) {
        self.gpr[reg16::SP] = self.gpr[reg16::SP].wrapping_sub(2);
        self.mem_write_u16(bus, seg::SS, self.gpr[reg16::SP], val);
    }

    #[inline]
    fn pop<B: Bus>(&mut self, bus: &mut B) -> u16 {
        let sp = self.gpr[reg16::SP];
        let v = self.mem_read_u16(bus, seg::SS, sp);
        self.gpr[reg16::SP] = sp.wrapping_add(2);
        v
    }

    /// Dispatch a software or hardware interrupt vector `vec` (0..=255).
    /// Returns the approximate V30MZ interrupt entry cycle cost.
    pub fn interrupt<B: Bus>(&mut self, bus: &mut B, vec: u8) -> u32 {
        self.halted = false;
        self.push(bus, self.flags);
        self.push(bus, self.sreg[seg::CS]);
        self.push(bus, self.ip);
        self.flags &= !(flag::IF | flag::TF);
        let ivt_addr = u32::from(vec) * 4;
        self.ip = bus.read_u16(ivt_addr);
        self.sreg[seg::CS] = bus.read_u16(ivt_addr + 2);
        32
    }

    /// Execute one V30MZ instruction (or service a pending interrupt / idle
    /// while halted) and return the number of CPU cycles elapsed.
    pub fn step<B: Bus>(&mut self, bus: &mut B) -> u32 {
        self.step_inner(bus, 0)
    }

    /// Execute one V30MZ instruction, allowing `REP MOVS`/`REP STOS` to batch
    /// multiple iterations strictly within `rep_budget` master cycles when the
    /// bus confirms no side effects or hardware events occur inside the budget.
    pub fn step_batched<B: Bus>(&mut self, bus: &mut B, rep_budget: u32) -> u32 {
        self.step_inner(bus, rep_budget)
    }

    #[inline(always)]
    fn step_inner<B: Bus>(&mut self, bus: &mut B, rep_budget: u32) -> u32 {
        // Check interrupts unless inhibited by the previous instruction (STI / MOV SS / POP SS).
        let inhibit = self.irq_inhibit;
        self.irq_inhibit = false;

        if !inhibit {
            if bus.poll_nmi() {
                return self.interrupt(bus, 2);
            }
            if let Some(vec) = bus.poll_irq() {
                if self.has_flag(flag::IF) {
                    return self.interrupt(bus, vec);
                }
                // On WonderSwan V30MZ, any enabled pending interrupt wakes the CPU
                // from HLT even when IF == 0 (resuming without entering the ISR).
                self.halted = false;
            }
        }

        if self.halted {
            return 1;
        }

        let tf_before = self.has_flag(flag::TF);
        let budget = if tf_before { 0 } else { rep_budget };
        let cycles = self.exec_instruction(bus, budget);

        // Single-step trap (INT 1) fires after an instruction if TF was set
        // before it and interrupts are not inhibited by MOV SS / POP SS / STI.
        if tf_before && !self.irq_inhibit && self.has_flag(flag::TF) {
            return cycles + self.interrupt(bus, 1);
        }
        cycles
    }

    fn exec_instruction<B: Bus>(&mut self, bus: &mut B, rep_budget: u32) -> u32 {
        let start_ip = self.ip;
        let mut seg_override: Option<usize> = None;
        let mut rep = RepMode::None;
        let mut prefix_cycles: u32 = 0;

        // Decode prefixes (capped to avoid infinite prefix loops on corrupt memory).
        let opcode = loop {
            let op = self.fetch_u8(bus);
            match op {
                0x26 => {
                    seg_override = Some(seg::ES);
                    prefix_cycles += 1;
                }
                0x2E => {
                    seg_override = Some(seg::CS);
                    prefix_cycles += 1;
                }
                0x36 => {
                    seg_override = Some(seg::SS);
                    prefix_cycles += 1;
                }
                0x3E => {
                    seg_override = Some(seg::DS);
                    prefix_cycles += 1;
                }
                0xF0 => {
                    // LOCK prefix
                    prefix_cycles += 1;
                }
                0xF2 => {
                    rep = RepMode::RepNe;
                    prefix_cycles += 1;
                }
                0xF3 => {
                    rep = RepMode::RepE;
                    prefix_cycles += 1;
                }
                _ => break op,
            }
            if prefix_cycles >= 15 {
                // Pathological prefix stream: advance past prefixes cleanly.
                return prefix_cycles;
            }
        };

        let op_cycles = match opcode {
            // --- ALU r/m, r / r, r/m / acc, imm (0x00..=0x3F) ---
            0x00 | 0x08 | 0x10 | 0x18 | 0x20 | 0x28 | 0x30 | 0x38 => {
                let op = (opcode >> 3) & 7;
                let (reg, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let a = self.read_rm8(bus, loc);
                let b = self.r8(reg);
                let res = self.alu8(op, a, b);
                if op != 7 {
                    self.write_rm8(bus, loc, res);
                }
                1 + ea_c + usize::from(!matches!(loc, RmLoc::Reg(_))) as u32 * 2
            }
            0x01 | 0x09 | 0x11 | 0x19 | 0x21 | 0x29 | 0x31 | 0x39 => {
                let op = (opcode >> 3) & 7;
                let (reg, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let a = self.read_rm16(bus, loc);
                let b = self.r16(reg);
                let res = self.alu16(op, a, b);
                if op != 7 {
                    self.write_rm16(bus, loc, res);
                }
                1 + ea_c + usize::from(!matches!(loc, RmLoc::Reg(_))) as u32 * 2
            }
            0x02 | 0x0A | 0x12 | 0x1A | 0x22 | 0x2A | 0x32 | 0x3A => {
                let op = (opcode >> 3) & 7;
                let (reg, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let a = self.r8(reg);
                let b = self.read_rm8(bus, loc);
                let res = self.alu8(op, a, b);
                if op != 7 {
                    self.set_r8(reg, res);
                }
                1 + ea_c
            }
            0x03 | 0x0B | 0x13 | 0x1B | 0x23 | 0x2B | 0x33 | 0x3B => {
                let op = (opcode >> 3) & 7;
                let (reg, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let a = self.r16(reg);
                let b = self.read_rm16(bus, loc);
                let res = self.alu16(op, a, b);
                if op != 7 {
                    self.set_r16(reg, res);
                }
                1 + ea_c
            }
            0x04 | 0x0C | 0x14 | 0x1C | 0x24 | 0x2C | 0x34 | 0x3C => {
                let op = (opcode >> 3) & 7;
                let imm = self.fetch_u8(bus);
                let a = self.r8(0);
                let res = self.alu8(op, a, imm);
                if op != 7 {
                    self.set_r8(0, res);
                }
                1
            }
            0x05 | 0x0D | 0x15 | 0x1D | 0x25 | 0x2D | 0x35 | 0x3D => {
                let op = (opcode >> 3) & 7;
                let imm = self.fetch_u16(bus);
                let a = self.r16(reg16::AX);
                let res = self.alu16(op, a, imm);
                if op != 7 {
                    self.set_r16(reg16::AX, res);
                }
                1
            }

            // --- PUSH/POP segment registers ---
            0x06 => {
                self.push(bus, self.sreg[seg::ES]);
                2
            }
            0x07 => {
                let v = self.pop(bus);
                self.sreg[seg::ES] = v;
                3
            }
            0x0E => {
                self.push(bus, self.sreg[seg::CS]);
                2
            }
            0x0F => {
                // On V30MZ, 0x0F is undefined/NOP (not 286 prefix, not 8086 POP CS).
                1
            }
            0x16 => {
                self.push(bus, self.sreg[seg::SS]);
                2
            }
            0x17 => {
                let v = self.pop(bus);
                self.sreg[seg::SS] = v;
                self.irq_inhibit = true;
                3
            }
            0x1E => {
                self.push(bus, self.sreg[seg::DS]);
                2
            }
            0x1F => {
                let v = self.pop(bus);
                self.sreg[seg::DS] = v;
                3
            }

            // --- BCD / ASCII adjust ---
            0x27 => {
                self.daa();
                10
            }
            0x2F => {
                self.das();
                10
            }
            0x37 => {
                self.aaa();
                9
            }
            0x3F => {
                self.aas();
                9
            }

            // --- INC / DEC r16 ---
            0x40..=0x47 => {
                let r = usize::from(opcode & 7);
                let v = self.inc16(self.r16(r));
                self.set_r16(r, v);
                1
            }
            0x48..=0x4F => {
                let r = usize::from(opcode & 7);
                let v = self.dec16(self.r16(r));
                self.set_r16(r, v);
                1
            }

            // --- PUSH / POP r16 (80186/V30MZ PUSH SP pushes pre-decrement SP) ---
            0x50..=0x57 => {
                let r = usize::from(opcode & 7);
                let v = self.r16(r);
                self.push(bus, v);
                1
            }
            0x58..=0x5F => {
                let r = usize::from(opcode & 7);
                let v = self.pop(bus);
                self.set_r16(r, v);
                1
            }

            // --- 80186 / V30MZ extended instructions (0x60..=0x6F) ---
            0x60 => {
                // PUSHA
                let sp = self.gpr[reg16::SP];
                let ax = self.gpr[reg16::AX];
                let cx = self.gpr[reg16::CX];
                let dx = self.gpr[reg16::DX];
                let bx = self.gpr[reg16::BX];
                let bp = self.gpr[reg16::BP];
                let si = self.gpr[reg16::SI];
                let di = self.gpr[reg16::DI];
                self.push(bus, ax);
                self.push(bus, cx);
                self.push(bus, dx);
                self.push(bus, bx);
                self.push(bus, sp);
                self.push(bus, bp);
                self.push(bus, si);
                self.push(bus, di);
                9
            }
            0x61 => {
                // POPA (discards saved SP)
                self.gpr[reg16::DI] = self.pop(bus);
                self.gpr[reg16::SI] = self.pop(bus);
                self.gpr[reg16::BP] = self.pop(bus);
                let _ = self.pop(bus);
                self.gpr[reg16::BX] = self.pop(bus);
                self.gpr[reg16::DX] = self.pop(bus);
                self.gpr[reg16::CX] = self.pop(bus);
                self.gpr[reg16::AX] = self.pop(bus);
                8
            }
            0x62 => {
                // BOUND r16, m16&16
                let (reg, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let val = self.r16(reg) as i16;
                if let RmLoc::Mem { seg: s, off } = loc {
                    let lo = self.mem_read_u16(bus, s, off) as i16;
                    let hi = self.mem_read_u16(bus, s, off.wrapping_add(2)) as i16;
                    if val < lo || val > hi {
                        // On V30MZ/80186, INT 5 pushes IP of the BOUND instruction.
                        self.ip = start_ip;
                        return prefix_cycles + 13 + ea_c + self.interrupt(bus, 5);
                    }
                }
                13 + ea_c
            }
            0x63..=0x67 => {
                // Undefined on V30MZ (treated as 1-cycle NOP)
                1
            }
            0x68 => {
                // PUSH imm16
                let imm = self.fetch_u16(bus);
                self.push(bus, imm);
                1
            }
            0x69 => {
                // IMUL r16, r/m16, imm16
                let (reg, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let a = self.read_rm16(bus, loc) as i16 as i32;
                let b = self.fetch_u16(bus) as i16 as i32;
                let prod = a * b;
                let res = prod as u16;
                self.set_r16(reg, res);
                let ovf = i32::from(res as i16) != prod;
                self.put_flag(flag::CF, ovf);
                self.put_flag(flag::OF, ovf);
                3 + ea_c
            }
            0x6A => {
                // PUSH sign-extended imm8
                let imm = self.fetch_u8(bus) as i8 as i16 as u16;
                self.push(bus, imm);
                1
            }
            0x6B => {
                // IMUL r16, r/m16, imm8
                let (reg, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let a = self.read_rm16(bus, loc) as i16 as i32;
                let b = i32::from(self.fetch_u8(bus) as i8);
                let prod = a * b;
                let res = prod as u16;
                self.set_r16(reg, res);
                let ovf = i32::from(res as i16) != prod;
                self.put_flag(flag::CF, ovf);
                self.put_flag(flag::OF, ovf);
                3 + ea_c
            }
            0x6C => self.exec_string_ins(bus, false, rep, start_ip),
            0x6D => self.exec_string_ins(bus, true, rep, start_ip),
            0x6E => self.exec_string_outs(bus, false, seg_override, rep, start_ip),
            0x6F => self.exec_string_outs(bus, true, seg_override, rep, start_ip),

            // --- Conditional short jumps (0x70..=0x7F) ---
            0x70..=0x7F => {
                let disp = self.fetch_u8(bus) as i8 as i16 as u16;
                if self.eval_cc(opcode & 0x0F) {
                    self.ip = self.ip.wrapping_add(disp);
                    4
                } else {
                    1
                }
            }

            // --- Group 1 ALU r/m, imm (0x80..=0x83) ---
            0x80 | 0x82 => {
                let (op, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let imm = self.fetch_u8(bus);
                let a = self.read_rm8(bus, loc);
                let res = self.alu8(op as u8, a, imm);
                if op != 7 {
                    self.write_rm8(bus, loc, res);
                }
                1 + ea_c + usize::from(!matches!(loc, RmLoc::Reg(_))) as u32 * 2
            }
            0x81 => {
                let (op, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let imm = self.fetch_u16(bus);
                let a = self.read_rm16(bus, loc);
                let res = self.alu16(op as u8, a, imm);
                if op != 7 {
                    self.write_rm16(bus, loc, res);
                }
                1 + ea_c + usize::from(!matches!(loc, RmLoc::Reg(_))) as u32 * 2
            }
            0x83 => {
                let (op, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let imm = self.fetch_u8(bus) as i8 as i16 as u16;
                let a = self.read_rm16(bus, loc);
                let res = self.alu16(op as u8, a, imm);
                if op != 7 {
                    self.write_rm16(bus, loc, res);
                }
                1 + ea_c + usize::from(!matches!(loc, RmLoc::Reg(_))) as u32 * 2
            }

            // --- TEST / XCHG / MOV / LEA / POP r/m ---
            0x84 => {
                let (reg, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let a = self.read_rm8(bus, loc);
                let b = self.r8(reg);
                self.logic_flags8(a & b);
                1 + ea_c
            }
            0x85 => {
                let (reg, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let a = self.read_rm16(bus, loc);
                let b = self.r16(reg);
                self.logic_flags16(a & b);
                1 + ea_c
            }
            0x86 => {
                let (reg, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let a = self.read_rm8(bus, loc);
                let b = self.r8(reg);
                self.write_rm8(bus, loc, b);
                self.set_r8(reg, a);
                3 + ea_c
            }
            0x87 => {
                let (reg, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let a = self.read_rm16(bus, loc);
                let b = self.r16(reg);
                self.write_rm16(bus, loc, b);
                self.set_r16(reg, a);
                3 + ea_c
            }
            0x88 => {
                let (reg, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let v = self.r8(reg);
                self.write_rm8(bus, loc, v);
                1 + ea_c
            }
            0x89 => {
                let (reg, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let v = self.r16(reg);
                self.write_rm16(bus, loc, v);
                1 + ea_c
            }
            0x8A => {
                let (reg, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let v = self.read_rm8(bus, loc);
                self.set_r8(reg, v);
                1 + ea_c
            }
            0x8B => {
                let (reg, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let v = self.read_rm16(bus, loc);
                self.set_r16(reg, v);
                1 + ea_c
            }
            0x8C => {
                // MOV r/m16, Sreg
                let (s, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let v = self.sreg[s & 3];
                self.write_rm16(bus, loc, v);
                1 + ea_c
            }
            0x8D => {
                // LEA r16, m
                let (reg, loc, ea_c) = self.decode_modrm(bus, seg_override);
                if let RmLoc::Mem { off, .. } = loc {
                    self.set_r16(reg, off);
                }
                1 + ea_c
            }
            0x8E => {
                // MOV Sreg, r/m16 (inhibits interrupts for 1 instruction when SS is loaded)
                let (s, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let v = self.read_rm16(bus, loc);
                let sr = s & 3;
                self.sreg[sr] = v;
                if sr == seg::SS {
                    self.irq_inhibit = true;
                }
                2 + ea_c
            }
            0x8F => {
                // POP r/m16
                let (_, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let v = self.pop(bus);
                self.write_rm16(bus, loc, v);
                3 + ea_c
            }

            // --- NOP / XCHG AX, r16 ---
            0x90 => 1,
            0x91..=0x97 => {
                let r = usize::from(opcode & 7);
                self.gpr.swap(reg16::AX, r);
                3
            }

            // --- CBW / CWD / CALL FAR / WAIT / PUSHF / POPF / SAHF / LAHF ---
            0x98 => {
                let al = self.r8(0) as i8 as i16 as u16;
                self.set_r16(reg16::AX, al);
                1
            }
            0x99 => {
                let sign = if self.r16(reg16::AX) & 0x8000 != 0 { 0xFFFF } else { 0x0000 };
                self.set_r16(reg16::DX, sign);
                1
            }
            0x9A => {
                let new_ip = self.fetch_u16(bus);
                let new_cs = self.fetch_u16(bus);
                self.push(bus, self.sreg[seg::CS]);
                self.push(bus, self.ip);
                self.sreg[seg::CS] = new_cs;
                self.ip = new_ip;
                10
            }
            0x9B => 1, // WAIT / FWAIT
            0x9C => {
                self.push(bus, self.flags);
                2
            }
            0x9D => {
                let v = self.pop(bus);
                self.set_flags(v);
                3
            }
            0x9E => {
                let ah = u16::from(self.r8(4));
                let mask = flag::SF | flag::ZF | flag::AF | flag::PF | flag::CF;
                self.flags = (self.flags & !mask) | (ah & mask) | flag::FIXED_ONE;
                4
            }
            0x9F => {
                self.set_r8(4, self.flags as u8);
                2
            }

            // --- MOV AL/AX, moffs / moffs, AL/AX ---
            0xA0 => {
                let off = self.fetch_u16(bus);
                let s = seg_override.unwrap_or(seg::DS);
                let v = self.mem_read_u8(bus, s, off);
                self.set_r8(0, v);
                1
            }
            0xA1 => {
                let off = self.fetch_u16(bus);
                let s = seg_override.unwrap_or(seg::DS);
                let v = self.mem_read_u16(bus, s, off);
                self.set_r16(reg16::AX, v);
                1
            }
            0xA2 => {
                let off = self.fetch_u16(bus);
                let s = seg_override.unwrap_or(seg::DS);
                self.mem_write_u8(bus, s, off, self.r8(0));
                1
            }
            0xA3 => {
                let off = self.fetch_u16(bus);
                let s = seg_override.unwrap_or(seg::DS);
                self.mem_write_u16(bus, s, off, self.r16(reg16::AX));
                1
            }

            // --- String instructions (0xA4..=0xAF) ---
            0xA4 => self.exec_string_movs(
                bus,
                false,
                seg_override,
                rep,
                start_ip,
                prefix_cycles,
                rep_budget,
            ),
            0xA5 => self.exec_string_movs(
                bus,
                true,
                seg_override,
                rep,
                start_ip,
                prefix_cycles,
                rep_budget,
            ),
            0xA6 => self.exec_string_cmps(bus, false, seg_override, rep, start_ip),
            0xA7 => self.exec_string_cmps(bus, true, seg_override, rep, start_ip),
            0xA8 => {
                let imm = self.fetch_u8(bus);
                self.logic_flags8(self.r8(0) & imm);
                1
            }
            0xA9 => {
                let imm = self.fetch_u16(bus);
                self.logic_flags16(self.r16(reg16::AX) & imm);
                1
            }
            0xAA => self.exec_string_stos(bus, false, rep, start_ip, prefix_cycles, rep_budget),
            0xAB => self.exec_string_stos(bus, true, rep, start_ip, prefix_cycles, rep_budget),
            0xAC => self.exec_string_lods(bus, false, seg_override, rep, start_ip),
            0xAD => self.exec_string_lods(bus, true, seg_override, rep, start_ip),
            0xAE => self.exec_string_scas(bus, false, rep, start_ip),
            0xAF => self.exec_string_scas(bus, true, rep, start_ip),

            // --- MOV r8/r16, imm ---
            0xB0..=0xB7 => {
                let r = usize::from(opcode & 7);
                let imm = self.fetch_u8(bus);
                self.set_r8(r, imm);
                1
            }
            0xB8..=0xBF => {
                let r = usize::from(opcode & 7);
                let imm = self.fetch_u16(bus);
                self.set_r16(r, imm);
                1
            }

            // --- Group 2 Shift/Rotate by imm8 (80186/V30MZ) ---
            0xC0 => {
                let (op, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let cnt = self.fetch_u8(bus) & 0x1F;
                let v = self.read_rm8(bus, loc);
                let res = self.shift8(op as u8, v, cnt);
                self.write_rm8(bus, loc, res);
                3 + ea_c + u32::from(cnt)
            }
            0xC1 => {
                let (op, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let cnt = self.fetch_u8(bus) & 0x1F;
                let v = self.read_rm16(bus, loc);
                let res = self.shift16(op as u8, v, cnt);
                self.write_rm16(bus, loc, res);
                3 + ea_c + u32::from(cnt)
            }

            // --- RET / LES / LDS / MOV r/m, imm ---
            0xC2 => {
                let imm = self.fetch_u16(bus);
                self.ip = self.pop(bus);
                self.gpr[reg16::SP] = self.gpr[reg16::SP].wrapping_add(imm);
                6
            }
            0xC3 => {
                self.ip = self.pop(bus);
                6
            }
            0xC4 => {
                // LES r16, m16:16
                let (reg, loc, ea_c) = self.decode_modrm(bus, seg_override);
                if let RmLoc::Mem { seg: s, off } = loc {
                    let lo = self.mem_read_u16(bus, s, off);
                    let hi = self.mem_read_u16(bus, s, off.wrapping_add(2));
                    self.set_r16(reg, lo);
                    self.sreg[seg::ES] = hi;
                }
                6 + ea_c
            }
            0xC5 => {
                // LDS r16, m16:16
                let (reg, loc, ea_c) = self.decode_modrm(bus, seg_override);
                if let RmLoc::Mem { seg: s, off } = loc {
                    let lo = self.mem_read_u16(bus, s, off);
                    let hi = self.mem_read_u16(bus, s, off.wrapping_add(2));
                    self.set_r16(reg, lo);
                    self.sreg[seg::DS] = hi;
                }
                6 + ea_c
            }
            0xC6 => {
                let (_, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let imm = self.fetch_u8(bus);
                self.write_rm8(bus, loc, imm);
                1 + ea_c
            }
            0xC7 => {
                let (_, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let imm = self.fetch_u16(bus);
                self.write_rm16(bus, loc, imm);
                1 + ea_c
            }

            // --- ENTER / LEAVE (80186/V30MZ) ---
            0xC8 => {
                let size = self.fetch_u16(bus);
                let level = self.fetch_u8(bus) & 0x1F;
                self.push(bus, self.gpr[reg16::BP]);
                let frame_ptr = self.gpr[reg16::SP];
                if level > 0 {
                    for _ in 1..level {
                        self.gpr[reg16::BP] = self.gpr[reg16::BP].wrapping_sub(2);
                        let saved = self.mem_read_u16(bus, seg::SS, self.gpr[reg16::BP]);
                        self.push(bus, saved);
                    }
                    self.push(bus, frame_ptr);
                }
                self.gpr[reg16::BP] = frame_ptr;
                self.gpr[reg16::SP] = self.gpr[reg16::SP].wrapping_sub(size);
                8 + u32::from(level) * 4
            }
            0xC9 => {
                self.gpr[reg16::SP] = self.gpr[reg16::BP];
                self.gpr[reg16::BP] = self.pop(bus);
                2
            }

            // --- RETF / INT / INTO / IRET ---
            0xCA => {
                let imm = self.fetch_u16(bus);
                self.ip = self.pop(bus);
                self.sreg[seg::CS] = self.pop(bus);
                self.gpr[reg16::SP] = self.gpr[reg16::SP].wrapping_add(imm);
                9
            }
            0xCB => {
                self.ip = self.pop(bus);
                self.sreg[seg::CS] = self.pop(bus);
                8
            }
            0xCC => self.interrupt(bus, 3),
            0xCD => {
                let vec = self.fetch_u8(bus);
                self.interrupt(bus, vec)
            }
            0xCE => {
                if self.has_flag(flag::OF) {
                    self.interrupt(bus, 4)
                } else {
                    4
                }
            }
            0xCF => {
                self.ip = self.pop(bus);
                self.sreg[seg::CS] = self.pop(bus);
                let f = self.pop(bus);
                self.set_flags(f);
                10
            }

            // --- Group 2 Shift/Rotate by 1 or CL ---
            0xD0 => {
                let (op, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let v = self.read_rm8(bus, loc);
                let res = self.shift8(op as u8, v, 1);
                self.write_rm8(bus, loc, res);
                1 + ea_c
            }
            0xD1 => {
                let (op, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let v = self.read_rm16(bus, loc);
                let res = self.shift16(op as u8, v, 1);
                self.write_rm16(bus, loc, res);
                1 + ea_c
            }
            0xD2 => {
                let (op, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let cnt = self.r8(1) & 0x1F;
                let v = self.read_rm8(bus, loc);
                let res = self.shift8(op as u8, v, cnt);
                self.write_rm8(bus, loc, res);
                3 + ea_c + u32::from(cnt)
            }
            0xD3 => {
                let (op, loc, ea_c) = self.decode_modrm(bus, seg_override);
                let cnt = self.r8(1) & 0x1F;
                let v = self.read_rm16(bus, loc);
                let res = self.shift16(op as u8, v, cnt);
                self.write_rm16(bus, loc, res);
                3 + ea_c + u32::from(cnt)
            }

            // --- AAM / AAD / SALC / XLAT ---
            0xD4 => {
                let base = self.fetch_u8(bus);
                if base == 0 {
                    // Divide error (#DE)
                    return prefix_cycles + self.interrupt(bus, 0);
                }
                let al = self.r8(0);
                let ah = al / base;
                let rem = al % base;
                self.set_r8(4, ah);
                self.set_r8(0, rem);
                self.set_szp8(rem);
                self.put_flag(flag::CF, false);
                self.put_flag(flag::OF, false);
                self.put_flag(flag::AF, false);
                17
            }
            0xD5 => {
                let base = self.fetch_u8(bus);
                let al = self.r8(0);
                let ah = self.r8(4);
                let res = al.wrapping_add(ah.wrapping_mul(base));
                self.set_r8(0, res);
                self.set_r8(4, 0);
                self.set_szp8(res);
                self.put_flag(flag::CF, false);
                self.put_flag(flag::OF, false);
                self.put_flag(flag::AF, false);
                6
            }
            0xD6 => {
                // SALC / SETALC (undocumented 8086/80186/V30MZ)
                self.set_r8(0, if self.has_flag(flag::CF) { 0xFF } else { 0x00 });
                1
            }
            0xD7 => {
                // XLAT
                let s = seg_override.unwrap_or(seg::DS);
                let off = self.r16(reg16::BX).wrapping_add(u16::from(self.r8(0)));
                let v = self.mem_read_u8(bus, s, off);
                self.set_r8(0, v);
                5
            }

            // --- FPU escape opcodes (0xD8..=0xDF): no FPU on WonderSwan, consume ModR/M ---
            0xD8..=0xDF => {
                let (_, _, ea_c) = self.decode_modrm(bus, seg_override);
                2 + ea_c
            }

            // --- LOOP / JCXZ / IN / OUT ---
            0xE0 => {
                // LOOPNZ
                let disp = self.fetch_u8(bus) as i8 as i16 as u16;
                let cx = self.gpr[reg16::CX].wrapping_sub(1);
                self.gpr[reg16::CX] = cx;
                if cx != 0 && !self.has_flag(flag::ZF) {
                    self.ip = self.ip.wrapping_add(disp);
                    5
                } else {
                    2
                }
            }
            0xE1 => {
                // LOOPZ
                let disp = self.fetch_u8(bus) as i8 as i16 as u16;
                let cx = self.gpr[reg16::CX].wrapping_sub(1);
                self.gpr[reg16::CX] = cx;
                if cx != 0 && self.has_flag(flag::ZF) {
                    self.ip = self.ip.wrapping_add(disp);
                    5
                } else {
                    2
                }
            }
            0xE2 => {
                // LOOP
                let disp = self.fetch_u8(bus) as i8 as i16 as u16;
                let cx = self.gpr[reg16::CX].wrapping_sub(1);
                self.gpr[reg16::CX] = cx;
                if cx != 0 {
                    self.ip = self.ip.wrapping_add(disp);
                    5
                } else {
                    2
                }
            }
            0xE3 => {
                // JCXZ
                let disp = self.fetch_u8(bus) as i8 as i16 as u16;
                if self.gpr[reg16::CX] == 0 {
                    self.ip = self.ip.wrapping_add(disp);
                    4
                } else {
                    1
                }
            }
            0xE4 => {
                let port = u16::from(self.fetch_u8(bus));
                let v = bus.in_u8(port);
                self.set_r8(0, v);
                6
            }
            0xE5 => {
                let port = u16::from(self.fetch_u8(bus));
                let v = bus.in_u16(port);
                self.set_r16(reg16::AX, v);
                6
            }
            0xE6 => {
                let port = u16::from(self.fetch_u8(bus));
                if port & 0xE0 == 0xC0 {
                    self.capture_rom_prefetch(bus, port, false);
                }
                bus.out_u8(port, self.r8(0));
                6
            }
            0xE7 => {
                let port = u16::from(self.fetch_u8(bus));
                if port & 0xE0 == 0xC0 {
                    self.capture_rom_prefetch(bus, port, true);
                }
                bus.out_u16(port, self.r16(reg16::AX));
                6
            }

            // --- CALL / JMP / IN DX / OUT DX ---
            0xE8 => {
                let disp = self.fetch_u16(bus);
                self.push(bus, self.ip);
                self.ip = self.ip.wrapping_add(disp);
                5
            }
            0xE9 => {
                let disp = self.fetch_u16(bus);
                self.ip = self.ip.wrapping_add(disp);
                4
            }
            0xEA => {
                let new_ip = self.fetch_u16(bus);
                let new_cs = self.fetch_u16(bus);
                self.ip = new_ip;
                self.sreg[seg::CS] = new_cs;
                7
            }
            0xEB => {
                let disp = self.fetch_u8(bus) as i8 as i16 as u16;
                self.ip = self.ip.wrapping_add(disp);
                4
            }
            0xEC => {
                let port = self.r16(reg16::DX);
                let v = bus.in_u8(port);
                self.set_r8(0, v);
                6
            }
            0xED => {
                let port = self.r16(reg16::DX);
                let v = bus.in_u16(port);
                self.set_r16(reg16::AX, v);
                6
            }
            0xEE => {
                let port = self.r16(reg16::DX);
                if port & 0xE0 == 0xC0 {
                    self.capture_rom_prefetch(bus, port, false);
                }
                bus.out_u8(port, self.r8(0));
                6
            }
            0xEF => {
                let port = self.r16(reg16::DX);
                if port & 0xE0 == 0xC0 {
                    self.capture_rom_prefetch(bus, port, true);
                }
                bus.out_u16(port, self.r16(reg16::AX));
                6
            }

            // --- 0xF1 (undefined NOP) / HLT / CMC / Flag control ---
            0xF1 => 1,
            0xF4 => {
                self.halted = true;
                9
            }
            0xF5 => {
                self.flags ^= flag::CF;
                4
            }
            0xF6 => self.exec_group3_8(bus, seg_override),
            0xF7 => self.exec_group3_16(bus, seg_override),
            0xF8 => {
                self.put_flag(flag::CF, false);
                4
            }
            0xF9 => {
                self.put_flag(flag::CF, true);
                4
            }
            0xFA => {
                self.put_flag(flag::IF, false);
                4
            }
            0xFB => {
                self.put_flag(flag::IF, true);
                self.irq_inhibit = true;
                4
            }
            0xFC => {
                self.put_flag(flag::DF, false);
                4
            }
            0xFD => {
                self.put_flag(flag::DF, true);
                4
            }
            0xFE => {
                let (op, loc, ea_c) = self.decode_modrm(bus, seg_override);
                match op {
                    0 => {
                        let v = self.inc8(self.read_rm8(bus, loc));
                        self.write_rm8(bus, loc, v);
                    }
                    1 => {
                        let v = self.dec8(self.read_rm8(bus, loc));
                        self.write_rm8(bus, loc, v);
                    }
                    _ => {}
                }
                1 + ea_c + usize::from(!matches!(loc, RmLoc::Reg(_))) as u32 * 2
            }
            0xFF => self.exec_group5(bus, seg_override),

            // Prefix bytes already consumed by the prefix loop above.
            0x26 | 0x2E | 0x36 | 0x3E | 0xF0 | 0xF2 | 0xF3 => unreachable!(),
        };

        prefix_cycles + op_cycles
    }

    // ------------------------------------------------------------------------
    // ModR/M decoding & operand access
    // ------------------------------------------------------------------------

    fn decode_modrm<B: Bus>(
        &mut self,
        bus: &mut B,
        seg_override: Option<usize>,
    ) -> (usize, RmLoc, u32) {
        let modrm = self.fetch_u8(bus);
        let mode = modrm >> 6;
        let reg = usize::from((modrm >> 3) & 7);
        let rm = modrm & 7;

        if mode == 3 {
            return (reg, RmLoc::Reg(usize::from(rm)), 0);
        }

        let (default_seg, base): (usize, u16) = match rm {
            0 => (seg::DS, self.gpr[reg16::BX].wrapping_add(self.gpr[reg16::SI])),
            1 => (seg::DS, self.gpr[reg16::BX].wrapping_add(self.gpr[reg16::DI])),
            2 => (seg::SS, self.gpr[reg16::BP].wrapping_add(self.gpr[reg16::SI])),
            3 => (seg::SS, self.gpr[reg16::BP].wrapping_add(self.gpr[reg16::DI])),
            4 => (seg::DS, self.gpr[reg16::SI]),
            5 => (seg::DS, self.gpr[reg16::DI]),
            6 => {
                if mode == 0 {
                    let off = self.fetch_u16(bus);
                    return (reg, RmLoc::Mem { seg: seg_override.unwrap_or(seg::DS), off }, 1);
                }
                (seg::SS, self.gpr[reg16::BP])
            }
            7 => (seg::DS, self.gpr[reg16::BX]),
            _ => unreachable!(),
        };

        let disp = match mode {
            0 => 0,
            1 => self.fetch_u8(bus) as i8 as i16 as u16,
            2 => self.fetch_u16(bus),
            _ => unreachable!(),
        };
        let s = seg_override.unwrap_or(default_seg);
        (reg, RmLoc::Mem { seg: s, off: base.wrapping_add(disp) }, 1)
    }

    #[inline]
    fn read_rm8<B: Bus>(&self, bus: &mut B, loc: RmLoc) -> u8 {
        match loc {
            RmLoc::Reg(r) => self.r8(r),
            RmLoc::Mem { seg: s, off } => self.mem_read_u8(bus, s, off),
        }
    }

    #[inline]
    fn write_rm8<B: Bus>(&mut self, bus: &mut B, loc: RmLoc, val: u8) {
        match loc {
            RmLoc::Reg(r) => self.set_r8(r, val),
            RmLoc::Mem { seg: s, off } => self.mem_write_u8(bus, s, off, val),
        }
    }

    #[inline]
    fn read_rm16<B: Bus>(&self, bus: &mut B, loc: RmLoc) -> u16 {
        match loc {
            RmLoc::Reg(r) => self.r16(r),
            RmLoc::Mem { seg: s, off } => self.mem_read_u16(bus, s, off),
        }
    }

    #[inline]
    fn write_rm16<B: Bus>(&mut self, bus: &mut B, loc: RmLoc, val: u16) {
        match loc {
            RmLoc::Reg(r) => self.set_r16(r, val),
            RmLoc::Mem { seg: s, off } => self.mem_write_u16(bus, s, off, val),
        }
    }

    // ------------------------------------------------------------------------
    // ALU & flag helpers
    // ------------------------------------------------------------------------

    #[inline(always)]
    fn set_szp8(&mut self, v: u8) {
        self.flags = (self.flags & !(flag::SF | flag::ZF | flag::PF)) | SZP8_TABLE[usize::from(v)];
    }

    #[inline(always)]
    fn set_szp16(&mut self, v: u16) {
        let zf = if v == 0 { flag::ZF } else { 0 };
        let sf = if v & 0x8000 != 0 { flag::SF } else { 0 };
        let pf = SZP8_TABLE[usize::from(v as u8)] & flag::PF;
        self.flags = (self.flags & !(flag::SF | flag::ZF | flag::PF)) | zf | sf | pf;
    }

    #[inline(always)]
    fn logic_flags8(&mut self, v: u8) {
        self.flags = (self.flags
            & !(flag::SF | flag::ZF | flag::PF | flag::CF | flag::OF | flag::AF))
            | SZP8_TABLE[usize::from(v)];
    }

    #[inline(always)]
    fn logic_flags16(&mut self, v: u16) {
        let zf = if v == 0 { flag::ZF } else { 0 };
        let sf = if v & 0x8000 != 0 { flag::SF } else { 0 };
        let pf = SZP8_TABLE[usize::from(v as u8)] & flag::PF;
        self.flags = (self.flags
            & !(flag::SF | flag::ZF | flag::PF | flag::CF | flag::OF | flag::AF))
            | zf
            | sf
            | pf;
    }

    #[inline]
    fn add8(&mut self, a: u8, b: u8, carry: u8) -> u8 {
        let sum = u16::from(a) + u16::from(b) + u16::from(carry);
        let res = sum as u8;
        let cf = if sum > 0xFF { flag::CF } else { 0 };
        let af = if ((a & 0x0F) + (b & 0x0F) + carry) > 0x0F { flag::AF } else { 0 };
        let of = if (!(a ^ b) & (a ^ res) & 0x80) != 0 { flag::OF } else { 0 };
        self.flags = (self.flags
            & !(flag::SF | flag::ZF | flag::PF | flag::CF | flag::OF | flag::AF))
            | SZP8_TABLE[usize::from(res)]
            | cf
            | af
            | of;
        res
    }

    #[inline]
    fn add16(&mut self, a: u16, b: u16, carry: u16) -> u16 {
        let sum = u32::from(a) + u32::from(b) + u32::from(carry);
        let res = sum as u16;
        let zf = if res == 0 { flag::ZF } else { 0 };
        let sf = if res & 0x8000 != 0 { flag::SF } else { 0 };
        let pf = SZP8_TABLE[usize::from(res as u8)] & flag::PF;
        let cf = if sum > 0xFFFF { flag::CF } else { 0 };
        let af = if ((a & 0x0F) + (b & 0x0F) + carry) > 0x0F { flag::AF } else { 0 };
        let of = if (!(a ^ b) & (a ^ res) & 0x8000) != 0 { flag::OF } else { 0 };
        self.flags = (self.flags
            & !(flag::SF | flag::ZF | flag::PF | flag::CF | flag::OF | flag::AF))
            | zf
            | sf
            | pf
            | cf
            | af
            | of;
        res
    }

    #[inline]
    fn sub8(&mut self, a: u8, b: u8, borrow: u8) -> u8 {
        let diff = i16::from(a) - i16::from(b) - i16::from(borrow);
        let res = diff as u8;
        let cf = if diff < 0 { flag::CF } else { 0 };
        let af = if (i16::from(a & 0x0F) - i16::from(b & 0x0F) - i16::from(borrow)) < 0 {
            flag::AF
        } else {
            0
        };
        let of = if ((a ^ b) & (a ^ res) & 0x80) != 0 { flag::OF } else { 0 };
        self.flags = (self.flags
            & !(flag::SF | flag::ZF | flag::PF | flag::CF | flag::OF | flag::AF))
            | SZP8_TABLE[usize::from(res)]
            | cf
            | af
            | of;
        res
    }

    #[inline]
    fn sub16(&mut self, a: u16, b: u16, borrow: u16) -> u16 {
        let diff = i32::from(a) - i32::from(b) - i32::from(borrow);
        let res = diff as u16;
        let zf = if res == 0 { flag::ZF } else { 0 };
        let sf = if res & 0x8000 != 0 { flag::SF } else { 0 };
        let pf = SZP8_TABLE[usize::from(res as u8)] & flag::PF;
        let cf = if diff < 0 { flag::CF } else { 0 };
        let af = if (i32::from(a & 0x0F) - i32::from(b & 0x0F) - i32::from(borrow)) < 0 {
            flag::AF
        } else {
            0
        };
        let of = if ((a ^ b) & (a ^ res) & 0x8000) != 0 { flag::OF } else { 0 };
        self.flags = (self.flags
            & !(flag::SF | flag::ZF | flag::PF | flag::CF | flag::OF | flag::AF))
            | zf
            | sf
            | pf
            | cf
            | af
            | of;
        res
    }

    fn alu8(&mut self, op: u8, a: u8, b: u8) -> u8 {
        match op {
            0 => self.add8(a, b, 0),
            1 => {
                let r = a | b;
                self.logic_flags8(r);
                r
            }
            2 => self.add8(a, b, u8::from(self.has_flag(flag::CF))),
            3 => self.sub8(a, b, u8::from(self.has_flag(flag::CF))),
            4 => {
                let r = a & b;
                self.logic_flags8(r);
                r
            }
            5 | 7 => self.sub8(a, b, 0),
            6 => {
                let r = a ^ b;
                self.logic_flags8(r);
                r
            }
            _ => unreachable!(),
        }
    }

    fn alu16(&mut self, op: u8, a: u16, b: u16) -> u16 {
        match op {
            0 => self.add16(a, b, 0),
            1 => {
                let r = a | b;
                self.logic_flags16(r);
                r
            }
            2 => self.add16(a, b, u16::from(self.has_flag(flag::CF))),
            3 => self.sub16(a, b, u16::from(self.has_flag(flag::CF))),
            4 => {
                let r = a & b;
                self.logic_flags16(r);
                r
            }
            5 | 7 => self.sub16(a, b, 0),
            6 => {
                let r = a ^ b;
                self.logic_flags16(r);
                r
            }
            _ => unreachable!(),
        }
    }

    fn inc8(&mut self, a: u8) -> u8 {
        let cf = self.has_flag(flag::CF);
        let res = self.add8(a, 1, 0);
        self.put_flag(flag::CF, cf);
        res
    }

    fn dec8(&mut self, a: u8) -> u8 {
        let cf = self.has_flag(flag::CF);
        let res = self.sub8(a, 1, 0);
        self.put_flag(flag::CF, cf);
        res
    }

    fn inc16(&mut self, a: u16) -> u16 {
        let cf = self.has_flag(flag::CF);
        let res = self.add16(a, 1, 0);
        self.put_flag(flag::CF, cf);
        res
    }

    fn dec16(&mut self, a: u16) -> u16 {
        let cf = self.has_flag(flag::CF);
        let res = self.sub16(a, 1, 0);
        self.put_flag(flag::CF, cf);
        res
    }

    #[inline(always)]
    fn eval_cc(&self, cc: u8) -> bool {
        let inv = cc & 1 != 0;
        let cond = match cc >> 1 {
            0 => self.has_flag(flag::OF),
            1 => self.has_flag(flag::CF),
            2 => self.has_flag(flag::ZF),
            3 => self.has_flag(flag::CF) || self.has_flag(flag::ZF),
            4 => self.has_flag(flag::SF),
            5 => self.has_flag(flag::PF),
            6 => self.has_flag(flag::SF) != self.has_flag(flag::OF),
            7 => self.has_flag(flag::ZF) || (self.has_flag(flag::SF) != self.has_flag(flag::OF)),
            _ => unreachable!(),
        };
        cond ^ inv
    }

    // ------------------------------------------------------------------------
    // Shifts & rotates (80186/V30MZ count already masked & 0x1F)
    // ------------------------------------------------------------------------

    fn shift8(&mut self, op: u8, mut val: u8, count: u8) -> u8 {
        if count == 0 {
            return val;
        }
        match op {
            0 => {
                // ROL
                val = val.rotate_left(u32::from(count & 7));
                let cf = val & 1 != 0;
                self.put_flag(flag::CF, cf);
                self.put_flag(flag::OF, (val & 0x80 != 0) ^ cf);
            }
            1 => {
                // ROR
                val = val.rotate_right(u32::from(count & 7));
                let cf = val & 0x80 != 0;
                self.put_flag(flag::CF, cf);
                self.put_flag(flag::OF, ((val ^ (val << 1)) & 0x80) != 0);
            }
            2 => {
                // RCL (9-bit rotate left through CF; count is in 1..=31)
                let mut cf = self.has_flag(flag::CF);
                let r = if count >= 27 {
                    count - 27
                } else if count >= 18 {
                    count - 18
                } else if count >= 9 {
                    count - 9
                } else {
                    count
                };
                if r > 0 {
                    let wide = (u32::from(cf) << 8) | u32::from(val);
                    let shifted = (wide << r) | (wide >> (9 - r));
                    val = shifted as u8;
                    cf = shifted & 0x100 != 0;
                }
                self.put_flag(flag::CF, cf);
                self.put_flag(flag::OF, (val & 0x80 != 0) ^ cf);
            }
            3 => {
                // RCR (9-bit rotate right through CF; count is in 1..=31)
                let mut cf = self.has_flag(flag::CF);
                let r = if count >= 27 {
                    count - 27
                } else if count >= 18 {
                    count - 18
                } else if count >= 9 {
                    count - 9
                } else {
                    count
                };
                if r > 0 {
                    let wide = (u32::from(cf) << 8) | u32::from(val);
                    let shifted = (wide >> r) | (wide << (9 - r));
                    val = shifted as u8;
                    cf = shifted & 0x100 != 0;
                }
                self.put_flag(flag::CF, cf);
                self.put_flag(flag::OF, ((val ^ (val << 1)) & 0x80) != 0);
            }
            4 | 6 => {
                // SHL / SAL
                let cf = if count < 8 {
                    let c = ((val >> (8 - count)) & 1) != 0;
                    val <<= count;
                    c
                } else if count == 8 {
                    let c = val & 1 != 0;
                    val = 0;
                    c
                } else {
                    val = 0;
                    false
                };
                self.put_flag(flag::CF, cf);
                self.put_flag(flag::OF, (val & 0x80 != 0) ^ cf);
                self.set_szp8(val);
            }
            5 => {
                // SHR
                let msb_before = val & 0x80 != 0;
                let cf = if count < 8 {
                    let c = ((val >> (count - 1)) & 1) != 0;
                    val >>= count;
                    c
                } else if count == 8 {
                    val = 0;
                    msb_before
                } else {
                    val = 0;
                    false
                };
                self.put_flag(flag::CF, cf);
                self.put_flag(flag::OF, msb_before);
                self.set_szp8(val);
            }
            7 => {
                // SAR
                let cf = if count < 8 {
                    let c = ((val >> (count - 1)) & 1) != 0;
                    val = ((val as i8) >> count) as u8;
                    c
                } else {
                    let sign = val & 0x80 != 0;
                    val = if sign { 0xFF } else { 0x00 };
                    sign
                };
                self.put_flag(flag::CF, cf);
                self.put_flag(flag::OF, false);
                self.set_szp8(val);
            }
            _ => unreachable!(),
        }
        val
    }

    fn shift16(&mut self, op: u8, mut val: u16, count: u8) -> u16 {
        if count == 0 {
            return val;
        }
        match op {
            0 => {
                // ROL
                val = val.rotate_left(u32::from(count & 15));
                let cf = val & 1 != 0;
                self.put_flag(flag::CF, cf);
                self.put_flag(flag::OF, (val & 0x8000 != 0) ^ cf);
            }
            1 => {
                // ROR
                val = val.rotate_right(u32::from(count & 15));
                let cf = val & 0x8000 != 0;
                self.put_flag(flag::CF, cf);
                self.put_flag(flag::OF, ((val ^ (val << 1)) & 0x8000) != 0);
            }
            2 => {
                // RCL (17-bit rotate left through CF; count is in 1..=31)
                let mut cf = self.has_flag(flag::CF);
                let r = if count >= 17 { count - 17 } else { count };
                if r > 0 {
                    let wide = (u32::from(cf) << 16) | u32::from(val);
                    let shifted = (wide << r) | (wide >> (17 - r));
                    val = shifted as u16;
                    cf = shifted & 0x1_0000 != 0;
                }
                self.put_flag(flag::CF, cf);
                self.put_flag(flag::OF, (val & 0x8000 != 0) ^ cf);
            }
            3 => {
                // RCR (17-bit rotate right through CF; count is in 1..=31)
                let mut cf = self.has_flag(flag::CF);
                let r = if count >= 17 { count - 17 } else { count };
                if r > 0 {
                    let wide = (u32::from(cf) << 16) | u32::from(val);
                    let shifted = (wide >> r) | (wide << (17 - r));
                    val = shifted as u16;
                    cf = shifted & 0x1_0000 != 0;
                }
                self.put_flag(flag::CF, cf);
                self.put_flag(flag::OF, ((val ^ (val << 1)) & 0x8000) != 0);
            }
            4 | 6 => {
                // SHL / SAL
                let cf = if count < 16 {
                    let c = ((val >> (16 - count)) & 1) != 0;
                    val <<= count;
                    c
                } else if count == 16 {
                    let c = val & 1 != 0;
                    val = 0;
                    c
                } else {
                    val = 0;
                    false
                };
                self.put_flag(flag::CF, cf);
                self.put_flag(flag::OF, (val & 0x8000 != 0) ^ cf);
                self.set_szp16(val);
            }
            5 => {
                // SHR
                let msb_before = val & 0x8000 != 0;
                let cf = if count < 16 {
                    let c = ((val >> (count - 1)) & 1) != 0;
                    val >>= count;
                    c
                } else if count == 16 {
                    val = 0;
                    msb_before
                } else {
                    val = 0;
                    false
                };
                self.put_flag(flag::CF, cf);
                self.put_flag(flag::OF, msb_before);
                self.set_szp16(val);
            }
            7 => {
                // SAR
                let cf = if count < 16 {
                    let c = ((val >> (count - 1)) & 1) != 0;
                    val = ((val as i16) >> count) as u16;
                    c
                } else {
                    let sign = val & 0x8000 != 0;
                    val = if sign { 0xFFFF } else { 0x0000 };
                    sign
                };
                self.put_flag(flag::CF, cf);
                self.put_flag(flag::OF, false);
                self.set_szp16(val);
            }
            _ => unreachable!(),
        }
        val
    }

    // ------------------------------------------------------------------------
    // BCD / ASCII adjustments
    // ------------------------------------------------------------------------

    fn daa(&mut self) {
        let old_al = self.r8(0);
        let old_cf = self.has_flag(flag::CF);
        let mut al = old_al;
        let mut cf = false;
        let af = if (old_al & 0x0F) > 9 || self.has_flag(flag::AF) {
            let (next, carry) = al.overflowing_add(6);
            al = next;
            cf = old_cf || carry;
            true
        } else {
            false
        };
        if old_al > 0x99 || old_cf {
            al = al.wrapping_add(0x60);
            cf = true;
        }
        self.set_r8(0, al);
        self.set_szp8(al);
        self.put_flag(flag::AF, af);
        self.put_flag(flag::CF, cf);
    }

    fn das(&mut self) {
        let old_al = self.r8(0);
        let old_cf = self.has_flag(flag::CF);
        let mut al = old_al;
        let mut cf = false;
        let af = if (old_al & 0x0F) > 9 || self.has_flag(flag::AF) {
            let (next, borrow) = al.overflowing_sub(6);
            al = next;
            cf = old_cf || borrow;
            true
        } else {
            false
        };
        if old_al > 0x99 || old_cf {
            al = al.wrapping_sub(0x60);
            cf = true;
        }
        self.set_r8(0, al);
        self.set_szp8(al);
        self.put_flag(flag::AF, af);
        self.put_flag(flag::CF, cf);
    }

    fn aaa(&mut self) {
        let al = self.r8(0);
        let ah = self.r8(4);
        if (al & 0x0F) > 9 || self.has_flag(flag::AF) {
            let ax = self.r16(reg16::AX).wrapping_add(0x0106);
            self.set_r16(reg16::AX, (ax & 0xFF0F) | (u16::from(ah.wrapping_add(1)) << 8));
            self.set_r8(0, al.wrapping_add(6) & 0x0F);
            self.set_r8(4, ah.wrapping_add(1));
            self.put_flag(flag::AF, true);
            self.put_flag(flag::CF, true);
        } else {
            self.set_r8(0, al & 0x0F);
            self.put_flag(flag::AF, false);
            self.put_flag(flag::CF, false);
        }
    }

    fn aas(&mut self) {
        let al = self.r8(0);
        let ah = self.r8(4);
        if (al & 0x0F) > 9 || self.has_flag(flag::AF) {
            self.set_r8(0, al.wrapping_sub(6) & 0x0F);
            self.set_r8(4, ah.wrapping_sub(1));
            self.put_flag(flag::AF, true);
            self.put_flag(flag::CF, true);
        } else {
            self.set_r8(0, al & 0x0F);
            self.put_flag(flag::AF, false);
            self.put_flag(flag::CF, false);
        }
    }

    // ------------------------------------------------------------------------
    // Group 3 (0xF6 / 0xF7) and Group 5 (0xFF)
    // ------------------------------------------------------------------------

    fn exec_group3_8<B: Bus>(&mut self, bus: &mut B, seg_override: Option<usize>) -> u32 {
        let (op, loc, ea_c) = self.decode_modrm(bus, seg_override);
        match op {
            0 | 1 => {
                // TEST r/m8, imm8 (op=1 is an undocumented alias of op=0 on 8086/80186/V30MZ)
                let imm = self.fetch_u8(bus);
                let a = self.read_rm8(bus, loc);
                self.logic_flags8(a & imm);
                1 + ea_c
            }
            2 => {
                // NOT r/m8
                let a = self.read_rm8(bus, loc);
                self.write_rm8(bus, loc, !a);
                1 + ea_c
            }
            3 => {
                // NEG r/m8
                let a = self.read_rm8(bus, loc);
                let res = self.sub8(0, a, 0);
                self.write_rm8(bus, loc, res);
                1 + ea_c
            }
            4 => {
                // MUL r/m8
                let a = u16::from(self.r8(0));
                let b = u16::from(self.read_rm8(bus, loc));
                let prod = a * b;
                self.set_r16(reg16::AX, prod);
                let ovf = (prod >> 8) != 0;
                self.put_flag(flag::CF, ovf);
                self.put_flag(flag::OF, ovf);
                3 + ea_c
            }
            5 => {
                // IMUL r/m8
                let a = i16::from(self.r8(0) as i8);
                let b = i16::from(self.read_rm8(bus, loc) as i8);
                let prod = (a * b) as u16;
                self.set_r16(reg16::AX, prod);
                let ovf = i16::from(prod as u8 as i8) != (prod as i16);
                self.put_flag(flag::CF, ovf);
                self.put_flag(flag::OF, ovf);
                3 + ea_c
            }
            6 => {
                // DIV r/m8
                let div = u16::from(self.read_rm8(bus, loc));
                if div == 0 {
                    return 15 + ea_c + self.interrupt(bus, 0);
                }
                let num = self.r16(reg16::AX);
                let quot = num / div;
                if quot > 0xFF {
                    return 15 + ea_c + self.interrupt(bus, 0);
                }
                let rem = (num % div) as u8;
                self.set_r8(0, quot as u8);
                self.set_r8(4, rem);
                15 + ea_c
            }
            7 => {
                // IDIV r/m8
                let div = i16::from(self.read_rm8(bus, loc) as i8);
                if div == 0 {
                    return 17 + ea_c + self.interrupt(bus, 0);
                }
                let num = self.r16(reg16::AX) as i16;
                if num == i16::MIN && div == -1 {
                    return 17 + ea_c + self.interrupt(bus, 0);
                }
                let quot = num / div;
                // On 80186/V30MZ, valid signed 8-bit quotient range is -128..=127.
                if !(-128..=127).contains(&quot) {
                    return 17 + ea_c + self.interrupt(bus, 0);
                }
                let rem = (num % div) as i8 as u8;
                self.set_r8(0, quot as i8 as u8);
                self.set_r8(4, rem);
                17 + ea_c
            }
            _ => unreachable!(),
        }
    }

    fn exec_group3_16<B: Bus>(&mut self, bus: &mut B, seg_override: Option<usize>) -> u32 {
        let (op, loc, ea_c) = self.decode_modrm(bus, seg_override);
        match op {
            0 | 1 => {
                let imm = self.fetch_u16(bus);
                let a = self.read_rm16(bus, loc);
                self.logic_flags16(a & imm);
                1 + ea_c
            }
            2 => {
                let a = self.read_rm16(bus, loc);
                self.write_rm16(bus, loc, !a);
                1 + ea_c
            }
            3 => {
                let a = self.read_rm16(bus, loc);
                let res = self.sub16(0, a, 0);
                self.write_rm16(bus, loc, res);
                1 + ea_c
            }
            4 => {
                let a = u32::from(self.r16(reg16::AX));
                let b = u32::from(self.read_rm16(bus, loc));
                let prod = a * b;
                self.set_r16(reg16::AX, prod as u16);
                self.set_r16(reg16::DX, (prod >> 16) as u16);
                let ovf = (prod >> 16) != 0;
                self.put_flag(flag::CF, ovf);
                self.put_flag(flag::OF, ovf);
                3 + ea_c
            }
            5 => {
                let a = i32::from(self.r16(reg16::AX) as i16);
                let b = i32::from(self.read_rm16(bus, loc) as i16);
                let prod = (a * b) as u32;
                let lo = prod as u16;
                let hi = (prod >> 16) as u16;
                self.set_r16(reg16::AX, lo);
                self.set_r16(reg16::DX, hi);
                let ovf = i32::from(lo as i16) != (prod as i32);
                self.put_flag(flag::CF, ovf);
                self.put_flag(flag::OF, ovf);
                3 + ea_c
            }
            6 => {
                let div = u32::from(self.read_rm16(bus, loc));
                if div == 0 {
                    return 23 + ea_c + self.interrupt(bus, 0);
                }
                let num = (u32::from(self.r16(reg16::DX)) << 16) | u32::from(self.r16(reg16::AX));
                let quot = num / div;
                if quot > 0xFFFF {
                    return 23 + ea_c + self.interrupt(bus, 0);
                }
                let rem = (num % div) as u16;
                self.set_r16(reg16::AX, quot as u16);
                self.set_r16(reg16::DX, rem);
                23 + ea_c
            }
            7 => {
                let div = i32::from(self.read_rm16(bus, loc) as i16);
                if div == 0 {
                    return 24 + ea_c + self.interrupt(bus, 0);
                }
                let num = ((i32::from(self.r16(reg16::DX) as i16)) << 16)
                    | i32::from(self.r16(reg16::AX));
                if num == i32::MIN && div == -1 {
                    return 24 + ea_c + self.interrupt(bus, 0);
                }
                let quot = num / div;
                if !(-32768..=32767).contains(&quot) {
                    return 24 + ea_c + self.interrupt(bus, 0);
                }
                let rem = (num % div) as i16 as u16;
                self.set_r16(reg16::AX, quot as i16 as u16);
                self.set_r16(reg16::DX, rem);
                24 + ea_c
            }
            _ => unreachable!(),
        }
    }

    fn exec_group5<B: Bus>(&mut self, bus: &mut B, seg_override: Option<usize>) -> u32 {
        let (op, loc, ea_c) = self.decode_modrm(bus, seg_override);
        match op {
            0 => {
                let v = self.inc16(self.read_rm16(bus, loc));
                self.write_rm16(bus, loc, v);
                1 + ea_c + usize::from(!matches!(loc, RmLoc::Reg(_))) as u32 * 2
            }
            1 => {
                let v = self.dec16(self.read_rm16(bus, loc));
                self.write_rm16(bus, loc, v);
                1 + ea_c + usize::from(!matches!(loc, RmLoc::Reg(_))) as u32 * 2
            }
            2 => {
                // CALL r/m16
                let target = self.read_rm16(bus, loc);
                self.push(bus, self.ip);
                self.ip = target;
                6 + ea_c
            }
            3 => {
                // CALL m16:16
                if let RmLoc::Mem { seg: s, off } = loc {
                    let new_ip = self.mem_read_u16(bus, s, off);
                    let new_cs = self.mem_read_u16(bus, s, off.wrapping_add(2));
                    self.push(bus, self.sreg[seg::CS]);
                    self.push(bus, self.ip);
                    self.ip = new_ip;
                    self.sreg[seg::CS] = new_cs;
                }
                11 + ea_c
            }
            4 => {
                // JMP r/m16
                self.ip = self.read_rm16(bus, loc);
                5 + ea_c
            }
            5 => {
                // JMP m16:16
                if let RmLoc::Mem { seg: s, off } = loc {
                    self.ip = self.mem_read_u16(bus, s, off);
                    self.sreg[seg::CS] = self.mem_read_u16(bus, s, off.wrapping_add(2));
                }
                10 + ea_c
            }
            6 | 7 => {
                // PUSH r/m16 (op=7 is an alias)
                let v = self.read_rm16(bus, loc);
                self.push(bus, v);
                2 + ea_c
            }
            _ => unreachable!(),
        }
    }

    // ------------------------------------------------------------------------
    // String instructions (one iteration per step when REP-prefixed so
    // hardware timers, DMA, and interrupts remain cycle-granular)
    // ------------------------------------------------------------------------

    #[inline]
    fn str_delta(&self, word: bool) -> u16 {
        let step = if word { 2u16 } else { 1u16 };
        if self.has_flag(flag::DF) { step.wrapping_neg() } else { step }
    }

    #[allow(clippy::too_many_arguments)]
    fn exec_string_movs<B: Bus>(
        &mut self,
        bus: &mut B,
        word: bool,
        seg_override: Option<usize>,
        rep: RepMode,
        start_ip: u16,
        prefix_cycles: u32,
        rep_budget: u32,
    ) -> u32 {
        let src_seg = seg_override.unwrap_or(seg::DS);
        let si = self.gpr[reg16::SI];
        let di = self.gpr[reg16::DI];
        if rep != RepMode::None {
            let cx = self.gpr[reg16::CX];
            if cx == 0 {
                return 5;
            }
            let iter_cycles = prefix_cycles + 5;
            if cx > 1
                && rep_budget >= iter_cycles * 2
                && self.prefetch_len == 0
                && !self.has_flag(flag::DF)
                && Self::phys(self.sreg[seg::CS], start_ip) >= 0x1_0000
                && Self::phys(self.sreg[seg::CS], self.ip) >= 0x1_0000
            {
                let count = (rep_budget / iter_cycles).min(u32::from(cx)) as u16;
                let total_bytes = usize::from(count) * if word { 2 } else { 1 };
                if usize::from(si) + total_bytes <= 0x1_0000
                    && usize::from(di) + total_bytes <= 0x1_0000
                {
                    let src_phys = Self::phys(self.sreg[src_seg], si);
                    let dst_phys = Self::phys(self.sreg[seg::ES], di);
                    if bus.try_rep_movs(src_phys, dst_phys, word, usize::from(count)) {
                        let rem = cx - count;
                        self.gpr[reg16::CX] = rem;
                        self.gpr[reg16::SI] = si.wrapping_add(total_bytes as u16);
                        self.gpr[reg16::DI] = di.wrapping_add(total_bytes as u16);
                        if rem != 0 {
                            self.ip = start_ip;
                        }
                        return (u32::from(count) - 1) * iter_cycles + 5;
                    }
                }
            }
            self.gpr[reg16::CX] = cx.wrapping_sub(1);
            if self.gpr[reg16::CX] != 0 {
                self.ip = start_ip;
            }
        }
        if word {
            let v = self.mem_read_u16(bus, src_seg, si);
            self.mem_write_u16(bus, seg::ES, di, v);
        } else {
            let v = self.mem_read_u8(bus, src_seg, si);
            self.mem_write_u8(bus, seg::ES, di, v);
        }
        let d = self.str_delta(word);
        self.gpr[reg16::SI] = si.wrapping_add(d);
        self.gpr[reg16::DI] = di.wrapping_add(d);
        5
    }

    fn exec_string_cmps<B: Bus>(
        &mut self,
        bus: &mut B,
        word: bool,
        seg_override: Option<usize>,
        rep: RepMode,
        start_ip: u16,
    ) -> u32 {
        if rep != RepMode::None && self.gpr[reg16::CX] == 0 {
            return 5;
        }
        let src_seg = seg_override.unwrap_or(seg::DS);
        let si = self.gpr[reg16::SI];
        let di = self.gpr[reg16::DI];
        if word {
            let a = self.mem_read_u16(bus, src_seg, si);
            let b = self.mem_read_u16(bus, seg::ES, di);
            let _ = self.sub16(a, b, 0);
        } else {
            let a = self.mem_read_u8(bus, src_seg, si);
            let b = self.mem_read_u8(bus, seg::ES, di);
            let _ = self.sub8(a, b, 0);
        }
        let d = self.str_delta(word);
        self.gpr[reg16::SI] = si.wrapping_add(d);
        self.gpr[reg16::DI] = di.wrapping_add(d);
        if rep != RepMode::None {
            self.gpr[reg16::CX] = self.gpr[reg16::CX].wrapping_sub(1);
            let keep_going = match rep {
                RepMode::RepE => self.has_flag(flag::ZF),
                RepMode::RepNe => !self.has_flag(flag::ZF),
                RepMode::None => false,
            };
            if self.gpr[reg16::CX] != 0 && keep_going {
                self.ip = start_ip;
            }
        }
        6
    }

    fn exec_string_stos<B: Bus>(
        &mut self,
        bus: &mut B,
        word: bool,
        rep: RepMode,
        start_ip: u16,
        prefix_cycles: u32,
        rep_budget: u32,
    ) -> u32 {
        let di = self.gpr[reg16::DI];
        if rep != RepMode::None {
            let cx = self.gpr[reg16::CX];
            if cx == 0 {
                return 3;
            }
            let iter_cycles = prefix_cycles + 3;
            if cx > 1
                && rep_budget >= iter_cycles * 2
                && self.prefetch_len == 0
                && !self.has_flag(flag::DF)
                && Self::phys(self.sreg[seg::CS], start_ip) >= 0x1_0000
                && Self::phys(self.sreg[seg::CS], self.ip) >= 0x1_0000
            {
                let count = (rep_budget / iter_cycles).min(u32::from(cx)) as u16;
                let total_bytes = usize::from(count) * if word { 2 } else { 1 };
                if usize::from(di) + total_bytes <= 0x1_0000 {
                    let dst_phys = Self::phys(self.sreg[seg::ES], di);
                    if bus.try_rep_stos(dst_phys, self.r16(reg16::AX), word, usize::from(count)) {
                        let rem = cx - count;
                        self.gpr[reg16::CX] = rem;
                        self.gpr[reg16::DI] = di.wrapping_add(total_bytes as u16);
                        if rem != 0 {
                            self.ip = start_ip;
                        }
                        return (u32::from(count) - 1) * iter_cycles + 3;
                    }
                }
            }
            self.gpr[reg16::CX] = cx.wrapping_sub(1);
            if self.gpr[reg16::CX] != 0 {
                self.ip = start_ip;
            }
        }
        if word {
            self.mem_write_u16(bus, seg::ES, di, self.r16(reg16::AX));
        } else {
            self.mem_write_u8(bus, seg::ES, di, self.r8(0));
        }
        self.gpr[reg16::DI] = di.wrapping_add(self.str_delta(word));
        3
    }

    fn exec_string_lods<B: Bus>(
        &mut self,
        bus: &mut B,
        word: bool,
        seg_override: Option<usize>,
        rep: RepMode,
        start_ip: u16,
    ) -> u32 {
        if rep != RepMode::None {
            if self.gpr[reg16::CX] == 0 {
                return 3;
            }
            self.gpr[reg16::CX] = self.gpr[reg16::CX].wrapping_sub(1);
            if self.gpr[reg16::CX] != 0 {
                self.ip = start_ip;
            }
        }
        let src_seg = seg_override.unwrap_or(seg::DS);
        let si = self.gpr[reg16::SI];
        if word {
            let v = self.mem_read_u16(bus, src_seg, si);
            self.set_r16(reg16::AX, v);
        } else {
            let v = self.mem_read_u8(bus, src_seg, si);
            self.set_r8(0, v);
        }
        self.gpr[reg16::SI] = si.wrapping_add(self.str_delta(word));
        3
    }

    fn exec_string_scas<B: Bus>(
        &mut self,
        bus: &mut B,
        word: bool,
        rep: RepMode,
        start_ip: u16,
    ) -> u32 {
        if rep != RepMode::None && self.gpr[reg16::CX] == 0 {
            return 4;
        }
        let di = self.gpr[reg16::DI];
        if word {
            let a = self.r16(reg16::AX);
            let b = self.mem_read_u16(bus, seg::ES, di);
            let _ = self.sub16(a, b, 0);
        } else {
            let a = self.r8(0);
            let b = self.mem_read_u8(bus, seg::ES, di);
            let _ = self.sub8(a, b, 0);
        }
        self.gpr[reg16::DI] = di.wrapping_add(self.str_delta(word));
        if rep != RepMode::None {
            self.gpr[reg16::CX] = self.gpr[reg16::CX].wrapping_sub(1);
            let keep_going = match rep {
                RepMode::RepE => self.has_flag(flag::ZF),
                RepMode::RepNe => !self.has_flag(flag::ZF),
                RepMode::None => false,
            };
            if self.gpr[reg16::CX] != 0 && keep_going {
                self.ip = start_ip;
            }
        }
        4
    }

    fn exec_string_ins<B: Bus>(
        &mut self,
        bus: &mut B,
        word: bool,
        rep: RepMode,
        start_ip: u16,
    ) -> u32 {
        if rep != RepMode::None {
            if self.gpr[reg16::CX] == 0 {
                return 6;
            }
            self.gpr[reg16::CX] = self.gpr[reg16::CX].wrapping_sub(1);
            if self.gpr[reg16::CX] != 0 {
                self.ip = start_ip;
            }
        }
        let port = self.r16(reg16::DX);
        let di = self.gpr[reg16::DI];
        if word {
            let v = bus.in_u16(port);
            self.mem_write_u16(bus, seg::ES, di, v);
        } else {
            let v = bus.in_u8(port);
            self.mem_write_u8(bus, seg::ES, di, v);
        }
        self.gpr[reg16::DI] = di.wrapping_add(self.str_delta(word));
        6
    }

    fn exec_string_outs<B: Bus>(
        &mut self,
        bus: &mut B,
        word: bool,
        seg_override: Option<usize>,
        rep: RepMode,
        start_ip: u16,
    ) -> u32 {
        if rep != RepMode::None {
            if self.gpr[reg16::CX] == 0 {
                return 6;
            }
            self.gpr[reg16::CX] = self.gpr[reg16::CX].wrapping_sub(1);
            if self.gpr[reg16::CX] != 0 {
                self.ip = start_ip;
            }
        }
        let port = self.r16(reg16::DX);
        let src_seg = seg_override.unwrap_or(seg::DS);
        let si = self.gpr[reg16::SI];
        if word {
            let v = self.mem_read_u16(bus, src_seg, si);
            bus.out_u16(port, v);
        } else {
            let v = self.mem_read_u8(bus, src_seg, si);
            bus.out_u8(port, v);
        }
        self.gpr[reg16::SI] = si.wrapping_add(self.str_delta(word));
        6
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FlatBus {
        ram: Vec<u8>,
        ports: [u8; 256],
        pending_irq: Option<u8>,
    }

    impl FlatBus {
        fn new() -> Self {
            Self { ram: vec![0; 1 << 20], ports: [0; 256], pending_irq: None }
        }

        fn load(&mut self, addr: u32, bytes: &[u8]) {
            let a = addr as usize;
            self.ram[a..a + bytes.len()].copy_from_slice(bytes);
        }
    }

    impl Bus for FlatBus {
        fn read_u8(&mut self, addr: u32) -> u8 {
            self.ram[(addr & 0xF_FFFF) as usize]
        }

        fn write_u8(&mut self, addr: u32, val: u8) {
            self.ram[(addr & 0xF_FFFF) as usize] = val;
        }

        fn in_u8(&mut self, port: u16) -> u8 {
            self.ports[(port & 0xFF) as usize]
        }

        fn out_u8(&mut self, port: u16, val: u8) {
            self.ports[(port & 0xFF) as usize] = val;
        }

        fn poll_irq(&mut self) -> Option<u8> {
            self.pending_irq.take()
        }
    }

    #[test]
    fn reset_state_matches_v30mz_power_on_defaults() {
        let cpu = V30mz::new();
        assert_eq!(cpu.sreg[seg::CS], 0xFFFF);
        assert_eq!(cpu.ip, 0x0000);
        assert_eq!(cpu.flags, 0xF002);
    }

    #[test]
    fn push_sp_pushes_original_pre_decrement_sp_like_80186() {
        let mut bus = FlatBus::new();
        let mut cpu = V30mz::new();
        cpu.sreg[seg::CS] = 0;
        cpu.sreg[seg::SS] = 0;
        cpu.gpr[reg16::SP] = 0x1000;
        bus.load(0, &[0x54]); // PUSH SP
        cpu.step(&mut bus);
        assert_eq!(cpu.gpr[reg16::SP], 0x0FFE);
        assert_eq!(bus.read_u16(0x0FFE), 0x1000);
    }

    #[test]
    fn shift_count_is_masked_to_five_bits_on_v30mz() {
        let mut bus = FlatBus::new();
        let mut cpu = V30mz::new();
        cpu.sreg[seg::CS] = 0;
        cpu.set_r16(reg16::AX, 0x0001);
        cpu.set_r8(1, 33); // CL = 33 -> masked to 1
        bus.load(0, &[0xD3, 0xE0]); // SHL AX, CL
        cpu.step(&mut bus);
        assert_eq!(cpu.r16(reg16::AX), 0x0002);
    }

    #[test]
    fn imul_three_operand_and_push_imm_work_as_80186() {
        let mut bus = FlatBus::new();
        let mut cpu = V30mz::new();
        cpu.sreg[seg::CS] = 0;
        cpu.sreg[seg::SS] = 0;
        cpu.gpr[reg16::SP] = 0x2000;
        cpu.set_r16(reg16::BX, (-7i16) as u16);
        // IMUL AX, BX, 6  ; PUSH -2 ; POP CX
        bus.load(0, &[0x6B, 0xC3, 0x06, 0x6A, 0xFE, 0x59]);
        cpu.step(&mut bus);
        assert_eq!(cpu.r16(reg16::AX) as i16, -42);
        assert!(!cpu.has_flag(flag::OF));
        cpu.step(&mut bus);
        cpu.step(&mut bus);
        assert_eq!(cpu.r16(reg16::CX), 0xFFFE);
    }

    #[test]
    fn div_by_zero_triggers_interrupt_zero() {
        let mut bus = FlatBus::new();
        let mut cpu = V30mz::new();
        cpu.sreg[seg::CS] = 0;
        cpu.sreg[seg::SS] = 0;
        cpu.ip = 0x0100;
        cpu.gpr[reg16::SP] = 0x1000;
        // IVT[0] -> 0000:0200
        bus.write_u16(0, 0x0200);
        bus.write_u16(2, 0x0000);
        cpu.set_r16(reg16::AX, 100);
        cpu.set_r8(1, 0); // CL = 0
        bus.load(0x0100, &[0xF6, 0xF1]); // DIV CL
        cpu.step(&mut bus);
        assert_eq!(cpu.ip, 0x0200);
        assert_eq!(cpu.sreg[seg::CS], 0x0000);
        assert!(!cpu.has_flag(flag::IF));
    }

    #[test]
    fn rep_movsw_copies_memory_and_stops_when_cx_reaches_zero() {
        let mut bus = FlatBus::new();
        let mut cpu = V30mz::new();
        cpu.sreg[seg::CS] = 0;
        cpu.sreg[seg::DS] = 0;
        cpu.sreg[seg::ES] = 0;
        cpu.gpr[reg16::SI] = 0x0100;
        cpu.gpr[reg16::DI] = 0x0200;
        cpu.gpr[reg16::CX] = 3;
        bus.load(0x0100, &[1, 2, 3, 4, 5, 6]);
        bus.load(0, &[0xF3, 0xA5]); // REP MOVSW
        for _ in 0..3 {
            cpu.step(&mut bus);
        }
        assert_eq!(cpu.gpr[reg16::CX], 0);
        assert_eq!(cpu.ip, 2);
        assert_eq!(&bus.ram[0x0200..0x0206], &[1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn sti_inhibits_hardware_interrupt_for_one_instruction() {
        let mut bus = FlatBus::new();
        let mut cpu = V30mz::new();
        cpu.sreg[seg::CS] = 0;
        cpu.sreg[seg::SS] = 0;
        cpu.gpr[reg16::SP] = 0x1000;
        bus.write_u16(8 * 4, 0x0400);
        bus.write_u16(8 * 4 + 2, 0x0000);
        // STI ; INC AX ; NOP
        bus.load(0, &[0xFB, 0x40, 0x90]);
        cpu.step(&mut bus); // STI
        bus.pending_irq = Some(8);
        cpu.step(&mut bus); // INC AX must execute before IRQ 8
        assert_eq!(cpu.r16(reg16::AX), 1);
        assert_eq!(cpu.ip, 2);
        cpu.step(&mut bus); // IRQ 8 now fires
        assert_eq!(cpu.ip, 0x0400);
    }

    #[test]
    fn pusha_popa_and_enter_leave_preserve_frames() {
        let mut bus = FlatBus::new();
        let mut cpu = V30mz::new();
        cpu.sreg[seg::CS] = 0;
        cpu.sreg[seg::SS] = 0;
        cpu.gpr[reg16::SP] = 0x2000;
        cpu.gpr[reg16::AX] = 0x1111;
        cpu.gpr[reg16::BX] = 0x2222;
        cpu.gpr[reg16::CX] = 0x3333;
        cpu.gpr[reg16::DX] = 0x4444;
        cpu.gpr[reg16::BP] = 0x5555;
        cpu.gpr[reg16::SI] = 0x6666;
        cpu.gpr[reg16::DI] = 0x7777;
        // PUSHA ; ENTER 8, 0 ; LEAVE ; POPA
        bus.load(0, &[0x60, 0xC8, 0x08, 0x00, 0x00, 0xC9, 0x61]);
        cpu.step(&mut bus); // PUSHA
        assert_eq!(cpu.gpr[reg16::SP], 0x1FF0);
        cpu.step(&mut bus); // ENTER 8, 0
        assert_eq!(cpu.gpr[reg16::BP], 0x1FEE);
        assert_eq!(cpu.gpr[reg16::SP], 0x1FE6);
        cpu.step(&mut bus); // LEAVE
        assert_eq!(cpu.gpr[reg16::BP], 0x5555);
        assert_eq!(cpu.gpr[reg16::SP], 0x1FF0);
        cpu.gpr[reg16::AX] = 0;
        cpu.step(&mut bus); // POPA
        assert_eq!(cpu.gpr[reg16::AX], 0x1111);
        assert_eq!(cpu.gpr[reg16::DI], 0x7777);
        assert_eq!(cpu.gpr[reg16::SP], 0x2000);
    }

    #[test]
    fn hlt_idles_until_unmasked_interrupt_arrives() {
        let mut bus = FlatBus::new();
        let mut cpu = V30mz::new();
        cpu.sreg[seg::CS] = 0;
        cpu.sreg[seg::SS] = 0;
        cpu.gpr[reg16::SP] = 0x1000;
        cpu.put_flag(flag::IF, true);
        bus.write_u16(0x20 * 4, 0x0500);
        bus.load(0, &[0xF4, 0x40]); // HLT ; INC AX
        cpu.step(&mut bus);
        assert!(cpu.halted);
        cpu.step(&mut bus);
        assert!(cpu.halted);
        assert_eq!(cpu.ip, 1);
        bus.pending_irq = Some(0x20);
        cpu.step(&mut bus);
        assert!(!cpu.halted);
        assert_eq!(cpu.ip, 0x0500);
    }

    #[test]
    fn salc_and_daa_produce_documented_results() {
        let mut bus = FlatBus::new();
        let mut cpu = V30mz::new();
        cpu.sreg[seg::CS] = 0;
        cpu.put_flag(flag::CF, true);
        bus.load(0, &[0xD6]); // SALC
        cpu.step(&mut bus);
        assert_eq!(cpu.r8(0), 0xFF);

        // 0x15 + 0x27 = 0x3C -> DAA -> 0x42
        cpu.set_r8(0, 0x15);
        bus.load(1, &[0x04, 0x27, 0x27]); // ADD AL, 0x27 ; DAA
        cpu.step(&mut bus);
        cpu.step(&mut bus);
        assert_eq!(cpu.r8(0), 0x42);
        assert!(!cpu.has_flag(flag::CF));
    }

    #[test]
    fn segment_wraparound_word_access_stays_within_segment() {
        let mut bus = FlatBus::new();
        let mut cpu = V30mz::new();
        cpu.sreg[seg::CS] = 0;
        cpu.sreg[seg::DS] = 0x1000;
        bus.write_u8(0x1FFFF, 0x34);
        bus.write_u8(0x10000, 0x12);
        bus.load(0, &[0xA1, 0xFF, 0xFF]); // MOV AX, [0xFFFF]
        cpu.step(&mut bus);
        assert_eq!(cpu.r16(reg16::AX), 0x1234);
    }

    #[test]
    fn hlt_wakes_on_pending_irq_even_when_if_is_clear() {
        let mut bus = FlatBus::new();
        let mut cpu = V30mz::new();
        cpu.sreg[seg::CS] = 0;
        cpu.sreg[seg::SS] = 0;
        cpu.gpr[reg16::SP] = 0x1000;
        cpu.put_flag(flag::IF, false);
        bus.write_u16(0x20 * 4, 0x0500);
        bus.load(0, &[0xF4, 0x40]); // HLT ; INC AX
        cpu.step(&mut bus);
        assert!(cpu.halted);
        assert_eq!(cpu.ip, 1);

        // An enabled pending interrupt wakes the WonderSwan V30MZ out of HLT
        // even with IF == 0, resuming at INC AX without entering the ISR.
        bus.pending_irq = Some(0x20);
        cpu.step(&mut bus);
        assert!(!cpu.halted);
        assert_eq!(cpu.ip, 2);
        assert_eq!(cpu.r16(reg16::AX), 1);
    }

    #[test]
    fn out_to_rom_bank_preserves_prefetched_following_jump() {
        struct BankSwitchBus {
            mem: Vec<u8>,
            switched: bool,
        }
        impl Bus for BankSwitchBus {
            fn read_u8(&mut self, addr: u32) -> u8 {
                let a = (addr & 0xF_FFFF) as usize;
                if self.switched && a >= 0xF_0000 { 0xFF } else { self.mem[a] }
            }
            fn write_u8(&mut self, addr: u32, val: u8) {
                self.mem[(addr & 0xF_FFFF) as usize] = val;
            }
            fn in_u8(&mut self, _port: u16) -> u8 {
                0
            }
            fn out_u8(&mut self, port: u16, _val: u8) {
                if (port & 0xFF) == 0xC0 {
                    self.switched = true;
                }
            }
        }

        let mut bus = BankSwitchBus { mem: vec![0; 0x10_0000], switched: false };
        // At FFFE:0000 (phys FFFE0): MOV AL, 0x0E ; OUT 0xC0, AL ; JMP FAR 2000:0000
        let stub: &[u8] = &[0xB0, 0x0E, 0xE6, 0xC0, 0xEA, 0x00, 0x00, 0x00, 0x20];
        bus.mem[0xF_FFE0..0xF_FFE0 + stub.len()].copy_from_slice(stub);
        // At 2000:0000 (phys 20000): MOV AX, 0x1234
        bus.mem[0x2_0000..0x2_0003].copy_from_slice(&[0xB8, 0x34, 0x12]);

        let mut cpu = V30mz::new();
        cpu.sreg[seg::CS] = 0xFFFE;
        cpu.ip = 0x0000;
        cpu.step(&mut bus); // MOV AL, 0x0E
        cpu.step(&mut bus); // OUT 0xC0, AL (unmaps segment 0xF!)
        assert!(bus.switched);
        cpu.step(&mut bus); // JMP FAR 2000:0000 fetched from prefetch queue
        assert_eq!(cpu.sreg[seg::CS], 0x2000);
        assert_eq!(cpu.ip, 0x0000);
        cpu.step(&mut bus); // MOV AX, 0x1234 from new target
        assert_eq!(cpu.r16(reg16::AX), 0x1234);
    }

    #[test]
    fn o1_shift8_and_shift16_match_iterative_reference_for_all_ops_and_counts() {
        fn ref_shift8(cpu: &mut V30mz, op: u8, mut val: u8, count: u8) -> u8 {
            if count == 0 {
                return val;
            }
            match op {
                0 => {
                    let mut cf = false;
                    for _ in 0..count {
                        cf = val & 0x80 != 0;
                        val = (val << 1) | u8::from(cf);
                    }
                    cpu.put_flag(flag::CF, cf);
                    cpu.put_flag(flag::OF, (val & 0x80 != 0) ^ cf);
                }
                1 => {
                    let mut cf = false;
                    for _ in 0..count {
                        cf = val & 1 != 0;
                        val = (val >> 1) | (u8::from(cf) << 7);
                    }
                    cpu.put_flag(flag::CF, cf);
                    cpu.put_flag(flag::OF, ((val ^ (val << 1)) & 0x80) != 0);
                }
                2 => {
                    let mut cf = cpu.has_flag(flag::CF);
                    for _ in 0..count {
                        let new_cf = val & 0x80 != 0;
                        val = (val << 1) | u8::from(cf);
                        cf = new_cf;
                    }
                    cpu.put_flag(flag::CF, cf);
                    cpu.put_flag(flag::OF, (val & 0x80 != 0) ^ cf);
                }
                3 => {
                    let mut cf = cpu.has_flag(flag::CF);
                    for _ in 0..count {
                        let new_cf = val & 1 != 0;
                        val = (val >> 1) | (u8::from(cf) << 7);
                        cf = new_cf;
                    }
                    cpu.put_flag(flag::CF, cf);
                    cpu.put_flag(flag::OF, ((val ^ (val << 1)) & 0x80) != 0);
                }
                4 | 6 => {
                    let mut cf = false;
                    for _ in 0..count {
                        cf = val & 0x80 != 0;
                        val <<= 1;
                    }
                    cpu.put_flag(flag::CF, cf);
                    cpu.put_flag(flag::OF, (val & 0x80 != 0) ^ cf);
                    cpu.set_szp8(val);
                }
                5 => {
                    let msb_before = val & 0x80 != 0;
                    let mut cf = false;
                    for _ in 0..count {
                        cf = val & 1 != 0;
                        val >>= 1;
                    }
                    cpu.put_flag(flag::CF, cf);
                    cpu.put_flag(flag::OF, msb_before);
                    cpu.set_szp8(val);
                }
                7 => {
                    let mut cf = false;
                    for _ in 0..count {
                        cf = val & 1 != 0;
                        val = ((val as i8) >> 1) as u8;
                    }
                    cpu.put_flag(flag::CF, cf);
                    cpu.put_flag(flag::OF, false);
                    cpu.set_szp8(val);
                }
                _ => unreachable!(),
            }
            val
        }

        fn ref_shift16(cpu: &mut V30mz, op: u8, mut val: u16, count: u8) -> u16 {
            if count == 0 {
                return val;
            }
            match op {
                0 => {
                    let mut cf = false;
                    for _ in 0..count {
                        cf = val & 0x8000 != 0;
                        val = (val << 1) | u16::from(cf);
                    }
                    cpu.put_flag(flag::CF, cf);
                    cpu.put_flag(flag::OF, (val & 0x8000 != 0) ^ cf);
                }
                1 => {
                    let mut cf = false;
                    for _ in 0..count {
                        cf = val & 1 != 0;
                        val = (val >> 1) | (u16::from(cf) << 15);
                    }
                    cpu.put_flag(flag::CF, cf);
                    cpu.put_flag(flag::OF, ((val ^ (val << 1)) & 0x8000) != 0);
                }
                2 => {
                    let mut cf = cpu.has_flag(flag::CF);
                    for _ in 0..count {
                        let new_cf = val & 0x8000 != 0;
                        val = (val << 1) | u16::from(cf);
                        cf = new_cf;
                    }
                    cpu.put_flag(flag::CF, cf);
                    cpu.put_flag(flag::OF, (val & 0x8000 != 0) ^ cf);
                }
                3 => {
                    let mut cf = cpu.has_flag(flag::CF);
                    for _ in 0..count {
                        let new_cf = val & 1 != 0;
                        val = (val >> 1) | (u16::from(cf) << 15);
                        cf = new_cf;
                    }
                    cpu.put_flag(flag::CF, cf);
                    cpu.put_flag(flag::OF, ((val ^ (val << 1)) & 0x8000) != 0);
                }
                4 | 6 => {
                    let mut cf = false;
                    for _ in 0..count {
                        cf = val & 0x8000 != 0;
                        val <<= 1;
                    }
                    cpu.put_flag(flag::CF, cf);
                    cpu.put_flag(flag::OF, (val & 0x8000 != 0) ^ cf);
                    cpu.set_szp16(val);
                }
                5 => {
                    let msb_before = val & 0x8000 != 0;
                    let mut cf = false;
                    for _ in 0..count {
                        cf = val & 1 != 0;
                        val >>= 1;
                    }
                    cpu.put_flag(flag::CF, cf);
                    cpu.put_flag(flag::OF, msb_before);
                    cpu.set_szp16(val);
                }
                7 => {
                    let mut cf = false;
                    for _ in 0..count {
                        cf = val & 1 != 0;
                        val = ((val as i16) >> 1) as u16;
                    }
                    cpu.put_flag(flag::CF, cf);
                    cpu.put_flag(flag::OF, false);
                    cpu.set_szp16(val);
                }
                _ => unreachable!(),
            }
            val
        }

        // Exhaustive 8-bit check across all 8 ops, counts 0..32, initial CF, and values 0..=255.
        for op in 0..8u8 {
            for count in 0..32u8 {
                for init_cf in [false, true] {
                    for val in 0..=255u8 {
                        let mut a = V30mz::new();
                        let mut b = V30mz::new();
                        a.put_flag(flag::CF, init_cf);
                        b.put_flag(flag::CF, init_cf);
                        let got = a.shift8(op, val, count);
                        let want = ref_shift8(&mut b, op, val, count);
                        assert_eq!(
                            (got, a.flags),
                            (want, b.flags),
                            "shift8 op={op} val={val:#04x} count={count} cf={init_cf}"
                        );
                    }
                }
            }
        }

        // Comprehensive 16-bit check across edge patterns and deterministic pseudo-random values.
        let mut samples = vec![
            0x0000u16, 0x0001, 0x0002, 0x007F, 0x0080, 0x00FF, 0x0100, 0x5555, 0x7FFF, 0x8000,
            0x8001, 0xAAAA, 0xC000, 0xFF00, 0xFFFE, 0xFFFF,
        ];
        let mut seed = 0x0123_4567_89AB_CDEFu64;
        for _ in 0..64 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            samples.push((seed >> 48) as u16);
        }
        for op in 0..8u8 {
            for count in 0..32u8 {
                for init_cf in [false, true] {
                    for &val in &samples {
                        let mut a = V30mz::new();
                        let mut b = V30mz::new();
                        a.put_flag(flag::CF, init_cf);
                        b.put_flag(flag::CF, init_cf);
                        let got = a.shift16(op, val, count);
                        let want = ref_shift16(&mut b, op, val, count);
                        assert_eq!(
                            (got, a.flags),
                            (want, b.flags),
                            "shift16 op={op} val={val:#06x} count={count} cf={init_cf}"
                        );
                    }
                }
            }
        }
    }
}
