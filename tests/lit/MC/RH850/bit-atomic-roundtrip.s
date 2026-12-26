# RUN: %llvm-mc -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj %s -o %t.o
# RUN: %llvm-objdump -d --mcpu=rh850g4mh %t.o | %FileCheck %s

	.text
	.globl rh850_bit_atomic_mc
rh850_bit_atomic_mc:
# Format VIII: bit#3, disp16[reg1]
# CHECK: c6 1f 08 00{{.*}}set1 3, 8[r6]
	set1 3, 8[r6]
# CHECK: c6 67 04 00{{.*}}not1 4, 4[r6]
	not1 4, 4[r6]
# CHECK: c6 af 00 00{{.*}}clr1 5, 0[r6]
	clr1 5, 0[r6]
# CHECK: c6 ff fc ff{{.*}}tst1 7, -4[r6]
	tst1 7, -4[r6]
# Format IX: reg2, [reg1]
# CHECK: e6 3f e0 00{{.*}}set1 r7, [r6]
	set1 r7, [r6]
# CHECK: e6 3f e2 00{{.*}}not1 r7, [r6]
	not1 r7, [r6]
# CHECK: e6 3f e4 00{{.*}}clr1 r7, [r6]
	clr1 r7, [r6]
# CHECK: e6 3f e6 00{{.*}}tst1 r7, [r6]
	tst1 r7, [r6]
# Atomic compare-and-exchange: caxi [reg1], reg2, reg3
# CHECK: e6 3f ee 40{{.*}}caxi [r6], r7, r8
	caxi [r6], r7, r8
