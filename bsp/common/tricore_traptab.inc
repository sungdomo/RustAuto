/* Shared TriCore (TC1.6.2 / TC1.8) default weak trap vector tables.
 *
 * Included by:
 *   - bsp/tricore-tc3xx/start.s (emits .traptab_tc0)
 *   - bsp/tricore-tc3xx/start_qemu.s (emits .traptab_tc0)
 *   - bsp/tricore-tc4xx/start.s (with .set TRICORE_TC18, 1; emits .traptab_tc0 and .hvtab_tc0)
 *   - bsp/tricore-tc4xx/start_ram.s (with .set TRICORE_TC18, 1; emits .traptab_tc0 and .hvtab_tc0)
 *
 * All 8 trap class handlers and _default_trap_handler (plus the 8 TC1.8
 * hypervisor trap class handlers and _default_hv_trap_handler) are declared
 * .weak so Rust, C, and C++ applications can override any individual trap
 * class or the catch-all halt handler without editing startup assembly.
 *
 * Alignment:
 *   - .traptab_tc0 and .hvtab_tc0 are 256-byte aligned (.p2align 8) as
 *     required by TriCore BTV (0xFE24) and TC1.8 BHV (0xB010).
 *   - Each trap class entry is spaced 32 bytes apart (.p2align 5, offsets
 *     0x000..0x0E0).
 */

	.section .traptab_tc0,"ax",@progbits
	.weak _default_trap_handler
	.weak _trap_class0_mmu
	.weak _trap_class1_protection
	.weak _trap_class2_instruction
	.weak _trap_class3_context
	.weak _trap_class4_bus
	.weak _trap_class5_assertion
	.weak _trap_class6_syscall
	.weak _trap_class7_nmi
	.p2align 8
_tricore_traptab_tc0:
	.p2align 5
	j _trap_class0_mmu		/* 0x000 Class 0: MMU */
	.p2align 5
	j _trap_class1_protection	/* 0x020 Class 1: Internal Protection */
	.p2align 5
	j _trap_class2_instruction	/* 0x040 Class 2: Instruction Errors */
	.p2align 5
	j _trap_class3_context		/* 0x060 Class 3: Context Management */
	.p2align 5
	j _trap_class4_bus		/* 0x080 Class 4: System Bus & Peripheral Errors */
	.p2align 5
	j _trap_class5_assertion	/* 0x0A0 Class 5: Assertion */
	.p2align 5
	j _trap_class6_syscall		/* 0x0C0 Class 6: System Call */
	.p2align 5
	j _trap_class7_nmi		/* 0x0E0 Class 7: Non-Maskable Interrupt (NMI) */
	.p2align 5

	.p2align 1
_trap_class0_mmu:
	mov d14, 0
	debug
	j _default_trap_handler

	.p2align 1
_trap_class1_protection:
	mov d14, 1
	debug
	j _default_trap_handler

	.p2align 1
_trap_class2_instruction:
	mov d14, 2
	debug
	j _default_trap_handler

	.p2align 1
_trap_class3_context:
	mov d14, 3
	debug
	j _default_trap_handler

	.p2align 1
_trap_class4_bus:
	mov d14, 4
	debug
	j _default_trap_handler

	.p2align 1
_trap_class5_assertion:
	mov d14, 5
	debug
	j _default_trap_handler

	.p2align 1
_trap_class6_syscall:
	mov d14, 6
	debug
	j _default_trap_handler

	.p2align 1
_trap_class7_nmi:
	mov d14, 7
	debug
	j _default_trap_handler

	.p2align 1
_default_trap_handler:
	/* Capture TrapInfo (44 B) into _rustauto_last_trap using upper-context
	 * registers only (zero svlcx/call/stack allocations; safe on Class 3 FCD/FCU).
	 */
	movh d12, hi:_rustauto_last_trap
	addi d12, d12, lo:_rustauto_last_trap
	mov.a a12, d12
	st.w [a12]0, d14		/* trap_class */
	st.w [a12]4, d15		/* tin */
	mov.d d12, a11
	st.w [a12]8, d12		/* return_addr (a11) */
	mfcr d12, 0xFE00
	st.w [a12]12, d12		/* pcxi */
	mfcr d12, 0xFE04
	st.w [a12]16, d12		/* psw */
	mfcr d12, 0x9010
	st.w [a12]20, d12		/* dstr */
	mfcr d12, 0x901C
	st.w [a12]24, d12		/* deadd */
	mfcr d12, 0x9018
	st.w [a12]28, d12		/* datr */
	mfcr d12, 0x9200
	st.w [a12]32, d12		/* pstr */
	mfcr d12, 0x9210
	st.w [a12]36, d12		/* piear */
	mfcr d12, 0xFE1C
	st.w [a12]40, d12		/* core_id */
