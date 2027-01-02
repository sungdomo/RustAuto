/* Shared Renesas RH850/U2x (G3M / G4MH) bare-metal startup primitives.
 *
 * Included by:
 *   - bsp/rh850-u2x/start.s
 *   - bsp/rh850-u2x/start_ram.s
 *   - runtime/c/crt/rh850_crt0.s
 */

.macro rh850_init_lockstep_regs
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
	mov __EIINT_TABLE, r6
	ldsr r6, 4, 1		/* INTBP */
	ldsr r0, 6, 2		/* MEA */
	ldsr r0, 8, 2		/* MEI */
	ldsr r0, 18, 2		/* RBIP */
	synci
.endm

.macro rh850_zero_local_ram_ecc
	/* Zero-initialize this PE's self-mapped Local RAM (0xFDE00000) for ECC safety. */
	mov __LRAM_BEGIN, r7
	mov __LRAM_END, r8
.Lecc_loop_\@:
	cmp r8, r7
	bnl .Lecc_done_\@
	st.w r0, 0[r7]
	addi 4, r7, r7
	jr .Lecc_loop_\@
.Lecc_done_\@:
.endm

.macro rh850_copy_range lma_sym, begin_sym, end_sym
	/* Copy 4-byte aligned words from lma_sym into [begin_sym, end_sym). */
	mov \lma_sym, r6
	mov \begin_sym, r7
	mov \end_sym, r8
.Lcopy_range_loop_\@:
	cmp r8, r7
	bnl .Lcopy_range_done_\@
	ld.w 0[r6], r9
	st.w r9, 0[r7]
	addi 4, r6, r6
	addi 4, r7, r7
	jr .Lcopy_range_loop_\@
.Lcopy_range_done_\@:
.endm

.macro rh850_zero_range begin_sym, end_sym
	/* Zero 4-byte aligned words in [begin_sym, end_sym). */
	mov \begin_sym, r7
	mov \end_sym, r8
.Lzero_range_loop_\@:
	cmp r8, r7
	bnl .Lzero_range_done_\@
	st.w r0, 0[r7]
	addi 4, r7, r7
	jr .Lzero_range_loop_\@
.Lzero_range_done_\@:
.endm

.macro rh850_zero_cluster_ram_ecc
	/* Zero-initialize shared Cluster RAM (__CRAM_BEGIN..__CRAM_END) on PE0 for ECC safety
	 * before .shared_data copy, heap use, and secondary PE release.
	 *
	 * Inspect RESF (0xFF98_0800; matches bsp/rh850-u2x/rh850-u2x.svd — verify this
	 * address and bit layout against the target RH850/U2x derivative Hardware User's
	 * Manual when porting):
	 *   - Warm reset (retention-safe allowlist): RESF != 0 and (RESF & ~0x0003) == 0,
	 *     i.e. ONLY SWRESF (bit 0 = 0x0001) and/or WDTA0RF (bit 1 = 0x0002) are set.
	 *     Preserve .noinit and .shared_noinit (__CRAM_NOINIT_BEGIN..__CRAM_NOINIT_END)
	 *     by zeroing only the surrounding subranges.
	 *   - Cold / non-retention reset (fail-safe): RESF == 0 (e.g. debugger/simulator)
	 *     or any other RESF bit set — including PORF (bit 9 = 0x0200), LVD/brownout,
	 *     DeepSTOP, or derivative-specific power-loss flags — zeroes the full
	 *     CLUSTER_RAM range to initialize ECC check bits.
	 *
	 * Sticky RESF.PORF caveat: on real RH850/U2x silicon, RESF.PORF stays latched
	 * across subsequent warm resets (SWRES/WDTA0) until software clears it via
	 * RESFC.PORFC. Because startup intentionally does not clear RESF (so application
	 * code can inspect the reset reason), startup fails safe to full ECC zeroing
	 * unless application firmware clears RESFC.PORFC after cold boot.
	 */
	mov 0xFF980800, r6
	ld.w 0[r6], r6
	cmp 0, r6
	be .Lcram_ecc_cold_\@
	mov 0xFFFFFFFC, r7
	and r7, r6
	cmp 0, r6
	bne .Lcram_ecc_cold_\@
	rh850_zero_range __CRAM_BEGIN, __CRAM_NOINIT_BEGIN
	rh850_zero_range __CRAM_NOINIT_END, __CRAM_END
	jr .Lcram_ecc_done_\@
