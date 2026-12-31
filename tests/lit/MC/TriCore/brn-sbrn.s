# RUN: %llvm-mc -triple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=obj %s -o %t.o
# RUN: %llvm-objdump -d --mcpu=tc49x %t.o | %FileCheck %s
# RUN: %llvm-objdump -r %t.o | %FileCheck %s --check-prefix=RELOC
# RUN: %llvm-mc -triple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj %s -o %t37.o
# RUN: %llvm-objdump -d --mcpu=tc37x %t37.o | %FileCheck %s
# RUN: echo 'jz.t d4, 32, .' | %not %llvm-mc -triple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=null -o /dev/null 2>&1 | %FileCheck %s --check-prefix=ERR

	.text
	.globl brn_sbrn_test
brn_sbrn_test:
	# 32-bit BRN: bits 0..15 (pos[4]=0 -> byte0=0x6f) and bits 16..31 (pos[4]=1 -> byte0=0xef)
	jz.t d4, 0, target_near
	jnz.t d4, 1, target_near
	jz.t d7, 15, target_near
	jnz.t d7, 16, target_near
	jz.t d15, 16, target_near
	jnz.t d15, 31, target_near
	jz.t d1, 31, target_near

	# 16-bit SBRN: implicit D15, bits 0..15, short forward target (0..30 bytes)
	jz.t d15, 0, target_near
	jnz.t d15, 5, target_near
	jz.t d15, 15, target_near

target_near:
	nop

	# Backward branch on D15 bit 3 must relax from 16-bit SBRN to 32-bit BRN
	jz.t d15, 3, target_near

	# Forward branch > 30 bytes on D15 bit 9 must relax to 32-bit BRN
	jnz.t d15, 9, target_far

	# Unresolved external symbol on D15 bit 4 must relax to 32-bit BRN + R_TRICORE_15REL
	jz.t d15, 4, external_target

	.space 36, 0
target_far:
	ret

# CHECK-LABEL: <brn_sbrn_test>:
# CHECK:       6f 04 11 00   jz.t d4, 0, 34
# CHECK:       6f 14 0f 80   jnz.t d4, 1, 30
# CHECK:       6f f7 0d 00   jz.t d7, 15, 26
# CHECK:       ef 07 0b 80   jnz.t d7, 16, 22
# CHECK:       ef 0f 09 00   jz.t d15, 16, 18
# CHECK:       ef ff 07 80   jnz.t d15, 31, 14
# CHECK:       ef f1 05 00   jz.t d1, 31, 10
# CHECK:       2e 03         jz.t d15, 0, 6
# CHECK:       ae 52         jnz.t d15, 5, 4
# CHECK:       2e f1         jz.t d15, 15, 2
# CHECK:       00 00         nop
# CHECK:       6f 3f ff 7f   jz.t d15, 3, -2
# CHECK:       6f 9f 16 80   jnz.t d15, 9, 44
# CHECK:       6f 4f 00 00   jz.t d15, 4, 0
# CHECK:       00 90         ret

# RELOC: R_TRICORE_15REL external_target

# ERR: error: expected 5-bit unsigned bit position