.L_default_trap_halt:
	debug
	j .L_default_trap_halt

.ifdef TRICORE_TC18
	.section .hvtab_tc0,"ax",@progbits
	.weak _default_hv_trap_handler
	.weak _hv_trap_class0_hvcall
	.weak _hv_trap_class1
	.weak _hv_trap_class2
	.weak _hv_trap_class3
	.weak _hv_trap_class4
	.weak _hv_trap_class5
	.weak _hv_trap_class6
	.weak _hv_trap_class7
	.p2align 8
_tricore_hvtab_tc0:
	.p2align 5
	j _hv_trap_class0_hvcall	/* 0x000 HV Class 0: Hypervisor Call (HVCALL) */
	.p2align 5
	j _hv_trap_class1		/* 0x020 HV Class 1 */
	.p2align 5
	j _hv_trap_class2		/* 0x040 HV Class 2 */
	.p2align 5
	j _hv_trap_class3		/* 0x060 HV Class 3 */
	.p2align 5
	j _hv_trap_class4		/* 0x080 HV Class 4 */
	.p2align 5
	j _hv_trap_class5		/* 0x0A0 HV Class 5 */
	.p2align 5
	j _hv_trap_class6		/* 0x0C0 HV Class 6 */
	.p2align 5
	j _hv_trap_class7		/* 0x0E0 HV Class 7 */
	.p2align 5

	.p2align 1
_hv_trap_class0_hvcall:
	mov d14, 0
	debug
	j _default_hv_trap_handler

	.p2align 1
_hv_trap_class1:
	mov d14, 1
	debug
	j _default_hv_trap_handler

	.p2align 1
_hv_trap_class2:
	mov d14, 2
	debug
	j _default_hv_trap_handler

	.p2align 1
_hv_trap_class3:
	mov d14, 3
	debug
	j _default_hv_trap_handler

	.p2align 1
_hv_trap_class4:
	mov d14, 4
	debug
	j _default_hv_trap_handler

	.p2align 1
_hv_trap_class5:
	mov d14, 5
	debug
	j _default_hv_trap_handler

	.p2align 1
_hv_trap_class6:
	mov d14, 6
	debug
	j _default_hv_trap_handler

	.p2align 1
_hv_trap_class7:
	mov d14, 7
	debug
	j _default_hv_trap_handler

	.p2align 1
_default_hv_trap_handler:
	/* Capture TrapInfo (44 B) into _rustauto_last_trap without CSA allocation. */
	movh d12, hi:_rustauto_last_trap
	addi d12, d12, lo:_rustauto_last_trap
	mov.a a12, d12
	st.w [a12]0, d14		/* trap_class */
	st.w [a12]4, d15		/* tin */
	mov.d d12, a11
	st.w [a12]8, d12		/* return_addr (a11) */
	mfcr d12, 0xFE00
	st.w [a12]12, d12		/* pcxi */
	mfcr d12, 0xFE04
	st.w [a12]16, d12		/* psw */
	mfcr d12, 0x9010
	st.w [a12]20, d12		/* dstr */
	mfcr d12, 0x901C
	st.w [a12]24, d12		/* deadd */
	mfcr d12, 0x9018
	st.w [a12]28, d12		/* datr */
	mfcr d12, 0x9200
	st.w [a12]32, d12		/* pstr */
	mfcr d12, 0x9210
	st.w [a12]36, d12		/* piear */
	mfcr d12, 0xFE1C
	st.w [a12]40, d12		/* core_id */
.L_default_hv_trap_halt:
	debug
	j .L_default_hv_trap_halt
.endif

	/* Weak 44-byte diagnostic record matching rustauto_tricore::TrapInfo. */
	.section .bss._rustauto_last_trap,"aw",@nobits
	.weak _rustauto_last_trap
	.p2align 2
_rustauto_last_trap:
	.space 44