.Lcram_ecc_cold_\@:
	rh850_zero_range __CRAM_BEGIN, __CRAM_END
.Lcram_ecc_done_\@:
	syncm
.endm

.macro rh850_zero_cluster1_ram_ecc
	/* Zero-initialize secondary shared Cluster RAM (__CRAM1_BEGIN..__CRAM1_END) on PE0
	 * for ECC safety before .cluster1_data copy and secondary PE release.
	 *
	 * Uses the same RESF (0xFF98_0800) retention-safe warm-reset allowlist as
	 * rh850_zero_cluster_ram_ecc (see sticky RESF.PORF / RESFC.PORFC and derivative
	 * check notes above):
	 *   - Warm reset (RESF != 0 and only SWRESF/WDTA0RF bits 0..1 set): preserve
	 *     .cluster1_noinit (__CLUSTER1_NOINIT_BEGIN..__CLUSTER1_NOINIT_END) by zeroing
	 *     only the surrounding subranges.
	 *   - Cold / non-retention reset (RESF == 0 or any other bit set, including PORF,
	 *     LVD/brownout, or DeepSTOP): zero the full CLUSTER1_RAM range for ECC safety.
	 */
	mov 0xFF980800, r6
	ld.w 0[r6], r6
	cmp 0, r6
	be .Lcram1_ecc_cold_\@
	mov 0xFFFFFFFC, r7
	and r7, r6
	cmp 0, r6
	bne .Lcram1_ecc_cold_\@
	rh850_zero_range __CRAM1_BEGIN, __CLUSTER1_NOINIT_BEGIN
	rh850_zero_range __CLUSTER1_NOINIT_END, __CRAM1_END
	jr .Lcram1_ecc_done_\@
.Lcram1_ecc_cold_\@:
	rh850_zero_range __CRAM1_BEGIN, __CRAM1_END
.Lcram1_ecc_done_\@:
	syncm
.endm

.macro rh850_init_base_regs
	/* Initialize stack pointer (r3) and CC-RH cstart.asm base registers (r4=gp, r5=tp, r30=ep). */
	mov __STACK_BEGIN, r3
	mov __gp, r4
	mov __tp, r5
	mov __ep, r30
.endm

.macro rh850_copy_data
	/* Copy initialized .data/.sdata words from __DATA_LMA to __DATA_BEGIN..__DATA_END. */
	mov __DATA_LMA, r6
	mov __DATA_BEGIN, r7
	mov __DATA_END, r8
.Ldata_loop_\@:
	cmp r8, r7
	bnl .Ldata_done_\@
	ld.w 0[r6], r9
	st.w r9, 0[r7]
	addi 4, r6, r6
	addi 4, r7, r7
	jr .Ldata_loop_\@
.Ldata_done_\@:
.endm

.macro rh850_copy_autosar_data
	/* Copy AUTOSAR MPU safety partition initialized data from CFLASH to CLUSTER_RAM. */
	rh850_copy_range __AUTOSAR_DATA_QM_LMA, __AUTOSAR_DATA_QM_BEGIN, __AUTOSAR_DATA_QM_END
	rh850_copy_range __AUTOSAR_DATA_ASIL_A_LMA, __AUTOSAR_DATA_ASIL_A_BEGIN, __AUTOSAR_DATA_ASIL_A_END
	rh850_copy_range __AUTOSAR_DATA_ASIL_B_LMA, __AUTOSAR_DATA_ASIL_B_BEGIN, __AUTOSAR_DATA_ASIL_B_END
	rh850_copy_range __AUTOSAR_DATA_ASIL_C_LMA, __AUTOSAR_DATA_ASIL_C_BEGIN, __AUTOSAR_DATA_ASIL_C_END
	rh850_copy_range __AUTOSAR_DATA_ASIL_D_LMA, __AUTOSAR_DATA_ASIL_D_BEGIN, __AUTOSAR_DATA_ASIL_D_END
