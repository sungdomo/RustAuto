# RUN: %llvm-mc -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj %s -o %t.o
# RUN: %lld -flavor gnu --defsym=__gp=0x20000 --defsym=neg_even=0x1fff8 --defsym=neg_odd=0x1fffb --defsym=pos_even=0x20014 --defsym=pos_odd=0x20005 -Ttext=0x10000 %t.o -o %t.elf
# RUN: %llvm-objdump -d --mcpu=rh850g4mh %t.elf | %FileCheck %s --check-prefix=DISASM

# Verify _gp and __GLOBAL_POINTER$ fallback symbols also resolve
# RUN: %lld -flavor gnu --defsym=_gp=0x20000 --defsym=neg_even=0x1fff8 --defsym=neg_odd=0x1fffb --defsym=pos_even=0x20014 --defsym=pos_odd=0x20005 -Ttext=0x10000 %t.o -o %t.gp2.elf
# RUN: %llvm-objdump -d --mcpu=rh850g4mh %t.gp2.elf | %FileCheck %s --check-prefix=DISASM
# RUN: %lld -flavor gnu --defsym=__GLOBAL_POINTER$=0x20000 --defsym=neg_even=0x1fff8 --defsym=neg_odd=0x1fffb --defsym=pos_even=0x20014 --defsym=pos_odd=0x20005 -Ttext=0x10000 %t.o -o %t.gp3.elf
# RUN: %llvm-objdump -d --mcpu=rh850g4mh %t.gp3.elf | %FileCheck %s --check-prefix=DISASM

# Verify LLD rejects misaligned target for R_V850_SDA_15_16_OFFSET
# RUN: %not %lld -flavor gnu --defsym=__gp=0x20000 --defsym=neg_even=0x1fff9 --defsym=neg_odd=0x1fffb --defsym=pos_even=0x20014 --defsym=pos_odd=0x20005 -Ttext=0x10000 %t.o -o %t.bad_align.elf 2>&1 | %FileCheck %s --check-prefix=ERR-ALIGN

# Verify LLD rejects out-of-range (> +32767) offset
# RUN: %not %lld -flavor gnu --defsym=__gp=0x20000 --defsym=neg_even=0x1fff8 --defsym=neg_odd=0x1fffb --defsym=pos_even=0x28000 --defsym=pos_odd=0x20005 -Ttext=0x10000 %t.o -o %t.bad_hi.elf 2>&1 | %FileCheck %s --check-prefix=ERR-RANGE

# Verify LLD rejects out-of-range (< -32768) offset for split reloc
# RUN: %not %lld -flavor gnu --defsym=__gp=0x20000 --defsym=neg_even=0x1fff8 --defsym=neg_odd=0x17fff --defsym=pos_even=0x20014 --defsym=pos_odd=0x20005 -Ttext=0x10000 %t.o -o %t.bad_lo.elf 2>&1 | %FileCheck %s --check-prefix=ERR-RANGE

# Verify LLD fails closed when no GP symbol (__gp / _gp / __GLOBAL_POINTER$) is defined
# RUN: %not %lld -flavor gnu --defsym=neg_even=0x1fff8 --defsym=neg_odd=0x1fffb --defsym=pos_even=0x20014 --defsym=pos_odd=0x20005 -Ttext=0x10000 %t.o -o %t.nogp.elf 2>&1 | %FileCheck %s --check-prefix=ERR-NOGP

.text
.globl _start
_start:
  ld.b  pos_odd[gp], r10
  st.b  r10, neg_odd[gp]
  addi  pos_even, gp, r11
  ld.w  pos_even[gp], r12
  st.w  r12, neg_even[gp]
  ld.h  neg_even[gp], r13
  st.h  r13, pos_even[gp]
  ld.hu pos_even[gp], r14
  ld.bu pos_odd[gp], r15
  ld.bu neg_odd[gp], r16
  ld.bu pos_even[gp], r17
  ld.bu neg_even[gp], r18
  jmp   [lp]

# DISASM-LABEL: <_start>:
# DISASM-NEXT: ld.b 5[r4], r10
# DISASM-NEXT: st.b r10, -5[r4]
# DISASM-NEXT: addi 20, r4, r11
# DISASM-NEXT: ld.w 20[r4], r12
# DISASM-NEXT: st.w r12, -8[r4]
# DISASM-NEXT: ld.h -8[r4], r13
# DISASM-NEXT: st.h r13, 20[r4]
# DISASM-NEXT: ld.hu 20[r4], r14
# DISASM-NEXT: ld.bu 5[r4], r15
# DISASM-NEXT: ld.bu -5[r4], r16
# DISASM-NEXT: ld.bu 20[r4], r17
# DISASM-NEXT: ld.bu -8[r4], r18
# DISASM-NEXT: jmp [r31]

# ERR-ALIGN: improper alignment for relocation R_V850_SDA_15_16_OFFSET
# ERR-RANGE: relocation R_V850_SDA_{{15_16_OFFSET|16_16_OFFSET|16_16_SPLIT_OFFSET}} out of range
# ERR-NOGP: RH850 SDA relocation requires a defined __gp, _gp, or __GLOBAL_POINTER$ symbol
