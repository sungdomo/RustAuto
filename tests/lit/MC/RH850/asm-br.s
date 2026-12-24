# RUN: %llvm-mc -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj %s -o %t.o
# RUN: %llvm-objdump -d --mcpu=rh850g4mh %t.o | %FileCheck %s

	.text
	.globl rh850_br_test
rh850_br_test:
1:
	nop
	bz 2f
	bnz 1b
	bc 2f
	bnc 1b
	br 1b
2:
	br 3f
	.space 300
3:
	halt

# CHECK-LABEL: <rh850_br_test>:
# CHECK: nop
# CHECK: be
# CHECK: bne
# CHECK: bl
# CHECK: bnl
# CHECK: br
# CHECK: {{[0-9a-f]+}} {{[0-9a-f]+}} {{[0-9a-f]+}} {{[0-9a-f]+}} br
# CHECK: halt