.endm

.macro rh850_zero_autosar_bss
	/* Zero AUTOSAR MPU safety partition BSS sections in CLUSTER_RAM. */
	rh850_zero_range __AUTOSAR_BSS_QM_BEGIN, __AUTOSAR_BSS_QM_END
	rh850_zero_range __AUTOSAR_BSS_ASIL_A_BEGIN, __AUTOSAR_BSS_ASIL_A_END
	rh850_zero_range __AUTOSAR_BSS_ASIL_B_BEGIN, __AUTOSAR_BSS_ASIL_B_END
	rh850_zero_range __AUTOSAR_BSS_ASIL_C_BEGIN, __AUTOSAR_BSS_ASIL_C_END
	rh850_zero_range __AUTOSAR_BSS_ASIL_D_BEGIN, __AUTOSAR_BSS_ASIL_D_END
.endm

.macro rh850_init_shared_ram
	/* Copy shared Cluster RAM initialized data from __SHARED_DATA_LMA. */
	mov __SHARED_DATA_LMA, r6
	mov __SHARED_DATA_BEGIN, r7
	mov __SHARED_DATA_END, r8
.Lshared_data_loop_\@:
	cmp r8, r7
	bnl .Lshared_data_done_\@
	ld.w 0[r6], r9
	st.w r9, 0[r7]
	addi 4, r6, r6
	addi 4, r7, r7
	jr .Lshared_data_loop_\@
.Lshared_data_done_\@:

	/* Zero shared Cluster RAM .shared_bss. */
	mov __SHARED_BSS_BEGIN, r7
	mov __SHARED_BSS_END, r8
.Lshared_bss_loop_\@:
	cmp r8, r7
	bnl .Lshared_bss_done_\@
	st.w r0, 0[r7]
	addi 4, r7, r7
	jr .Lshared_bss_loop_\@
.Lshared_bss_done_\@:

	rh850_copy_autosar_data
	rh850_zero_autosar_bss
.endm

.macro rh850_init_pe_ram lma_sym, data_begin, data_end, bss_begin, bss_end
	/* Initialize this PE's global-view .data_peN and .bss_peN after its own
	 * Local RAM ECC zeroing completes.
	 */
	rh850_copy_range \lma_sym, \data_begin, \data_end
	rh850_zero_range \bss_begin, \bss_end
	syncm
.endm

.macro rh850_init_multicore_ram
	/* Master-core (PE0) ROM-to-RAM copy and zero loops for PE0_LRAM and
	 * CLUSTER1_RAM before releasing secondary PEs. Each secondary PE initializes
	 * its own .data_peN/.bss_peN after running rh850_zero_local_ram_ecc so
	 * waking cores never wipe data written by PE0.
	 */
	rh850_copy_range __DATA_PE0_LMA, __DATA_PE0_BEGIN, __DATA_PE0_END
	rh850_zero_range __BSS_PE0_BEGIN, __BSS_PE0_END
	rh850_copy_range __CLUSTER1_DATA_LMA, __CLUSTER1_DATA_BEGIN, __CLUSTER1_DATA_END
	rh850_zero_range __CLUSTER1_BSS_BEGIN, __CLUSTER1_BSS_END
	syncm
.endm

.macro rh850_run_init_array
	/* Invoke C/C++17/Rust static constructors in [__init_array_start, __init_array_end). */
	mov __init_array_start, r20
	mov __init_array_end, r21
.Linit_array_loop_\@:
	cmp r21, r20
	bnl .Linit_array_done_\@
	ld.w 0[r20], r6
	cmp 0, r6
	be .Linit_array_next_\@
	jarl [r6], r31
.Linit_array_next_\@:
	addi 4, r20, r20
	jr .Linit_array_loop_\@
.Linit_array_done_\@:
.endm
