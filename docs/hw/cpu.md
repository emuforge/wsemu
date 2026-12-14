# NEC V30MZ CPU

The Bandai WonderSwan, WonderSwan Color, and SwanCrystal run a 16-bit NEC V30MZ core inside the
ASWAN, SPHINX, and SPHINX2 SoCs, clocked at **3.072 MHz** (256 cycles per scanline x 159 scanlines
= 40,704 cycles per frame, ~75.47 Hz). `wsemu` implements the CPU in `crates/wsemu-core/src/cpu.rs`
behind the `Bus` trait with `#![forbid(unsafe_code)]`.

## Programmer's model

### Registers and addressing

- **General registers (`gpr[8]`):** `AX` (0), `CX` (1), `DX` (2), `BX` (3), `SP` (4), `BP` (5),
  `SI` (6), `DI` (7), matching ModR/M encoding, with 8-bit views `AL..BL` and `AH..BH`.
- **Segment registers (`sreg[4]`):** `ES` (0), `CS` (1), `SS` (2), `DS` (3).
- **20-bit physical addressing:** `phys = ((u32::from(seg) << 4) + u32::from(off)) & 0xF_FFFF`.
  When a 16-bit memory access starts at segment offset `0xFFFF`, the low byte is read/written at
  offset `0xFFFF` and the high byte wraps to offset `0x0000` within the **same** 64 KiB segment
  (handled explicitly by `V30mz` rather than crossing into the next segment).
- **Power-on / hand-off state:** `CS = 0xFFFF`, `IP = 0x0000` (physical `0xFFFF0`),
  `DS = ES = SS = 0x0000`, `SP = 0x2000` (set by `boot::apply_handoff`), `FLAGS = 0xF002`.

### `FLAGS` register layout

| Bit | Name | Purpose |
|---|---|---|
| `0` | `CF` | Carry flag |
| `1` | Fixed `1` | Always reads `1` (`flag::FIXED_ONE = 0xF002`) |
| `2` | `PF` | Even parity of low 8 bits of result |
| `3`, `5` | Fixed `0` | Always read `0` |
| `4` | `AF` | Auxiliary (BCD nibble) carry flag |
| `6` | `ZF` | Zero flag |
| `7` | `SF` | Sign flag |
| `8` | `TF` | Trap / single-step flag (invokes INT 1 after each non-shadowed instruction) |
| `9` | `IF` | Maskable hardware interrupt enable |
| `10` | `DF` | String direction (`0` = increment `SI`/`DI`, `1` = decrement) |
| `11` | `OF` | Signed overflow flag |
| `12..=15` | Fixed `1` | Always read `1` on 80186 / V30MZ |

## 80186 / V30MZ ISA rules

The V30MZ implements the documented Intel 80186 real-mode instruction set and omits NEC V20/V30
extension opcodes (such as 8080 emulation mode and bitfield instructions):

- **`PUSH SP`:** Pushes the original (pre-decrement) value of `SP` (80186/286+ behavior, unlike
  8086).
- **5-bit shift/rotate masking:** Immediate and `CL` shift/rotate counts (`0xC0`, `0xC1`, `0xD2`,
  `0xD3`) are masked with `& 0x1F` before execution.
- **80186 extensions:** `PUSHA` (`0x60`), `POPA` (`0x61`), `BOUND` (`0x62`), `PUSH imm16` (`0x68`),
  three-operand `IMUL r16, r/m16, imm16` (`0x69`), `PUSH imm8` (`0x6A`), three-operand
  `IMUL r16, r/m16, imm8` (`0x6B`), `INSB`/`INSW`/`OUTSB`/`OUTSW` (`0x6C..=0x6F`), `ENTER`
  (`0xC8`), and `LEAVE` (`0xC9`).
- **Undocumented opcodes and aliases:** `SALC` (`0xD6`, sets `AL = 0xFF` if `CF` else `0x00`),
  `0x82` (alias of `0x80` sign-extended 8-bit ALU group), and Group 3 `reg = 1` (`0xF6`/`0xF7`,
  `TEST` alias).
- **Interrupt shadow (`irq_inhibit`):** Executing `STI`, `MOV SS, ...`, or `POP SS` sets
  `irq_inhibit = true`, suppressing maskable hardware interrupts and `TF` single-step traps for
  the immediately following instruction.
