	/* Multi-PE Flash startup for Renesas RH850/U2x (PE0..PE3, G4MH) */
	.include "bsp/common/rh850_vectors.inc"

	.section .text._start,"ax",@progbits
	.globl _start
	.p2align 2
	.type _start,@function
_start:
	/* Lockstep-safe GPR initialization BEFORE any PEID branch (U2B HW UM Table 3.259). */
	mov r0, r1
	mov r0, r2
	mov r0, r3
	mov r0, r4
	mov r0, r5
	mov r0, r6
	mov r0, r7
	mov r0, r8
	mov r0, r9
	mov r0, r10
	mov r0, r11
	mov r0, r12
	mov r0, r13
	mov r0, r14
	mov r0, r15
	mov r0, r16
	mov r0, r17
	mov r0, r18
	mov r0, r19
	mov r0, r20
	mov r0, r21
	mov r0, r22
	mov r0, r23
	mov r0, r24
	mov r0, r25
	mov r0, r26
	mov r0, r27
	mov r0, r28
	mov r0, r29
	mov r0, r30
	mov r0, r31

	/* Enable FPU coprocessor 0 (PSW.CU0 = bit 16) before FPU SR init. */
	stsr 5, r6, 0
	mov 0x00010000, r7
	or r7, r6
	ldsr r6, 5, 0
	syncp

	/* Lockstep-safe basic and FPU system register initialization. */
	ldsr r0, 0, 0		/* EIPC */
	ldsr r0, 2, 0		/* FEPC */
	ldsr r0, 6, 0		/* FPSR */
	ldsr r0, 7, 0		/* FPEPC */
	ldsr r0, 8, 0		/* FPST */
	ldsr r0, 9, 0		/* FPCC */
	ldsr r0, 16, 0		/* CTPC */
	ldsr r0, 28, 0		/* EIWR */
	ldsr r0, 29, 0		/* FEWR */
	mov _reset_vector, r6
	ldsr r6, 3, 1		/* EBASE */
	ldsr r0, 4, 1		/* INTBP */
	ldsr r0, 6, 2		/* MEA */
	ldsr r0, 8, 2		/* MEI */
	ldsr r0, 18, 2		/* RBIP */
	synci

	/* Zero-initialize this PE's self-mapped Local RAM (0xFDE00000) for ECC safety. */
	mov __LRAM_BEGIN, r7
	mov __LRAM_END, r8
.Lecc_loop:
	cmp r8, r7
	bnl .Lecc_done
	st.w r0, 0[r7]
	addi 4, r7, r7
	jr .Lecc_loop
.Lecc_done:

	/* Initialize stack pointer (r3) and CC-RH cstart.asm base registers (r4=gp, r5=tp, r30=ep). */
	mov __STACK_BEGIN, r3
	mov __gp, r4
	mov __tp, r5
	mov __ep, r30

	/* Dispatch on PEID (SR0, 2) after lockstep-safe register and Local RAM ECC init. */
	stsr 0, r6, 2		/* PEID */
	andi 7, r6, r6
	cmp 0, r6
	be .Lpe0
	cmp 1, r6
	be .Lpe1
	cmp 2, r6
	be .Lpe2
	cmp 3, r6
	be .Lpe3
	jr _halt

.Lpe0:
	/* Opt-in watchdog policy hook (weak no-op by default for safety compliance). */
	jarl _rustauto_watchdog_init, r31

	/* Opt-in clock/PLL initialization hook (weak no-op by default). */
	jarl _rustauto_clock_init, r31

	/* Copy initialized .data/.sdata words from __DATA_LMA to __DATA_BEGIN..__DATA_END. */
	mov __DATA_LMA, r6
	mov __DATA_BEGIN, r7
	mov __DATA_END, r8
.Ldata_loop:
	cmp r8, r7
	bnl .Ldata_done
	ld.w 0[r6], r9
	st.w r9, 0[r7]
	addi 4, r6, r6
	addi 4, r7, r7
	jr .Ldata_loop
.Ldata_done:

	/* Copy shared Cluster RAM initialized data from __SHARED_DATA_LMA. */
	mov __SHARED_DATA_LMA, r6
	mov __SHARED_DATA_BEGIN, r7
	mov __SHARED_DATA_END, r8
.Lshared_data_loop:
	cmp r8, r7
	bnl .Lshared_data_done
	ld.w 0[r6], r9
	st.w r9, 0[r7]
	addi 4, r6, r6
	addi 4, r7, r7
	jr .Lshared_data_loop
.Lshared_data_done:

	/* Zero shared Cluster RAM .shared_bss. */
	mov __SHARED_BSS_BEGIN, r7
	mov __SHARED_BSS_END, r8
.Lshared_bss_loop:
	cmp r8, r7
	bnl .Lshared_bss_done
	st.w r0, 0[r7]
	addi 4, r7, r7
	jr .Lshared_bss_loop
.Lshared_bss_done:

	/* Opt-in secondary-PE release hook (weak no-op by default). */
	jarl _rustauto_release_secondary_cores, r31

.ifdef RH850_CCRH
	jarl _rust_main, r31
.else
	jarl rust_main, r31
.endif
	jr _halt

.Lpe1:
.ifdef RH850_CCRH
	jarl _rust_main_pe1, r31
.else
	jarl rust_main_pe1, r31
.endif
	jr _halt

.Lpe2:
.ifdef RH850_CCRH
	jarl _rust_main_pe2, r31
.else
	jarl rust_main_pe2, r31
.endif
	jr _halt

.Lpe3:
.ifdef RH850_CCRH
	jarl _rust_main_pe3, r31
.else
	jarl rust_main_pe3, r31
.endif

	.globl _halt
.ifdef RH850_CCRH
	.globl __halt
__halt:
.endif
_halt:
	halt
	jr _halt
	.size _start, . - _start

	/* Weak opt-in bring-up hooks and default secondary-PE halt stubs. */
	.weak _rustauto_watchdog_init
	.p2align 2
	.type _rustauto_watchdog_init,@function
_rustauto_watchdog_init:
	jmp [r31]

	.weak _rustauto_clock_init
	.p2align 2
	.type _rustauto_clock_init,@function
_rustauto_clock_init:
	jmp [r31]

	.weak _rustauto_release_secondary_cores
	.p2align 2
	.type _rustauto_release_secondary_cores,@function
_rustauto_release_secondary_cores:
	jmp [r31]

.ifdef RH850_CCRH
	.weak __rustauto_putc
	.p2align 2
	.type __rustauto_putc,@function
__rustauto_putc:
	andi 0xFF, r6, r10
	jmp [r31]

	.weak _rust_main_pe1
	.weak _rust_main_pe2
	.weak _rust_main_pe3
	.p2align 2
_rust_main_pe1:
_rust_main_pe2:
_rust_main_pe3:
	jr _halt
.else
	.weak rust_main_pe1
	.weak rust_main_pe2
	.weak rust_main_pe3
	.p2align 2
rust_main_pe1:
rust_main_pe2:
rust_main_pe3:
	jr _halt
.endif
