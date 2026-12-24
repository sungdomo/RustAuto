# RUN: %llvm-mc -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj %s -o %t.o
# RUN: %llvm-objdump -d --mcpu=rh850g4mh %t.o | %FileCheck %s

	.text
	.globl rh850_br_test
rh850_br_test:
1:
	nop
	bv 2f
	bl 2f
	bc 2f
	be 2f
	bz 2f
	bnh 2f
	bn 2f
	bs 2f
	blt 2f
	ble 2f
	bnv 2f
	bnl 1b
	bnc 1b
	bne 1b
	bnz 1b
	bh 1b
	bp 1b
	bns 1b
	bsa 1b
	bge 1b
	bgt 1b
	br 1b
2:
	br 3f
	.space 300
3:
	halt

# CHECK-LABEL: <rh850_br_test>:
# CHECK: nop
# CHECK: bv
# CHECK: bl
# CHECK: bl
# CHECK: be
# CHECK: be
# CHECK: bnh
# CHECK: bn
# CHECK: bn
# CHECK: blt
# CHECK: ble
# CHECK: bnv
# CHECK: bnl
# CHECK: bnl
# CHECK: bne
# CHECK: bne
# CHECK: bh
# CHECK: bp
# CHECK: bp
# CHECK: bsa
# CHECK: bge
# CHECK: bgt
# CHECK: br
# CHECK: {{[0-9a-f]+}} {{[0-9a-f]+}} {{[0-9a-f]+}} {{[0-9a-f]+}} br
# CHECK: halt
