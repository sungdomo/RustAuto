# RUN: %llvm-mc -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj %s -o %t.o
# RUN: %llvm-objdump -dr --mcpu=rh850g4mh %t.o | %FileCheck %s

.text
.globl test_sda_mc
test_sda_mc:
  ld.b  sym_b[gp], r10
  st.b  r10, sym_b[gp]
  addi  sym_b, gp, r11
  ld.w  sym_w[gp], r12
  st.w  r12, sym_w[gp]
  ld.h  sym_h[gp], r13
  st.h  r13, sym_h[gp]
  ld.hu sym_hu[gp], r14
  ld.bu sym_bu[gp], r15
  ld.bu sym_bu+1[gp], r16
  jmp   [lp]

# CHECK-LABEL: <test_sda_mc>:
# CHECK:      ld.b 0[r4], r10
# CHECK-NEXT: 00000002: R_V850_SDA_16_16_OFFSET sym_b
# CHECK:      st.b r10, 0[r4]
# CHECK-NEXT: 00000006: R_V850_SDA_16_16_OFFSET sym_b
# CHECK:      addi 0, r4, r11
# CHECK-NEXT: 0000000a: R_V850_SDA_16_16_OFFSET sym_b
# CHECK:      ld.w 0[r4], r12
# CHECK-NEXT: 0000000e: R_V850_SDA_15_16_OFFSET sym_w
# CHECK:      st.w r12, 0[r4]
# CHECK-NEXT: 00000012: R_V850_SDA_15_16_OFFSET sym_w
# CHECK:      ld.h 0[r4], r13
# CHECK-NEXT: 00000016: R_V850_SDA_15_16_OFFSET sym_h
# CHECK:      st.h r13, 0[r4]
# CHECK-NEXT: 0000001a: R_V850_SDA_15_16_OFFSET sym_h
# CHECK:      ld.hu 0[r4], r14
# CHECK-NEXT: 0000001e: R_V850_SDA_15_16_OFFSET sym_hu
# CHECK:      ld.bu 0[r4], r15
# CHECK-NEXT: 00000020: R_V850_SDA_16_16_SPLIT_OFFSET sym_bu
# CHECK:      ld.bu 0[r4], r16
# CHECK-NEXT: 00000024: R_V850_SDA_16_16_SPLIT_OFFSET sym_bu+0x1
