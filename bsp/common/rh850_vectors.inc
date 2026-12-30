/* Shared 32-slot RH850/U2x exception and interrupt vector table.
 *
 * Included by:
 *   - bsp/rh850-u2x/start.s
 *   - bsp/rh850-u2x/start_ram.s
 *   - runtime/c/crt/rh850_crt0.s
 *
 * All 31 non-reset vector handlers and _default_exception_handler are declared
 * .weak so C, C++17, and Rust applications can override any individual slot or
 * the catch-all _default_exception_handler without editing startup assembly.
 * Each default stub loads its unique vector slot ID (1..31, matching offsets
 * 0x010..0x1F0) into r10 before branching to _default_exception_handler.
 */

	.section .vectortable,"ax",@progbits
	.globl _reset_vector
	.weak _default_exception_handler
	.weak _syserr_handler
	.weak _hvtrap_handler
	.weak _fetrap_handler
	.weak _trap0_handler
	.weak _trap1_handler
	.weak _rie_handler
	.weak _fpe_handler
	.weak _ucpop_handler
	.weak _mip_handler
	.weak _pie_handler
	.weak _rfu_0b0_handler
	.weak _mae_handler
	.weak _rfu_0d0_handler
	.weak _fenmi_handler
	.weak _feint_handler
	.weak _eiint0_handler
	.weak _eiint1_handler
	.weak _eiint2_handler
	.weak _eiint3_handler
	.weak _eiint4_handler
	.weak _eiint5_handler
	.weak _eiint6_handler
	.weak _eiint7_handler
	.weak _eiint8_handler
	.weak _eiint9_handler
	.weak _eiint10_handler
	.weak _eiint11_handler
	.weak _eiint12_handler
	.weak _eiint13_handler
	.weak _eiint14_handler
	.weak _eiint15_handler
	.p2align 9
_reset_vector:
	jr _start			/* 0x000 RESET */
	.p2align 4
	jr _syserr_handler		/* 0x010 SYSERR */
	.p2align 4
	jr _hvtrap_handler		/* 0x020 HVTRAP */
	.p2align 4
	jr _fetrap_handler		/* 0x030 FETRAP */
	.p2align 4
	jr _trap0_handler		/* 0x040 TRAP0 */
	.p2align 4
	jr _trap1_handler		/* 0x050 TRAP1 */
	.p2align 4
	jr _rie_handler			/* 0x060 RIE */
	.p2align 4
	jr _fpe_handler			/* 0x070 FPE/FXE */
	.p2align 4
	jr _ucpop_handler		/* 0x080 UCPOP */
	.p2align 4
	jr _mip_handler			/* 0x090 MIP/MDP */
	.p2align 4
	jr _pie_handler			/* 0x0A0 PIE */
	.p2align 4
	jr _rfu_0b0_handler		/* 0x0B0 R.F.U. */
	.p2align 4
	jr _mae_handler			/* 0x0C0 MAE */
	.p2align 4
	jr _rfu_0d0_handler		/* 0x0D0 R.F.U. */
	.p2align 4
	jr _fenmi_handler		/* 0x0E0 FENMI */
	.p2align 4
	jr _feint_handler		/* 0x0F0 FEINT */
	.p2align 4
	jr _eiint0_handler		/* 0x100 EIINT0 */
	.p2align 4
	jr _eiint1_handler		/* 0x110 EIINT1 */
	.p2align 4
	jr _eiint2_handler		/* 0x120 EIINT2 */
	.p2align 4
	jr _eiint3_handler		/* 0x130 EIINT3 */
	.p2align 4
	jr _eiint4_handler		/* 0x140 EIINT4 */
	.p2align 4
	jr _eiint5_handler		/* 0x150 EIINT5 */
	.p2align 4
	jr _eiint6_handler		/* 0x160 EIINT6 */
	.p2align 4
	jr _eiint7_handler		/* 0x170 EIINT7 */
	.p2align 4
	jr _eiint8_handler		/* 0x180 EIINT8 */
	.p2align 4
	jr _eiint9_handler		/* 0x190 EIINT9 */
	.p2align 4
	jr _eiint10_handler		/* 0x1A0 EIINT10 */
	.p2align 4
	jr _eiint11_handler		/* 0x1B0 EIINT11 */
	.p2align 4
	jr _eiint12_handler		/* 0x1C0 EIINT12 */
	.p2align 4
	jr _eiint13_handler		/* 0x1D0 EIINT13 */
	.p2align 4
	jr _eiint14_handler		/* 0x1E0 EIINT14 */
	.p2align 4
	jr _eiint15_handler		/* 0x1F0 EIINT15 */

	.p2align 2