- **Repeated string instructions (`REP`/`REPE`/`REPNE`):** When `CX != 0`, `V30mz::step` executes
  one element of `MOVS`/`CMPS`/`STOS`/`LODS`/`SCAS`/`INS`/`OUTS`, decrements `CX`, and rewinds
  `IP` to the start of the prefix bytes if more iterations remain. This lets hardware timers,
  scanline rendering, Sound DMA, and interrupts interleave between string iterations without
  losing segment overrides.

## Interrupts and WonderSwan `HLT` wake-up

WonderSwan routes all eight hardware interrupt sources through `0xB0` (`INT_BASE`), `0xB2`
(`INT_ENABLE`), `0xB4` (`INT_STATUS`), and `0xB6` (`INT_ACK`, write-1-to-clear).

### Step-by-step: interrupt delivery and `CLI; HLT; STI`

1. At the start of `V30mz::step`, if `!irq_inhibit` and `bus.poll_irq()` returns `Some(vector)`
   (highest set bit `7..=0` of `int_enable & int_status`, combined as `(int_base & 0xF8) | bit`):
   - **If `IF == 1`:** `halted` clears to `false`, the CPU pushes `FLAGS`, `CS`, and `IP`, clears
     `IF` and `TF`, reads the 4-byte far pointer at `0000:(vector * 4)`, loads `IP` and `CS`, and
     returns interrupt-entry cycles.
   - **If `halted == true` and `IF == 0`:** On WonderSwan hardware, an enabled pending interrupt
     still wakes the V30MZ out of `HLT` without vectoring to an ISR. `wsemu` clears `halted = false`
     and executes the instruction immediately following `HLT`. Cartridges rely on `CLI; HLT; STI`
     to sleep cleanly until VBlank without risking a race between checking a flag and halting.
2. While `halted == true` and no enabled interrupt is pending, `WonderSwan::run_frame` skips
   directly in O(1) to the next scanline boundary (or audio event), advancing hardware identically
   to stepping 1-cycle halt ticks.

## Step-by-step: ROM bank-switch prefetch buffer

Real V30MZ silicon fetches upcoming instruction bytes into an internal prefetch queue. Several
WonderSwan cartridges switch the ROM bank of the segment they are currently executing from and rely
on the next instruction (typically a 5-byte `JMP FAR` or 2-byte short jump) already sitting in the
prefetch queue:

1. An `OUT` instruction (`0xE6`, `0xE7`, `0xEE`, `0xEF`, or `OUTS`) writes to a cartridge ROM
   banking port (`0xC0`, `0xC2`, `0xC3`, or `0xD0..=0xD5`).
2. Before performing `bus.out_u8` / `bus.out_u16`, `V30mz` checks whether the current instruction
   stream `((CS << 4) + IP) & 0xF_FFFF` lies in the ROM segment(s) affected by that port (segment
   `2` for `0xC2`/`0xD2..=0xD3`, segment `3` for `0xC3`/`0xD4..=0xD5`, or segments `4..=15` for
   `0xC0`/`0xD0..=0xD1`).
3. If so, `V30mz` snapshots the next **8 bytes** starting at `CS:IP` from the **old** bank into its
   prefetch buffer before writing the banking port.
4. Subsequent instruction fetches read from the prefetch snapshot until it is drained or until any
   control-flow transfer (`JMP`, `CALL`, `RET`, `INT`, `IRET`, conditional branch) or `load_state`
   flushes the buffer.

## Sources and known simplifications

- **Sources:** WSdev Wiki (`ws.nesdev.org`, "CPU" / "V30MZ"), NEC V30MZ and Intel 80186 public
  programmer's reference manuals.
- **Known simplifications and guesses:**
  - Per-instruction cycle counts approximate the V30MZ's fast pipelined timings (for example,
    1-cycle register ALU/`MOV`, 3-cycle multiply, 15 to 24-cycle divide) rather than modeling the
    prefetch queue fill state and ROM waitstate bus contention cycle-by-cycle.
  - Undefined flag bits after `MUL`, `IMUL`, `DIV`, `IDIV`, `DAA`, `DAS`, `AAA`, and `AAS` follow
    standard documented 80186 behavior and have not yet been verified against `SingleStepTests/80186`
    or `WSCpuTest` on hardware.
  - The 8-byte prefetch snapshot on ROM bank-switch `OUT` is a targeted behavioral model rather
    than a full cycle-by-cycle BIU queue simulation.
