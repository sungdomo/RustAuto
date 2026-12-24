# RUN: %llvm-mc -triple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=obj %s -o %t.o
# RUN: %llvm-objdump -d --mcpu=tc49x -r %t.o | %FileCheck %s

.text
.globl illd_isa_probe
illd_isa_probe:
# CHECK: d5 fb 00 00
  st.t 0xf0000000, 3, 1
# CHECK: d5 fd a5 a2
  st.t 0xf0002aa5, 5, 1
# CHECK: 37 20 a9 42
  imask e4, d2, 5, 9
# CHECK: b7 70 a9 42
  imask e4, 7, 5, 9
# CHECK: 67 54 83 23
  ins.t d2, d4, 3, d5, 7
# CHECK: 67 54 a3 23
  insn.t d2, d4, 3, d5, 7
# CHECK: 0d 04 80 03
  restore d4
# CHECK: e0 5a
  bisr 90
# CHECK: 0b 04 e0 25
  sat.b d2, d4
# CHECK: 0b 04 f0 25
  sat.bu d2, d4
# CHECK: 0b 04 e0 27
  sat.h d2, d4
# CHECK: 0b 04 f0 27
  sat.hu d2, d4
# CHECK: 4b 45 30 20
  crc32b.w d2, d4, d5
# CHECK: 86 e4
  sha d4, -2
# CHECK: d8 04
  ld.a a15, [a10]16
# CHECK: f8 04
  st.a [a10]16, a15
# CHECK: 76 42
  jz d4, .L_fwd
# CHECK: 6e 01
  jz d15, .L_fwd
.L_fwd:
# CHECK: f6 22
  jnz d2, .L_end
# CHECK: ee 01
  jnz d15, .L_end
.L_end:
  ret
