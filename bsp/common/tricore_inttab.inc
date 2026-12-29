/* Shared TriCore (TC1.6.2 / TC1.8) default weak interrupt vector table (.inttab_tc0).
 *
 * Included by:
 *   - bsp/tricore-tc3xx/start.s
 *   - bsp/tricore-tc4xx/start.s
 *
 * All 255 priority slots (SRPN 1..=255) and _default_int_handler are declared
 * .weak so Rust (`rustauto_tricore::tricore_interrupt!`), C, and C++
 * applications can override any priority slot or the catch-all handler without
 * editing startup assembly.
 *
 * Alignment:
 *   - .inttab_tc0 is 8192-byte aligned (.p2align 13) as required by TriCore
 *     BIV (0xFE20) in 32-byte vector spacing mode (BIV.VSS = 0).
 *   - Each priority slot is spaced 32 bytes apart (.p2align 5, offsets
 *     0x0000..0x1FE0). Slot 0 (priority 0) is unused by hardware and jumps to
 *     _default_int_handler.
 */

.macro _tricore_int_tc0_weak prio
	.weak _tricore_int_tc0_prio\prio
.endm

.macro _tricore_int_tc0_slot prio
	.p2align 5
	j _tricore_int_tc0_prio\prio
.endm

.macro _tricore_int_tc0_label prio
_tricore_int_tc0_prio\prio:
.endm

.macro _tricore_int_tc0_row10 pfx, op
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

.macro _tricore_int_tc0_all255 op
	\op 1
	\op 2
	\op 3
	\op 4
	\op 5
	\op 6
	\op 7
	\op 8
	\op 9
	_tricore_int_tc0_row10 1, \op
	_tricore_int_tc0_row10 2, \op
	_tricore_int_tc0_row10 3, \op
	_tricore_int_tc0_row10 4, \op
	_tricore_int_tc0_row10 5, \op
	_tricore_int_tc0_row10 6, \op
	_tricore_int_tc0_row10 7, \op
	_tricore_int_tc0_row10 8, \op
	_tricore_int_tc0_row10 9, \op
	_tricore_int_tc0_row10 10, \op
	_tricore_int_tc0_row10 11, \op
	_tricore_int_tc0_row10 12, \op
	_tricore_int_tc0_row10 13, \op
	_tricore_int_tc0_row10 14, \op
	_tricore_int_tc0_row10 15, \op
	_tricore_int_tc0_row10 16, \op
	_tricore_int_tc0_row10 17, \op
	_tricore_int_tc0_row10 18, \op
	_tricore_int_tc0_row10 19, \op
	_tricore_int_tc0_row10 20, \op
	_tricore_int_tc0_row10 21, \op
	_tricore_int_tc0_row10 22, \op
	_tricore_int_tc0_row10 23, \op
	_tricore_int_tc0_row10 24, \op
	\op 250
	\op 251
	\op 252
	\op 253
	\op 254
	\op 255
.endm

	.section .inttab_tc0,"ax",@progbits
	.weak _default_int_handler
	_tricore_int_tc0_all255 _tricore_int_tc0_weak
	.p2align 13
_tricore_inttab_tc0:
	.p2align 5
	j _default_int_handler		/* 0x0000 SRPN 0 (unused by hardware) */
	_tricore_int_tc0_all255 _tricore_int_tc0_slot
	.p2align 5

	.p2align 1
	_tricore_int_tc0_all255 _tricore_int_tc0_label
	j _default_int_handler

	.p2align 1
_default_int_handler:
	debug
	j _default_int_handler
