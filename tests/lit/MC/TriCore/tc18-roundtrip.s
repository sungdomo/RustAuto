# RUN: %llvm-mc -triple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=obj %s -o %t.o
# RUN: %llvm-objdump -d --mcpu=tc49x %t.o | %FileCheck %s

	.text
	.globl tc18_mc_test
tc18_mc_test:
	div64 e2, e4, e6
	add.df e2, e4, e6
	hvcall 7
	rfh
	mtdcr 0xB000, e2
	mfdcr e4, 0xB000

# CHECK-LABEL: <tc18_mc_test>:
# CHECK: div64 e2, e4, e6
# CHECK: add.df e2, e4, e6
# CHECK: hvcall 7
# CHECK: rfh
# CHECK: mtdcr
# CHECK: mfdcr e4
