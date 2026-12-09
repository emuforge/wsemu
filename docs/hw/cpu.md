# NEC V30MZ CPU

The Bandai WonderSwan, WonderSwan Color, and SwanCrystal run a 16-bit NEC V30MZ
core inside the ASWAN, SPHINX, and SPHINX2 SoCs, clocked at **3.072 MHz**
(256 cycles per scanline × 159 scanlines = 40,704 cycles per frame, ~75.47 Hz).

## Programmer's model

- **General registers:** `AX`, `CX`, `DX`, `BX`, `SP`, `BP`, `SI`, `DI` (with
  byte views `AL..BL`, `AH..BH`).
- **Segment registers:** `ES`, `CS`, `SS`, `DS`, forming 20-bit physical
  addresses as `((seg << 4) + offset) & 0xFFFFF`. A 16-bit access at offset
  `0xFFFF` wraps the high byte to offset `0x0000` within the same 64 KiB
  segment.
- **Power-on state:** `CS = 0xFFFF`, `IP = 0x0000`, `FLAGS = 0xF002`. Bits
  `12..=15` and bit `1` in `FLAGS` remain fixed at `1`; bits `3` and `5` remain
  `0`.

## Instruction set and V30MZ rules

The V30MZ implements the documented Intel 80186 real-mode instruction set and
omits the NEC V20/V30 extension opcodes:

- `PUSH SP` pushes the original (pre-decrement) value of `SP`.
- Shift and rotate counts (`0xC0`, `0xC1`, `0xD2`, `0xD3`) are masked to 5 bits
  (`count & 0x1F`).
- `0x60..=0x6F` provide `PUSHA`, `POPA`, `BOUND`, `PUSH imm16/imm8`, three-operand
  `IMUL`, and `INS`/`OUTS`; `0xC8`/`0xC9` provide `ENTER`/`LEAVE`.
- Undocumented `SALC` (`0xD6`), `0x82` (alias of `0x80`), and Group 3 `reg = 1`
  (`TEST` alias) are supported.
- **Interrupt shadow:** `STI`, `MOV SS`, and `POP SS` inhibit maskable hardware
  interrupts and single-step (`TF`) traps for the immediately following
  instruction.
- **WonderSwan `HLT` wake-up:** On WonderSwan hardware, any enabled pending
  interrupt (`0xB2 & 0xB4 != 0`) wakes the V30MZ out of `HLT` even when `IF == 0`,
  resuming execution at the instruction after `HLT` without vectoring to an ISR
  (used by titles that run `CLI; HLT; STI` to avoid VBlank race conditions).
- **ROM bank-switch prefetch buffer:** The V30MZ includes an internal instruction
  prefetch queue. When an `OUT` instruction modifies a cartridge ROM banking port
  (`0xC0`, `0xC2`, `0xC3`, `0xD0..=0xD5`) covering the segment currently executing
  at `CS:IP`, `wsemu` snapshots the next 8 bytes from the old bank so an
  immediately following instruction (such as `JMP FAR`) completes before control
  transfers to the new segment.
- **Repeated string instructions (`REP`/`REPE`/`REPNE`):** execute one element
  per `step()` call and rewind `IP` to the prefix start while `CX != 0`, so
  hardware timers, DMA, and interrupts remain cycle-granular.

## Sources and known simplifications

- **Sources:** WSdev Wiki (`ws.nesdev.org`), NEC V30MZ and Intel 80186 public
  programmer's reference manuals.
- **Known simplifications:**
  - Per-instruction cycle counts approximate the V30MZ's fast pipelined timings
    (e.g. 1-cycle register ALU/MOV, 3-cycle multiply, 15–24-cycle divide) rather
    than modeling the prefetch queue and bus waitstates cycle by cycle.
  - Undefined flags after `MUL`/`IMUL`/`DIV`/`IDIV`/`DAA`/`DAS`/`AAA`/`AAS`
    follow standard documented behavior and have not yet been verified against
    `WSCpuTest` on hardware.
