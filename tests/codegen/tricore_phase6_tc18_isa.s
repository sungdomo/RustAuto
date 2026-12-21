	.text
	.globl tricore_phase6_tc18_test
	.p2align 1
	.type tricore_phase6_tc18_test,@function
tricore_phase6_tc18_test:
	/* Fixed ENABLE / DISABLE / RESTORE / DISABLE d[a] */
	enable
	disable
	disable d4
	restore d4

	/* CSFR, context save/restore, system, barriers */
	mfcr d4, 0xFE04
	mtcr 0xFE04, d4
	svlcx
	rslcx
	wait
	lsync
	syscall 3
	dsync
	isync

	/* Carry-chain, saturating, min/max/abs, conditional ops */
	addx d2, d4, d5
	addc d3, d6, d7
	subx d2, d4, d5
	subc d3, d6, d7
	adds d2, d4, d5
	adds.u d2, d4, d5
	subs d2, d4, d5
	subs.u d2, d4, d5
	min d2, d4, d5
	min.u d2, d4, d5
	max d2, d4, d5
	max.u d2, d4, d5
	abs d2, d4
	cadd d2, d4, d5, d6
	caddn d2, d4, d5, d6
	csub d2, d4, d5, d6
	csubn d2, d4, d5, d6
	seln d2, d4, d5, d6

	/* 64-bit widening multiply/MAC & TC1.8 native 64-bit div/rem */
	mul e2, d4, d5
	mul.u e2, d4, d5
	madd d2, d4, d5, d6
	msub d2, d4, d5, d6
	madd e2, e4, d6, d7
	madd.u e2, e4, d6, d7
	msub e2, e4, d6, d7
	msub.u e2, e4, d6, d7
	div64 e2, e4, e6
	div64.u e2, e4, e6
	rem64 e2, e4, e6
	rem64.u e2, e4, e6

	/* Bit counting, popcnt, shuffle, dextr, extr, insert */
	clz d2, d4
	clo d2, d4
	cls d2, d4
	popcnt.w d2, d4
	shuffle d2, d4, 0x01B
	shuffle d2, d4, 0x11B
	dextr d2, d4, d5, 8
	dextr d2, d4, d5, d6
	extr d2, d4, 0, 8
	extr.u d2, d4, 4, 12
	insert d2, d4, d5, 8, 8

	/* Doubleword load/store, atomic LDMST / SWAPMSK.W */
	ld.d e2, [a4]0
	st.d [a4]8, e2
	ldmst [a4]0, e2
	swapmsk.w [a4]0, e2

	/* Address arithmetic & comparisons */
	movh.a a2, 0x8000
	add.a a2, a4, a5
	sub.a a2, a4, a5
	addsc.a a2, a4, d4, 2
	eq.a d2, a4, a5
	ne.a d2, a4, a5
	lt.a d2, a4, a5
	ge.a d2, a4, a5

	/* Cache maintenance */
	cachea.i [a4]0
	cachea.w [a4]0
	cachea.wi [a4]0
	cachei.i [a4]0
	cachei.w [a4]0
	cachei.wi [a4]0

	/* TC1.8 Single-Precision FPU (Inst{18-16} = 1H) */
	add.f d2, d4, d5
	sub.f d2, d4, d5
	mul.f d2, d4, d5
	div.f d2, d4, d5
	madd.f d2, d4, d5, d6
	msub.f d2, d4, d5, d6
	abs.f d2, d4
	neg.f d2, d4
	max.f d2, d4, d5
	min.f d2, d4, d5
	cmp.f d2, d4, d5
	ftoi d2, d4
	ftou d2, d4
	ftoiz d2, d4
	ftouz d2, d4
	ftoin d2, d4
	itof d2, d4
	utof d2, d4
	qseed.f d2, d4
	hptof d2, d4
	ftohp d2, d4
	updfl d4

	/* TC1.8 Double-Precision FPU (Inst{18-16} = 2H) */
	add.df e2, e4, e6
	sub.df e2, e4, e6
	mul.df e2, e4, e6
	div.df e2, e4, e6
	madd.df e2, e4, e6, e8
	msub.df e2, e4, e6, e8
	abs.df e2, e4
	neg.df e2, e4
	max.df e2, e4, e6
	min.df e2, e4, e6
	cmp.df d2, e4, e6
	qseed.df e2, e4
	dftoi d2, e4
	dftou d2, e4
	dftoiz d2, e4
	dftouz d2, e4
	dftoin d2, e4
	dftol e2, e4
	dftolz e2, e4
	dftoul e2, e4
	dftoulz e2, e4
	itodf e2, d4
	utodf e2, d4
	ltodf e2, e4
	ultodf e2, e4
	dftof d2, e4
	ftodf e2, d4

	/* TC1.8 Real-Time Virtualization (+hv) */
	hvcall 5
	mfdcr e2, 0xB000
	mtdcr 0xB000, e2
	cachea.i.vm [a4]0
	cachea.w.vm [a4]0
	cachea.wi.vm [a4]0
	cachei.i.vm [a4]0
	cachei.w.vm [a4]0
	cachei.wi.vm [a4]0

	/* Hardware loops & 16-bit compressed ops */
.Lhw_loop:
	add.h d2, d4, d5
	sub.h d2, d4, d5
	adds.h d2, d4, d5
	subs.h d2, d4, d5
	mul.q d2, d4, d5, 1
	madd.q d2, d4, d5, d6, 1
	msub.q d2, d4, d5, d6, 1
	ftoq31 d2, d4, d5
	ftoq31z d2, d4, d5
	q31tof d2, d4, d5
	not d2
	rsub d2
	sh d2, 2
	cmov d2, d15, d4
	cmovn d2, d15, d5
	mov.a a5, 3
	sub.a a10, 16
	loop a5, .Lhw_loop
	loopu .Lhw_loop

	rfh
	rfm
	ret
