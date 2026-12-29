/* Shared TriCore (TC1.6.2 / TC1.8) bare-metal startup primitives.
 *
 * Included by:
 *   - runtime/c/crt/tricore_crt0.s
 *   - bsp/tricore-tc3xx/start.s
 *   - bsp/tricore-tc3xx/start_qemu.s
 *   - bsp/tricore-tc4xx/start.s
 *   - bsp/tricore-tc4xx/start_ram.s
 */

.macro tricore_init_sda_bases
	/* Initialize Small Data Area bases (A0/A1/A8/A9). */
	movh d1, hi:_SMALL_DATA_
	addi d1, d1, lo:_SMALL_DATA_
	mov.a a0, d1
	movh d1, hi:_SMALL_DATA2_
	addi d1, d1, lo:_SMALL_DATA2_
	mov.a a1, d1
	movh d1, hi:_SMALL_DATA3_
	addi d1, d1, lo:_SMALL_DATA3_
	mov.a a8, d1
	movh d1, hi:_SMALL_DATA4_
	addi d1, d1, lo:_SMALL_DATA4_
	mov.a a9, d1
.endm

.macro tricore_init_core_regs
	disable

	/* Initialize stack pointer (A10) and Small Data Area bases (A0/A1/A8/A9). */
	movh d1, hi:__STACK_BEGIN
	addi d1, d1, lo:__STACK_BEGIN
	mov.a a10, d1
	tricore_init_sda_bases
.endm

.macro tricore_init_csa_from_regs
	/* Initialize CSA free list dynamically from d1 (begin) .. d2 (end), 64-byte frames. */
	mov d0, 0
	mov d8, 16
	/* Encode FCX/PCXI pointer: {addr[31:28] << 16 | addr[21:6]}. */
	extr.u d3, d1, 28, 4
	sh d4, d3, d8
	extr.u d5, d1, 6, 16
	or d6, d4, d5
	mtcr 0xFE00, d0        /* PCXI = 0 */
	mtcr 0xFE38, d6        /* FCX = first CSA frame */
.Lcsa_loop_\@:
	addi d7, d1, 64
	jge.u d7, d2, .Lcsa_last_\@
	extr.u d3, d7, 28, 4
	sh d4, d3, d8
	extr.u d5, d7, 6, 16
	or d6, d4, d5
	mov.a a2, d1
	st.w [a2]0, d6
	mov d1, d7
	j .Lcsa_loop_\@
.Lcsa_last_\@:
	mov.a a2, d1
	st.w [a2]0, d0
	addi d1, d1, -64
	extr.u d3, d1, 28, 4
	sh d4, d3, d8
	extr.u d5, d1, 6, 16
	or d6, d4, d5
	mtcr 0xFE3C, d6        /* LCX = penultimate CSA frame */
	isync
.endm

.macro tricore_init_csa
	/* Initialize Core 0 CSA free list dynamically from __CSA_BEGIN..__CSA_END (64-byte frames). */
	movh d1, hi:__CSA_BEGIN
	addi d1, d1, lo:__CSA_BEGIN
	movh d2, hi:__CSA_END
	addi d2, d2, lo:__CSA_END
	tricore_init_csa_from_regs
.endm

.macro tricore_set_isp istack_sym
	/* Configure Interrupt Stack Pointer CSFR (ISP = 0xFE28). */
	movh d1, hi:\istack_sym
	addi d1, d1, lo:\istack_sym
	mtcr 0xFE28, d1        /* ISP */
	isync
.endm

.macro tricore_init_vectors_tc3xx traptab_sym=__TRAPTAB_CPU0, inttab_sym=__INTTAB_CPU0
	/* Configure Trap Vector Table (BTV = 0xFE24) and Interrupt Vector Table (BIV = 0xFE20). */
	movh d1, hi:\traptab_sym
	addi d1, d1, lo:\traptab_sym
	mtcr 0xFE24, d1        /* BTV */
	movh d1, hi:\inttab_sym
	addi d1, d1, lo:\inttab_sym
	mtcr 0xFE20, d1        /* BIV */
	isync
.endm

.macro tricore_init_vectors_tc4xx traptab_sym=__TRAPTAB_CPU0, inttab_sym=__INTTAB_CPU0, hvtab_sym=__HVTAB_CPU0
	/* Configure BTV (0xFE24), BIV (0xFE20), and TC1.8 Hypervisor Vector Table (BHV = 0xB010). */
	tricore_init_vectors_tc3xx \traptab_sym, \inttab_sym
	movh d1, hi:\hvtab_sym
	addi d1, d1, lo:\hvtab_sym
	mtcr 0xB010, d1        /* BHV */
	isync
.endm

