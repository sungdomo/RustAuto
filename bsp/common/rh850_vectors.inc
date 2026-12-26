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
_hvtrap_handler:
_fetrap_handler:
_trap0_handler:
_trap1_handler:
_rie_handler:
_fpe_handler:
_ucpop_handler:
_mip_handler:
_pie_handler:
_rfu_0b0_handler:
_mae_handler:
_rfu_0d0_handler:
_fenmi_handler:
_feint_handler:
_eiint0_handler:
_eiint1_handler:
_eiint2_handler:
_eiint3_handler:
_eiint4_handler:
_eiint5_handler:
_eiint6_handler:
_eiint7_handler:
_eiint8_handler:
_eiint9_handler:
_eiint10_handler:
_eiint11_handler:
_eiint12_handler:
_eiint13_handler:
_eiint14_handler:
_eiint15_handler:
	jr _default_exception_handler

	.p2align 2
_default_exception_handler:
	halt
	jr _default_exception_handler