_syserr_handler:
	mov 1, r10
	jr _default_exception_handler

	.p2align 2
_hvtrap_handler:
	mov 2, r10
	jr _default_exception_handler

	.p2align 2
_fetrap_handler:
	mov 3, r10
	jr _default_exception_handler

	.p2align 2
_trap0_handler:
	mov 4, r10
	jr _default_exception_handler

	.p2align 2
_trap1_handler:
	mov 5, r10
	jr _default_exception_handler

	.p2align 2
_rie_handler:
	mov 6, r10
	jr _default_exception_handler

	.p2align 2
_fpe_handler:
	mov 7, r10
	jr _default_exception_handler

	.p2align 2
_ucpop_handler:
	mov 8, r10
	jr _default_exception_handler

	.p2align 2
_mip_handler:
	mov 9, r10
	jr _default_exception_handler

	.p2align 2
_pie_handler:
	mov 10, r10
	jr _default_exception_handler

	.p2align 2
_rfu_0b0_handler:
	mov 11, r10
	jr _default_exception_handler

	.p2align 2
_mae_handler:
	mov 12, r10
	jr _default_exception_handler

	.p2align 2
_rfu_0d0_handler:
	mov 13, r10
	jr _default_exception_handler

	.p2align 2
_fenmi_handler:
	mov 14, r10
	jr _default_exception_handler

	.p2align 2
_feint_handler:
	mov 15, r10
	jr _default_exception_handler

	.p2align 2
_eiint0_handler:
	mov 16, r10
	jr _default_exception_handler

	.p2align 2
_eiint1_handler:
	mov 17, r10
	jr _default_exception_handler

	.p2align 2
_eiint2_handler:
	mov 18, r10
	jr _default_exception_handler

	.p2align 2
_eiint3_handler:
	mov 19, r10
	jr _default_exception_handler

	.p2align 2
_eiint4_handler:
	mov 20, r10
	jr _default_exception_handler

	.p2align 2
_eiint5_handler:
	mov 21, r10
	jr _default_exception_handler

	.p2align 2
_eiint6_handler:
	mov 22, r10
	jr _default_exception_handler

	.p2align 2
_eiint7_handler:
	mov 23, r10
	jr _default_exception_handler

	.p2align 2
_eiint8_handler:
	mov 24, r10
	jr _default_exception_handler

	.p2align 2
_eiint9_handler:
	mov 25, r10
	jr _default_exception_handler

	.p2align 2
_eiint10_handler:
	mov 26, r10
	jr _default_exception_handler

	.p2align 2
_eiint11_handler:
	mov 27, r10
	jr _default_exception_handler

	.p2align 2
_eiint12_handler:
	mov 28, r10
	jr _default_exception_handler

	.p2align 2
_eiint13_handler:
	mov 29, r10
	jr _default_exception_handler

	.p2align 2
_eiint14_handler:
	mov 30, r10
	jr _default_exception_handler

	.p2align 2
_eiint15_handler:
	mov 31, r10
	jr _default_exception_handler

	.p2align 2
_default_exception_handler:
	/* Capture ExceptionInfo (36 B) into _rustauto_last_exception before halting. */
.ifdef RH850_CCRH
	mov __rustauto_last_exception, r11
.else
	mov _rustauto_last_exception, r11
.endif
	st.w r10, 0[r11]		/* vector_slot */
	stsr 14, r12, 0
	st.w r12, 4[r11]		/* feic */
	stsr 13, r12, 0
	st.w r12, 8[r11]		/* eiic */
	stsr 2, r12, 0
	st.w r12, 12[r11]		/* fepc */
	stsr 0, r12, 0
	st.w r12, 16[r11]		/* eipc */
	stsr 5, r12, 0
	st.w r12, 20[r11]		/* psw */
	stsr 6, r12, 2
	st.w r12, 24[r11]		/* mea */
	stsr 8, r12, 2
	st.w r12, 28[r11]		/* mei */
	stsr 0, r12, 2
	st.w r12, 32[r11]		/* peid */
