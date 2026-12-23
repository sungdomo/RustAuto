# RUN: %llvm-mc -triple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=obj %s -o %t.o
# RUN: %llvm-objdump -d --mcpu=tc49x %t.o | %FileCheck %s

	.text
	.globl tc_asm_16bit_csr
tc_asm_16bit_csr:
	ji a3
	calli a4
	add.a a4, a5
	add.a a4, 4
	lea a2, [a4]8
	mfcr d2, $core_id
	mtcr $pcxi, d0
	mfdcr e4, $vcon0
	mtdcr $vcon1, e4

# CHECK-LABEL: <tc_asm_16bit_csr>:
# CHECK: ji a3
# CHECK: calli a4
# CHECK: add.a a4, a5
# CHECK: add.a a4, 4
# CHECK: lea a2, [a4]8
# CHECK: mfcr d2, 65052
# CHECK: mtcr -512, d0
# CHECK: mfdcr e4, 45056
# CHECK: mtdcr 45060, e4
