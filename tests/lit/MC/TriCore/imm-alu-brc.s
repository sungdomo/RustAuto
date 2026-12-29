# RUN: %llvm-mc -triple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=obj %s -o %t.o
# RUN: %llvm-objdump -d --mcpu=tc49x %t.o | %FileCheck %s

	.text
	.globl imm_alu_brc_test
imm_alu_brc_test:
	addsc.a a2, a4, d5, 2
	sh d2, d4, 5
	sh d2, d4, -18
	sha d2, d4, -18
	and d2, d4, 7
	or d2, d4, 15
	xor d2, d4, 31
	ge d2, d4, d5
	ge.u d2, d4, d5
	eq d2, d4, -256
	ne d2, d4, 255
	lt d2, d4, -17
	lt.u d2, d4, 511
	ge d2, d4, 42
	ge.u d2, d4, 300
	jeq d4, 0, target
	jne d4, 5, target
	jlt d4, -3, target
	jge d4, 4, target
	jlt.u d4, 7, target
	jge.u d4, 8, target
target:
	ret

# CHECK-LABEL: <imm_alu_brc_test>:
# CHECK: addsc.a a2, a4, d5, 2
# CHECK: sh d2, d4, 5
# CHECK: sh d2, d4, -18
# CHECK: sha d2, d4, -18
# CHECK: and d2, d4, 7
# CHECK: or d2, d4, 15
# CHECK: xor d2, d4, 31
# CHECK: ge d2, d4, d5
# CHECK: ge.u d2, d4, d5
# CHECK: eq d2, d4, -256
# CHECK: ne d2, d4, 255
# CHECK: lt d2, d4, -17
# CHECK: lt.u d2, d4, 511
# CHECK: ge d2, d4, 42
# CHECK: ge.u d2, d4, 300
# CHECK: jeq d4, 0,
# CHECK: jne d4, 5,
# CHECK: jlt d4, -3,
# CHECK: jge d4, 4,
# CHECK: jlt.u d4, 7,
# CHECK: jge.u d4, 8,
# CHECK: ret