.L_default_exception_halt:
	halt
	jr .L_default_exception_halt

	.weak _default_eiint_handler
	.p2align 2
_default_eiint_handler:
	mov 0, r10
	jr _default_exception_handler

/* Default weak channel-indexed EIINT table (.eiint_table, CC-RH EIINTTBL equivalent).
 *
 * 1024 32-bit handler addresses (channels 0..=1023: INTC1 0..=31 + INTC2 32..=1023),
 * 512-byte aligned (.p2align 9) as required by INTBP (SR4, 1) table-reference mode.
 * Override individual channels via `rustauto_rh850::rh850_eiint_vector!` or strong
 * `_eiint_ch<N>_handler` symbols.
 */
.macro _rh850_eiint_weak ch
	.weak _eiint_ch\ch\()_handler
.endm

.macro _rh850_eiint_label ch
_eiint_ch\ch\()_handler:
.endm

.macro _rh850_eiint_entry ch
	.long _eiint_ch\ch\()_handler
.endm

.macro _rh850_eiint_row10 pfx, op
	\op \pfx\()0
	\op \pfx\()1
	\op \pfx\()2
	\op \pfx\()3
	\op \pfx\()4
	\op \pfx\()5
	\op \pfx\()6
	\op \pfx\()7
	\op \pfx\()8
	\op \pfx\()9
.endm

.macro _rh850_eiint_row100 pfx, op
	_rh850_eiint_row10 \pfx\()0, \op
	_rh850_eiint_row10 \pfx\()1, \op
	_rh850_eiint_row10 \pfx\()2, \op
	_rh850_eiint_row10 \pfx\()3, \op
	_rh850_eiint_row10 \pfx\()4, \op
	_rh850_eiint_row10 \pfx\()5, \op
	_rh850_eiint_row10 \pfx\()6, \op
	_rh850_eiint_row10 \pfx\()7, \op
	_rh850_eiint_row10 \pfx\()8, \op
	_rh850_eiint_row10 \pfx\()9, \op
.endm

.macro _rh850_eiint_all1024 op
	\op 0
	\op 1
	\op 2
	\op 3
	\op 4
	\op 5
	\op 6
	\op 7
	\op 8
	\op 9
	_rh850_eiint_row10 1, \op
	_rh850_eiint_row10 2, \op
	_rh850_eiint_row10 3, \op
	_rh850_eiint_row10 4, \op
	_rh850_eiint_row10 5, \op
	_rh850_eiint_row10 6, \op
	_rh850_eiint_row10 7, \op
	_rh850_eiint_row10 8, \op
	_rh850_eiint_row10 9, \op
	_rh850_eiint_row100 1, \op
	_rh850_eiint_row100 2, \op
	_rh850_eiint_row100 3, \op
	_rh850_eiint_row100 4, \op
	_rh850_eiint_row100 5, \op
	_rh850_eiint_row100 6, \op
	_rh850_eiint_row100 7, \op
	_rh850_eiint_row100 8, \op
	_rh850_eiint_row100 9, \op
	_rh850_eiint_row10 100, \op
	_rh850_eiint_row10 101, \op
	\op 1020
	\op 1021
	\op 1022
	\op 1023
.endm

	_rh850_eiint_all1024 _rh850_eiint_weak

	.p2align 2
	_rh850_eiint_all1024 _rh850_eiint_label
	jr _default_eiint_handler

	.section .eiint_table,"a",@progbits
	.p2align 9
_rh850_eiint_table:
	_rh850_eiint_all1024 _rh850_eiint_entry

	/* Weak 36-byte diagnostic record matching rustauto_rh850::ExceptionInfo. */
	.section .bss._rustauto_last_exception,"aw",@nobits
.ifdef RH850_CCRH
	.weak __rustauto_last_exception
	.p2align 2
__rustauto_last_exception:
.else
	.weak _rustauto_last_exception
	.p2align 2
_rustauto_last_exception:
.endif
	.space 36
