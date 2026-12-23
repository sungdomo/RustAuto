# RUN: %llvm-mc -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -filetype=obj %s -o %t.o
# RUN: %llvm-objdump -d --mcpu=rh850g4mh --mattr=+simd %t.o | %FileCheck %s

	.text
	.globl g4mh_mc_test
g4mh_mc_test:
	jmp [r1]
	sld.bu 15[ep], r7
	hvtrap 7
	feret
	addf.d r6, r8, r10
	addf.s4 wr1, wr2, wr3

# CHECK-LABEL: <g4mh_mc_test>:
# CHECK: jmp [r1]
# CHECK: sld.bu 15[ep], r7
# CHECK: hvtrap 7
# CHECK: feret
# CHECK: addf.d r6, r8, r10
# CHECK: addf.s4 wr1, wr2, wr3