.macro tricore_early_safety_bringup
	/* Opt-in early SRAM ECC, MBIST, and cache bring-up hooks (weak no-ops by default).
	 * Must run before copy/clear tables and any C/Rust stack or heap reads in SRAM.
	 */
	call _rustauto_sram_ecc_init
	call _rustauto_mbist_init
	call _rustauto_cache_init
.endm

.macro tricore_run_copy_table
	/* Walk linker-generated __copy_table: {src, dst, len}, terminated by -1. */
	movh d3, hi:__copy_table
	addi d3, d3, lo:__copy_table
	mov d8, -1
.Lcopy_entry_\@:
	mov.a a3, d3
	ld.w d4, [a3]0          /* src (LMA) */
	jeq d4, d8, .Lcopy_done_\@
	ld.w d5, [a3]4          /* dst (VMA) */
	ld.w d6, [a3]8          /* len (bytes, 4-byte aligned) */
	add d6, d5, d6          /* dst_end = dst + len */
.Lcopy_word_\@:
	jge.u d5, d6, .Lcopy_next_\@
	mov.a a2, d4
	ld.w d0, [a2]0
	mov.a a2, d5
	st.w [a2]0, d0
	addi d4, d4, 4
	addi d5, d5, 4
	j .Lcopy_word_\@
.Lcopy_next_\@:
	addi d3, d3, 12
	j .Lcopy_entry_\@
.Lcopy_done_\@:
.endm

.macro tricore_run_clear_table
	/* Walk linker-generated __clear_table: {dst, len}, terminated by -1. */
	movh d3, hi:__clear_table
	addi d3, d3, lo:__clear_table
	mov d8, -1
	mov d0, 0
.Lclear_entry_\@:
	mov.a a3, d3
	ld.w d5, [a3]0          /* dst (VMA) */
	jeq d5, d8, .Lclear_done_\@
	ld.w d6, [a3]4          /* len (bytes, 4-byte aligned) */
	add d6, d5, d6          /* dst_end = dst + len */
.Lclear_word_\@:
	jge.u d5, d6, .Lclear_next_\@
	mov.a a2, d5
	st.w [a2]0, d0
	addi d5, d5, 4
	j .Lclear_word_\@
.Lclear_next_\@:
	addi d3, d3, 8
	j .Lclear_entry_\@
.Lclear_done_\@:
	isync
.endm

.macro tricore_run_c_init_table table_sym=_lc_ub_table
	/* Walk TASKING c_init table: {action, dst, src, len} terminated by action == 0.
	 *   action == 0: end of table
	 *   action == 1: copy len bytes from src (LMA) to dst (VMA)
	 *   action == 2: clear len bytes at dst (VMA) to 0
	 */
	movh d3, hi:\table_sym
	addi d3, d3, lo:\table_sym
	mov d8, 1
	mov d9, 2
.Lcinit_entry_\@:
	mov.a a3, d3
	ld.w d4, [a3]0          /* action */
	jeq d4, 0, .Lcinit_done_\@
	ld.w d5, [a3]4          /* dst (VMA) */
	ld.w d6, [a3]8          /* src (LMA) */
	ld.w d7, [a3]12         /* len (bytes, 4-byte aligned) */
	add d7, d5, d7          /* dst_end = dst + len */
	jeq d4, d8, .Lcinit_copy_\@
	jeq d4, d9, .Lcinit_clear_\@
	j .Lcinit_next_\@
.Lcinit_copy_\@:
	jge.u d5, d7, .Lcinit_next_\@
	mov.a a2, d6
	ld.w d0, [a2]0
	mov.a a2, d5
	st.w [a2]0, d0
	addi d6, d6, 4
	addi d5, d5, 4
	j .Lcinit_copy_\@
.Lcinit_clear_\@:
	mov d0, 0
.Lcinit_clear_word_\@:
	jge.u d5, d7, .Lcinit_next_\@
	mov.a a2, d5
	st.w [a2]0, d0
	addi d5, d5, 4
	j .Lcinit_clear_word_\@
.Lcinit_next_\@:
	addi d3, d3, 16
	j .Lcinit_entry_\@
.Lcinit_done_\@:
	isync
.endm

.macro tricore_run_init_array
	/* Invoke C/C++17/Rust static constructors in [__init_array_start, __init_array_end). */
	movh d12, hi:__init_array_start
	addi d12, d12, lo:__init_array_start
	movh d13, hi:__init_array_end
	addi d13, d13, lo:__init_array_end
.Linit_array_loop_\@:
	jge.u d12, d13, .Linit_array_done_\@
	mov.a a2, d12
	ld.w d0, [a2]0
	jeq d0, 0, .Linit_array_next_\@
	mov.a a2, d0
	calli a2
.Linit_array_next_\@:
	addi d12, d12, 4
	j .Linit_array_loop_\@
.Linit_array_done_\@:
.endm
