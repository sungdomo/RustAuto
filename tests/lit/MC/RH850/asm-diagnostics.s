# RUN: %not %llvm-mc -triple=rh850-unknown-none-eabi -mcpu=rh850g3m %s -o /dev/null 2>&1 | %FileCheck %s

	.text
	bogus_mnemonic
	add r1, r2, r3
	trap 1
	trfsr 1
	add 16, r1
	shl 32, r1
	rotl 32, r1, r2
	jarl 4[r1], r31
	sld.b 0[r1], r2
	sld.b -1[ep], r2
	sld.bu 16[ep], r2
	adf z, 1, r2, r3
	cmov z, 16, r2, r3
	ldsr r1, 0, r2
	cmpf.s eq, r1, r2, 1
	addf.d r7, r8, r10
	hvtrap 0
	ldl.bu [r1], r2
	addf.s4 wr1, wr2, wr3

# CHECK: error: unsupported RH850 mnemonic: bogus_mnemonic
# CHECK: error: unsupported RH850 instruction or operands: add
# CHECK: error: only trap 0 is currently supported
# CHECK: error: only trfsr 0 is supported
# CHECK: error: add imm5 expects constant in [-16, 15]
# CHECK: error: shl imm5 expects constant in [0, 31]
# CHECK: error: rotl imm5 expects constant in [0, 31]
# CHECK: error: jarl [reg] expects zero displacement
# CHECK: error: sld.b requires [ep] (r30) base
# CHECK: error: sld.b expects non-negative offset
# CHECK: error: sld.bu offset out of range or misaligned
# CHECK: error: unexpected operand for adf
# CHECK: error: cmov imm5 expects constant in [-16, 15]
# CHECK: error: expected selID in [0, 31]
# CHECK: error: only fcbit 0 is currently supported
# CHECK: error: addf.d requires even GPR pairs r6..r28
# CHECK: error: hvtrap requires +hv target feature
# CHECK: error: ldl.bu requires +g4mh target feature
# CHECK: error: addf.s4 requires +simd target feature
