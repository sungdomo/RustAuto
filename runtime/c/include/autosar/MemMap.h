/*
 * RustAuto AUTOSAR Classic 4.x reference MemMap.h (SWS_MemoryMapping, opt-in).
 *
 * Intentionally has NO include guard: AUTOSAR modules include MemMap.h
 * repeatedly around code, const, calibration, fast, per-core, MPU-partition,
 * initialized data, cleared BSS, and no-init sections after defining a
 * *_START_SEC_* or *_STOP_SEC_* macro.
 *
 * Pragma style selection (maps onto RustAuto #pragma section primitives):
 *   - RUSTAUTO_MEMMAP_STYLE_TASKING : TASKING VX-toolset style (default on __TRICORE__)
 *   - RUSTAUTO_MEMMAP_STYLE_HIGHTEC : HighTec AURIX GCC style
 *   - RUSTAUTO_MEMMAP_STYLE_CCRH    : Renesas CC-RH style (default on __RH850__)
 */

#define MEMMAP_ERROR

#if defined(__TRICORE__) || defined(__RH850__)
#if defined(RUSTAUTO_MEMMAP_STYLE_TASKING)
#define _RA_MEMMAP_USE_TASKING 1
#elif defined(RUSTAUTO_MEMMAP_STYLE_HIGHTEC)
#define _RA_MEMMAP_USE_HIGHTEC 1
#elif defined(RUSTAUTO_MEMMAP_STYLE_CCRH)
#define _RA_MEMMAP_USE_CCRH 1
#elif defined(__TRICORE__)
#define _RA_MEMMAP_USE_TASKING 1
#elif defined(__RH850__)
#define _RA_MEMMAP_USE_CCRH 1
#endif
#endif

/* =========================================================================
 * Code sections (.text.autosar_code)
 * ========================================================================= */
#if defined(START_SEC_CODE) || defined(SWC_START_SEC_CODE) || \
    defined(BSW_START_SEC_CODE) || defined(MCAL_START_SEC_CODE) || \
    defined(RTE_START_SEC_CODE)
#undef START_SEC_CODE
#undef SWC_START_SEC_CODE
#undef BSW_START_SEC_CODE
#undef MCAL_START_SEC_CODE
#undef RTE_START_SEC_CODE
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code ".text.autosar_code"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".text.autosar_code" ax
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text .text.autosar_code
#endif

#elif defined(STOP_SEC_CODE) || defined(SWC_STOP_SEC_CODE) || \
    defined(BSW_STOP_SEC_CODE) || defined(MCAL_STOP_SEC_CODE) || \
    defined(RTE_STOP_SEC_CODE)
#undef STOP_SEC_CODE
#undef SWC_STOP_SEC_CODE
#undef BSW_STOP_SEC_CODE
#undef MCAL_STOP_SEC_CODE
#undef RTE_STOP_SEC_CODE
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text default
#endif

/* =========================================================================
 * Read-only constant sections (.rodata.autosar_const)
 * ========================================================================= */
#elif defined(START_SEC_CONST_UNSPECIFIED) || defined(START_SEC_CONST_8) || \
    defined(START_SEC_CONST_16) || defined(START_SEC_CONST_32) || \
    defined(SWC_START_SEC_CONST_UNSPECIFIED) || \
    defined(SWC_START_SEC_CONST_8) || defined(SWC_START_SEC_CONST_16) || \
    defined(SWC_START_SEC_CONST_32) || \
    defined(BSW_START_SEC_CONST_UNSPECIFIED) || \
    defined(BSW_START_SEC_CONST_8) || defined(BSW_START_SEC_CONST_16) || \
    defined(BSW_START_SEC_CONST_32) || \
    defined(MCAL_START_SEC_CONST_UNSPECIFIED) || \
    defined(MCAL_START_SEC_CONST_8) || defined(MCAL_START_SEC_CONST_16) || \
    defined(MCAL_START_SEC_CONST_32) || \
    defined(RTE_START_SEC_CONST_UNSPECIFIED) || \
    defined(RTE_START_SEC_CONST_8) || defined(RTE_START_SEC_CONST_16) || \
    defined(RTE_START_SEC_CONST_32)
#undef START_SEC_CONST_UNSPECIFIED
#undef START_SEC_CONST_8
#undef START_SEC_CONST_16
#undef START_SEC_CONST_32
#undef SWC_START_SEC_CONST_UNSPECIFIED
#undef SWC_START_SEC_CONST_8
#undef SWC_START_SEC_CONST_16
#undef SWC_START_SEC_CONST_32
#undef BSW_START_SEC_CONST_UNSPECIFIED
#undef BSW_START_SEC_CONST_8
#undef BSW_START_SEC_CONST_16
#undef BSW_START_SEC_CONST_32
#undef MCAL_START_SEC_CONST_UNSPECIFIED
#undef MCAL_START_SEC_CONST_8
#undef MCAL_START_SEC_CONST_16
#undef MCAL_START_SEC_CONST_32
#undef RTE_START_SEC_CONST_UNSPECIFIED
#undef RTE_START_SEC_CONST_8
#undef RTE_START_SEC_CONST_16
#undef RTE_START_SEC_CONST_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farrom ".rodata.autosar_const"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".rodata.autosar_const" a
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section const ".rodata.autosar_const"
#endif

#elif defined(STOP_SEC_CONST_UNSPECIFIED) || defined(STOP_SEC_CONST_8) || \
    defined(STOP_SEC_CONST_16) || defined(STOP_SEC_CONST_32) || \
    defined(SWC_STOP_SEC_CONST_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_CONST_8) || defined(SWC_STOP_SEC_CONST_16) || \
    defined(SWC_STOP_SEC_CONST_32) || \
    defined(BSW_STOP_SEC_CONST_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_CONST_8) || defined(BSW_STOP_SEC_CONST_16) || \
    defined(BSW_STOP_SEC_CONST_32) || \
    defined(MCAL_STOP_SEC_CONST_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_CONST_8) || defined(MCAL_STOP_SEC_CONST_16) || \
    defined(MCAL_STOP_SEC_CONST_32) || \
    defined(RTE_STOP_SEC_CONST_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_CONST_8) || defined(RTE_STOP_SEC_CONST_16) || \
    defined(RTE_STOP_SEC_CONST_32)
#undef STOP_SEC_CONST_UNSPECIFIED
#undef STOP_SEC_CONST_8
#undef STOP_SEC_CONST_16
#undef STOP_SEC_CONST_32
#undef SWC_STOP_SEC_CONST_UNSPECIFIED
#undef SWC_STOP_SEC_CONST_8
#undef SWC_STOP_SEC_CONST_16
#undef SWC_STOP_SEC_CONST_32
#undef BSW_STOP_SEC_CONST_UNSPECIFIED
#undef BSW_STOP_SEC_CONST_8
#undef BSW_STOP_SEC_CONST_16
#undef BSW_STOP_SEC_CONST_32
#undef MCAL_STOP_SEC_CONST_UNSPECIFIED
#undef MCAL_STOP_SEC_CONST_8
#undef MCAL_STOP_SEC_CONST_16
#undef MCAL_STOP_SEC_CONST_32
#undef RTE_STOP_SEC_CONST_UNSPECIFIED
#undef RTE_STOP_SEC_CONST_8
#undef RTE_STOP_SEC_CONST_16
#undef RTE_STOP_SEC_CONST_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * Initialized variable sections (.data.autosar_data)
 * ========================================================================= */
#elif defined(START_SEC_VAR_INIT_UNSPECIFIED) || \
    defined(START_SEC_VAR_INIT_8) || defined(START_SEC_VAR_INIT_16) || \
    defined(START_SEC_VAR_INIT_32) || \
    defined(SWC_START_SEC_VAR_INIT_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_INIT_8) || \
    defined(SWC_START_SEC_VAR_INIT_16) || \
    defined(SWC_START_SEC_VAR_INIT_32) || \
    defined(BSW_START_SEC_VAR_INIT_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_INIT_8) || \
    defined(BSW_START_SEC_VAR_INIT_16) || \
    defined(BSW_START_SEC_VAR_INIT_32) || \
    defined(MCAL_START_SEC_VAR_INIT_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_INIT_8) || \
    defined(MCAL_START_SEC_VAR_INIT_16) || \
    defined(MCAL_START_SEC_VAR_INIT_32) || \
    defined(RTE_START_SEC_VAR_INIT_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_INIT_8) || \
    defined(RTE_START_SEC_VAR_INIT_16) || defined(RTE_START_SEC_VAR_INIT_32)
#undef START_SEC_VAR_INIT_UNSPECIFIED
#undef START_SEC_VAR_INIT_8
#undef START_SEC_VAR_INIT_16
#undef START_SEC_VAR_INIT_32
#undef SWC_START_SEC_VAR_INIT_UNSPECIFIED
#undef SWC_START_SEC_VAR_INIT_8
#undef SWC_START_SEC_VAR_INIT_16
#undef SWC_START_SEC_VAR_INIT_32
#undef BSW_START_SEC_VAR_INIT_UNSPECIFIED
#undef BSW_START_SEC_VAR_INIT_8
#undef BSW_START_SEC_VAR_INIT_16
#undef BSW_START_SEC_VAR_INIT_32
#undef MCAL_START_SEC_VAR_INIT_UNSPECIFIED
#undef MCAL_START_SEC_VAR_INIT_8
#undef MCAL_START_SEC_VAR_INIT_16
#undef MCAL_START_SEC_VAR_INIT_32
#undef RTE_START_SEC_VAR_INIT_UNSPECIFIED
#undef RTE_START_SEC_VAR_INIT_8
#undef RTE_START_SEC_VAR_INIT_16
#undef RTE_START_SEC_VAR_INIT_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section fardata ".data.autosar_data"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".data.autosar_data" aw
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section data .data.autosar_data
#endif

#elif defined(STOP_SEC_VAR_INIT_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_INIT_8) || defined(STOP_SEC_VAR_INIT_16) || \
    defined(STOP_SEC_VAR_INIT_32) || \
    defined(SWC_STOP_SEC_VAR_INIT_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_INIT_8) || defined(SWC_STOP_SEC_VAR_INIT_16) || \
    defined(SWC_STOP_SEC_VAR_INIT_32) || \
    defined(BSW_STOP_SEC_VAR_INIT_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_INIT_8) || defined(BSW_STOP_SEC_VAR_INIT_16) || \
    defined(BSW_STOP_SEC_VAR_INIT_32) || \
    defined(MCAL_STOP_SEC_VAR_INIT_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_INIT_8) || \
    defined(MCAL_STOP_SEC_VAR_INIT_16) || \
    defined(MCAL_STOP_SEC_VAR_INIT_32) || \
    defined(RTE_STOP_SEC_VAR_INIT_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_INIT_8) || defined(RTE_STOP_SEC_VAR_INIT_16) || \
    defined(RTE_STOP_SEC_VAR_INIT_32)
#undef STOP_SEC_VAR_INIT_UNSPECIFIED
#undef STOP_SEC_VAR_INIT_8
#undef STOP_SEC_VAR_INIT_16
#undef STOP_SEC_VAR_INIT_32
#undef SWC_STOP_SEC_VAR_INIT_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_INIT_8
#undef SWC_STOP_SEC_VAR_INIT_16
#undef SWC_STOP_SEC_VAR_INIT_32
#undef BSW_STOP_SEC_VAR_INIT_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_INIT_8
#undef BSW_STOP_SEC_VAR_INIT_16
#undef BSW_STOP_SEC_VAR_INIT_32
#undef MCAL_STOP_SEC_VAR_INIT_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_INIT_8
#undef MCAL_STOP_SEC_VAR_INIT_16
#undef MCAL_STOP_SEC_VAR_INIT_32
#undef RTE_STOP_SEC_VAR_INIT_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_INIT_8
#undef RTE_STOP_SEC_VAR_INIT_16
#undef RTE_STOP_SEC_VAR_INIT_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * Zero-initialized (cleared / BSS) variable sections (.bss.autosar_bss)
 * ========================================================================= */
#elif defined(START_SEC_VAR_CLEARED_UNSPECIFIED) || \
    defined(START_SEC_VAR_CLEARED_8) || defined(START_SEC_VAR_CLEARED_16) || \
    defined(START_SEC_VAR_CLEARED_32) || \
    defined(SWC_START_SEC_VAR_CLEARED_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_CLEARED_8) || \
    defined(SWC_START_SEC_VAR_CLEARED_16) || \
    defined(SWC_START_SEC_VAR_CLEARED_32) || \
    defined(BSW_START_SEC_VAR_CLEARED_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_CLEARED_8) || \
    defined(BSW_START_SEC_VAR_CLEARED_16) || \
    defined(BSW_START_SEC_VAR_CLEARED_32) || \
    defined(MCAL_START_SEC_VAR_CLEARED_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_CLEARED_8) || \
    defined(MCAL_START_SEC_VAR_CLEARED_16) || \
    defined(MCAL_START_SEC_VAR_CLEARED_32) || \
    defined(RTE_START_SEC_VAR_CLEARED_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_CLEARED_8) || \
    defined(RTE_START_SEC_VAR_CLEARED_16) || \
    defined(RTE_START_SEC_VAR_CLEARED_32)
#undef START_SEC_VAR_CLEARED_UNSPECIFIED
#undef START_SEC_VAR_CLEARED_8
#undef START_SEC_VAR_CLEARED_16
#undef START_SEC_VAR_CLEARED_32
#undef SWC_START_SEC_VAR_CLEARED_UNSPECIFIED
#undef SWC_START_SEC_VAR_CLEARED_8
#undef SWC_START_SEC_VAR_CLEARED_16
#undef SWC_START_SEC_VAR_CLEARED_32
#undef BSW_START_SEC_VAR_CLEARED_UNSPECIFIED
#undef BSW_START_SEC_VAR_CLEARED_8
#undef BSW_START_SEC_VAR_CLEARED_16
#undef BSW_START_SEC_VAR_CLEARED_32
#undef MCAL_START_SEC_VAR_CLEARED_UNSPECIFIED
#undef MCAL_START_SEC_VAR_CLEARED_8
#undef MCAL_START_SEC_VAR_CLEARED_16
#undef MCAL_START_SEC_VAR_CLEARED_32
#undef RTE_START_SEC_VAR_CLEARED_UNSPECIFIED
#undef RTE_START_SEC_VAR_CLEARED_8
#undef RTE_START_SEC_VAR_CLEARED_16
#undef RTE_START_SEC_VAR_CLEARED_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".bss.autosar_bss"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".bss.autosar_bss" awB
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .bss.autosar_bss
#endif

#elif defined(STOP_SEC_VAR_CLEARED_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_CLEARED_8) || defined(STOP_SEC_VAR_CLEARED_16) || \
    defined(STOP_SEC_VAR_CLEARED_32) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_8) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_16) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_32) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_8) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_16) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_32) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_8) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_16) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_32) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_8) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_16) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_32)
#undef STOP_SEC_VAR_CLEARED_UNSPECIFIED
#undef STOP_SEC_VAR_CLEARED_8
#undef STOP_SEC_VAR_CLEARED_16
#undef STOP_SEC_VAR_CLEARED_32
#undef SWC_STOP_SEC_VAR_CLEARED_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_CLEARED_8
#undef SWC_STOP_SEC_VAR_CLEARED_16
#undef SWC_STOP_SEC_VAR_CLEARED_32
#undef BSW_STOP_SEC_VAR_CLEARED_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_CLEARED_8
#undef BSW_STOP_SEC_VAR_CLEARED_16
#undef BSW_STOP_SEC_VAR_CLEARED_32
#undef MCAL_STOP_SEC_VAR_CLEARED_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_CLEARED_8
#undef MCAL_STOP_SEC_VAR_CLEARED_16
#undef MCAL_STOP_SEC_VAR_CLEARED_32
#undef RTE_STOP_SEC_VAR_CLEARED_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_CLEARED_8
#undef RTE_STOP_SEC_VAR_CLEARED_16
#undef RTE_STOP_SEC_VAR_CLEARED_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * Non-initialized (noinit / noclear) variable sections (.noinit.autosar_noinit)
 * ========================================================================= */
#elif defined(START_SEC_VAR_NO_INIT_UNSPECIFIED) || \
    defined(START_SEC_VAR_NO_INIT_8) || defined(START_SEC_VAR_NO_INIT_16) || \
    defined(START_SEC_VAR_NO_INIT_32) || \
    defined(START_SEC_VAR_NOINIT_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_NO_INIT_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_NO_INIT_8) || \
    defined(SWC_START_SEC_VAR_NO_INIT_16) || \
    defined(SWC_START_SEC_VAR_NO_INIT_32) || \
    defined(SWC_START_SEC_VAR_NOINIT_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_NO_INIT_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_NO_INIT_8) || \
    defined(BSW_START_SEC_VAR_NO_INIT_16) || \
    defined(BSW_START_SEC_VAR_NO_INIT_32) || \
    defined(BSW_START_SEC_VAR_NOINIT_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_8) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_16) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_32) || \
    defined(MCAL_START_SEC_VAR_NOINIT_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_NO_INIT_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_NO_INIT_8) || \
    defined(RTE_START_SEC_VAR_NO_INIT_16) || \
    defined(RTE_START_SEC_VAR_NO_INIT_32) || \
    defined(RTE_START_SEC_VAR_NOINIT_UNSPECIFIED)
#undef START_SEC_VAR_NO_INIT_UNSPECIFIED
#undef START_SEC_VAR_NO_INIT_8
#undef START_SEC_VAR_NO_INIT_16
#undef START_SEC_VAR_NO_INIT_32
#undef START_SEC_VAR_NOINIT_UNSPECIFIED
#undef SWC_START_SEC_VAR_NO_INIT_UNSPECIFIED
#undef SWC_START_SEC_VAR_NO_INIT_8
#undef SWC_START_SEC_VAR_NO_INIT_16
#undef SWC_START_SEC_VAR_NO_INIT_32
#undef SWC_START_SEC_VAR_NOINIT_UNSPECIFIED
#undef BSW_START_SEC_VAR_NO_INIT_UNSPECIFIED
#undef BSW_START_SEC_VAR_NO_INIT_8
#undef BSW_START_SEC_VAR_NO_INIT_16
#undef BSW_START_SEC_VAR_NO_INIT_32
#undef BSW_START_SEC_VAR_NOINIT_UNSPECIFIED
#undef MCAL_START_SEC_VAR_NO_INIT_UNSPECIFIED
#undef MCAL_START_SEC_VAR_NO_INIT_8
#undef MCAL_START_SEC_VAR_NO_INIT_16
#undef MCAL_START_SEC_VAR_NO_INIT_32
#undef MCAL_START_SEC_VAR_NOINIT_UNSPECIFIED
#undef RTE_START_SEC_VAR_NO_INIT_UNSPECIFIED
#undef RTE_START_SEC_VAR_NO_INIT_8
#undef RTE_START_SEC_VAR_NO_INIT_16
#undef RTE_START_SEC_VAR_NO_INIT_32
#undef RTE_START_SEC_VAR_NOINIT_UNSPECIFIED
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma noclear
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".noinit.autosar_noinit" awc
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .noinit.autosar_noinit
#endif

#elif defined(STOP_SEC_VAR_NO_INIT_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_NO_INIT_8) || defined(STOP_SEC_VAR_NO_INIT_16) || \
    defined(STOP_SEC_VAR_NO_INIT_32) || \
    defined(STOP_SEC_VAR_NOINIT_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_8) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_16) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_32) || \
    defined(SWC_STOP_SEC_VAR_NOINIT_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_8) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_16) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_32) || \
    defined(BSW_STOP_SEC_VAR_NOINIT_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_8) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_16) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_32) || \
    defined(MCAL_STOP_SEC_VAR_NOINIT_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_8) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_16) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_32) || \
    defined(RTE_STOP_SEC_VAR_NOINIT_UNSPECIFIED)
#undef STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#undef STOP_SEC_VAR_NO_INIT_8
#undef STOP_SEC_VAR_NO_INIT_16
#undef STOP_SEC_VAR_NO_INIT_32
#undef STOP_SEC_VAR_NOINIT_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_NO_INIT_8
#undef SWC_STOP_SEC_VAR_NO_INIT_16
#undef SWC_STOP_SEC_VAR_NO_INIT_32
#undef SWC_STOP_SEC_VAR_NOINIT_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_NO_INIT_8
#undef BSW_STOP_SEC_VAR_NO_INIT_16
#undef BSW_STOP_SEC_VAR_NO_INIT_32
#undef BSW_STOP_SEC_VAR_NOINIT_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_NO_INIT_8
#undef MCAL_STOP_SEC_VAR_NO_INIT_16
#undef MCAL_STOP_SEC_VAR_NO_INIT_32
#undef MCAL_STOP_SEC_VAR_NOINIT_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_NO_INIT_8
#undef RTE_STOP_SEC_VAR_NO_INIT_16
#undef RTE_STOP_SEC_VAR_NO_INIT_32
#undef RTE_STOP_SEC_VAR_NOINIT_UNSPECIFIED
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma endnoclear
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * Fast code sections (PSPR0 on TriCore, CFLASH on RH850) (.text_fast.autosar_code_fast)
 * ========================================================================= */
#elif defined(START_SEC_CODE_FAST) || defined(SWC_START_SEC_CODE_FAST) || \
    defined(BSW_START_SEC_CODE_FAST) || defined(MCAL_START_SEC_CODE_FAST) || \
    defined(RTE_START_SEC_CODE_FAST)
#undef START_SEC_CODE_FAST
#undef SWC_START_SEC_CODE_FAST
#undef BSW_START_SEC_CODE_FAST
#undef MCAL_START_SEC_CODE_FAST
#undef RTE_START_SEC_CODE_FAST
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code ".text_fast.autosar_code_fast"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".text_fast.autosar_code_fast" ax
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text .text_fast.autosar_code_fast
#endif

#elif defined(STOP_SEC_CODE_FAST) || defined(SWC_STOP_SEC_CODE_FAST) || \
    defined(BSW_STOP_SEC_CODE_FAST) || defined(MCAL_STOP_SEC_CODE_FAST) || \
    defined(RTE_STOP_SEC_CODE_FAST)
#undef STOP_SEC_CODE_FAST
#undef SWC_STOP_SEC_CODE_FAST
#undef BSW_STOP_SEC_CODE_FAST
#undef MCAL_STOP_SEC_CODE_FAST
#undef RTE_STOP_SEC_CODE_FAST
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text default
#endif

/* =========================================================================
 * Fast read-only constant sections (.sdata2 on TriCore, .rodata on RH850) (.srodata.autosar_const_fast)
 * ========================================================================= */
#elif defined(START_SEC_CONST_FAST) || \
    defined(START_SEC_CONST_FAST_UNSPECIFIED) || \
    defined(START_SEC_CONST_FAST_8) || defined(START_SEC_CONST_FAST_16) || \
    defined(START_SEC_CONST_FAST_32) || defined(SWC_START_SEC_CONST_FAST) || \
    defined(SWC_START_SEC_CONST_FAST_UNSPECIFIED) || \
    defined(SWC_START_SEC_CONST_FAST_8) || \
    defined(SWC_START_SEC_CONST_FAST_16) || \
    defined(SWC_START_SEC_CONST_FAST_32) || \
    defined(BSW_START_SEC_CONST_FAST) || \
    defined(BSW_START_SEC_CONST_FAST_UNSPECIFIED) || \
    defined(BSW_START_SEC_CONST_FAST_8) || \
    defined(BSW_START_SEC_CONST_FAST_16) || \
    defined(BSW_START_SEC_CONST_FAST_32) || \
    defined(MCAL_START_SEC_CONST_FAST) || \
    defined(MCAL_START_SEC_CONST_FAST_UNSPECIFIED) || \
    defined(MCAL_START_SEC_CONST_FAST_8) || \
    defined(MCAL_START_SEC_CONST_FAST_16) || \
    defined(MCAL_START_SEC_CONST_FAST_32) || \
    defined(RTE_START_SEC_CONST_FAST) || \
    defined(RTE_START_SEC_CONST_FAST_UNSPECIFIED) || \
    defined(RTE_START_SEC_CONST_FAST_8) || \
    defined(RTE_START_SEC_CONST_FAST_16) || \
    defined(RTE_START_SEC_CONST_FAST_32)
#undef START_SEC_CONST_FAST
#undef START_SEC_CONST_FAST_UNSPECIFIED
#undef START_SEC_CONST_FAST_8
#undef START_SEC_CONST_FAST_16
#undef START_SEC_CONST_FAST_32
#undef SWC_START_SEC_CONST_FAST
#undef SWC_START_SEC_CONST_FAST_UNSPECIFIED
#undef SWC_START_SEC_CONST_FAST_8
#undef SWC_START_SEC_CONST_FAST_16
#undef SWC_START_SEC_CONST_FAST_32
#undef BSW_START_SEC_CONST_FAST
#undef BSW_START_SEC_CONST_FAST_UNSPECIFIED
#undef BSW_START_SEC_CONST_FAST_8
#undef BSW_START_SEC_CONST_FAST_16
#undef BSW_START_SEC_CONST_FAST_32
#undef MCAL_START_SEC_CONST_FAST
#undef MCAL_START_SEC_CONST_FAST_UNSPECIFIED
#undef MCAL_START_SEC_CONST_FAST_8
#undef MCAL_START_SEC_CONST_FAST_16
#undef MCAL_START_SEC_CONST_FAST_32
#undef RTE_START_SEC_CONST_FAST
#undef RTE_START_SEC_CONST_FAST_UNSPECIFIED
#undef RTE_START_SEC_CONST_FAST_8
#undef RTE_START_SEC_CONST_FAST_16
#undef RTE_START_SEC_CONST_FAST_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farrom ".srodata.autosar_const_fast"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".srodata.autosar_const_fast" a
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section const ".srodata.autosar_const_fast"
#endif

#elif defined(STOP_SEC_CONST_FAST) || \
    defined(STOP_SEC_CONST_FAST_UNSPECIFIED) || \
    defined(STOP_SEC_CONST_FAST_8) || defined(STOP_SEC_CONST_FAST_16) || \
    defined(STOP_SEC_CONST_FAST_32) || defined(SWC_STOP_SEC_CONST_FAST) || \
    defined(SWC_STOP_SEC_CONST_FAST_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_CONST_FAST_8) || \
    defined(SWC_STOP_SEC_CONST_FAST_16) || \
    defined(SWC_STOP_SEC_CONST_FAST_32) || \
    defined(BSW_STOP_SEC_CONST_FAST) || \
    defined(BSW_STOP_SEC_CONST_FAST_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_CONST_FAST_8) || \
    defined(BSW_STOP_SEC_CONST_FAST_16) || \
    defined(BSW_STOP_SEC_CONST_FAST_32) || \
    defined(MCAL_STOP_SEC_CONST_FAST) || \
    defined(MCAL_STOP_SEC_CONST_FAST_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_CONST_FAST_8) || \
    defined(MCAL_STOP_SEC_CONST_FAST_16) || \
    defined(MCAL_STOP_SEC_CONST_FAST_32) || \
    defined(RTE_STOP_SEC_CONST_FAST) || \
    defined(RTE_STOP_SEC_CONST_FAST_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_CONST_FAST_8) || \
    defined(RTE_STOP_SEC_CONST_FAST_16) || defined(RTE_STOP_SEC_CONST_FAST_32)
#undef STOP_SEC_CONST_FAST
#undef STOP_SEC_CONST_FAST_UNSPECIFIED
#undef STOP_SEC_CONST_FAST_8
#undef STOP_SEC_CONST_FAST_16
#undef STOP_SEC_CONST_FAST_32
#undef SWC_STOP_SEC_CONST_FAST
#undef SWC_STOP_SEC_CONST_FAST_UNSPECIFIED
#undef SWC_STOP_SEC_CONST_FAST_8
#undef SWC_STOP_SEC_CONST_FAST_16
#undef SWC_STOP_SEC_CONST_FAST_32
#undef BSW_STOP_SEC_CONST_FAST
#undef BSW_STOP_SEC_CONST_FAST_UNSPECIFIED
#undef BSW_STOP_SEC_CONST_FAST_8
#undef BSW_STOP_SEC_CONST_FAST_16
#undef BSW_STOP_SEC_CONST_FAST_32
#undef MCAL_STOP_SEC_CONST_FAST
#undef MCAL_STOP_SEC_CONST_FAST_UNSPECIFIED
#undef MCAL_STOP_SEC_CONST_FAST_8
#undef MCAL_STOP_SEC_CONST_FAST_16
#undef MCAL_STOP_SEC_CONST_FAST_32
#undef RTE_STOP_SEC_CONST_FAST
#undef RTE_STOP_SEC_CONST_FAST_UNSPECIFIED
#undef RTE_STOP_SEC_CONST_FAST_8
#undef RTE_STOP_SEC_CONST_FAST_16
#undef RTE_STOP_SEC_CONST_FAST_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * Fast initialized variable sections (SDA .sdata) (.sdata.autosar_var_fast)
 * ========================================================================= */
#elif defined(START_SEC_VAR_FAST_INIT_UNSPECIFIED) || \
    defined(START_SEC_VAR_FAST_INIT_8) || \
    defined(START_SEC_VAR_FAST_INIT_16) || \
    defined(START_SEC_VAR_FAST_INIT_32) || \
    defined(SWC_START_SEC_VAR_FAST_INIT_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_FAST_INIT_8) || \
    defined(SWC_START_SEC_VAR_FAST_INIT_16) || \
    defined(SWC_START_SEC_VAR_FAST_INIT_32) || \
    defined(BSW_START_SEC_VAR_FAST_INIT_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_FAST_INIT_8) || \
    defined(BSW_START_SEC_VAR_FAST_INIT_16) || \
    defined(BSW_START_SEC_VAR_FAST_INIT_32) || \
    defined(MCAL_START_SEC_VAR_FAST_INIT_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_FAST_INIT_8) || \
    defined(MCAL_START_SEC_VAR_FAST_INIT_16) || \
    defined(MCAL_START_SEC_VAR_FAST_INIT_32) || \
    defined(RTE_START_SEC_VAR_FAST_INIT_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_FAST_INIT_8) || \
    defined(RTE_START_SEC_VAR_FAST_INIT_16) || \
    defined(RTE_START_SEC_VAR_FAST_INIT_32)
#undef START_SEC_VAR_FAST_INIT_UNSPECIFIED
#undef START_SEC_VAR_FAST_INIT_8
#undef START_SEC_VAR_FAST_INIT_16
#undef START_SEC_VAR_FAST_INIT_32
#undef SWC_START_SEC_VAR_FAST_INIT_UNSPECIFIED
#undef SWC_START_SEC_VAR_FAST_INIT_8
#undef SWC_START_SEC_VAR_FAST_INIT_16
#undef SWC_START_SEC_VAR_FAST_INIT_32
#undef BSW_START_SEC_VAR_FAST_INIT_UNSPECIFIED
#undef BSW_START_SEC_VAR_FAST_INIT_8
#undef BSW_START_SEC_VAR_FAST_INIT_16
#undef BSW_START_SEC_VAR_FAST_INIT_32
#undef MCAL_START_SEC_VAR_FAST_INIT_UNSPECIFIED
#undef MCAL_START_SEC_VAR_FAST_INIT_8
#undef MCAL_START_SEC_VAR_FAST_INIT_16
#undef MCAL_START_SEC_VAR_FAST_INIT_32
#undef RTE_START_SEC_VAR_FAST_INIT_UNSPECIFIED
#undef RTE_START_SEC_VAR_FAST_INIT_8
#undef RTE_START_SEC_VAR_FAST_INIT_16
#undef RTE_START_SEC_VAR_FAST_INIT_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section fardata ".sdata.autosar_var_fast"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".sdata.autosar_var_fast" aws
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section gp_disp16 .sdata.autosar_var_fast
#endif

#elif defined(STOP_SEC_VAR_FAST_INIT_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_FAST_INIT_8) || \
    defined(STOP_SEC_VAR_FAST_INIT_16) || \
    defined(STOP_SEC_VAR_FAST_INIT_32) || \
    defined(SWC_STOP_SEC_VAR_FAST_INIT_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_FAST_INIT_8) || \
    defined(SWC_STOP_SEC_VAR_FAST_INIT_16) || \
    defined(SWC_STOP_SEC_VAR_FAST_INIT_32) || \
    defined(BSW_STOP_SEC_VAR_FAST_INIT_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_FAST_INIT_8) || \
    defined(BSW_STOP_SEC_VAR_FAST_INIT_16) || \
    defined(BSW_STOP_SEC_VAR_FAST_INIT_32) || \
    defined(MCAL_STOP_SEC_VAR_FAST_INIT_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_FAST_INIT_8) || \
    defined(MCAL_STOP_SEC_VAR_FAST_INIT_16) || \
    defined(MCAL_STOP_SEC_VAR_FAST_INIT_32) || \
    defined(RTE_STOP_SEC_VAR_FAST_INIT_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_FAST_INIT_8) || \
    defined(RTE_STOP_SEC_VAR_FAST_INIT_16) || \
    defined(RTE_STOP_SEC_VAR_FAST_INIT_32)
#undef STOP_SEC_VAR_FAST_INIT_UNSPECIFIED
#undef STOP_SEC_VAR_FAST_INIT_8
#undef STOP_SEC_VAR_FAST_INIT_16
#undef STOP_SEC_VAR_FAST_INIT_32
#undef SWC_STOP_SEC_VAR_FAST_INIT_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_FAST_INIT_8
#undef SWC_STOP_SEC_VAR_FAST_INIT_16
#undef SWC_STOP_SEC_VAR_FAST_INIT_32
#undef BSW_STOP_SEC_VAR_FAST_INIT_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_FAST_INIT_8
#undef BSW_STOP_SEC_VAR_FAST_INIT_16
#undef BSW_STOP_SEC_VAR_FAST_INIT_32
#undef MCAL_STOP_SEC_VAR_FAST_INIT_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_FAST_INIT_8
#undef MCAL_STOP_SEC_VAR_FAST_INIT_16
#undef MCAL_STOP_SEC_VAR_FAST_INIT_32
#undef RTE_STOP_SEC_VAR_FAST_INIT_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_FAST_INIT_8
#undef RTE_STOP_SEC_VAR_FAST_INIT_16
#undef RTE_STOP_SEC_VAR_FAST_INIT_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * Fast zero-initialized variable sections (SDA .sbss) (.sbss.autosar_var_fast)
 * ========================================================================= */
#elif defined(START_SEC_VAR_FAST_CLEARED_UNSPECIFIED) || \
    defined(START_SEC_VAR_FAST_CLEARED_8) || \
    defined(START_SEC_VAR_FAST_CLEARED_16) || \
    defined(START_SEC_VAR_FAST_CLEARED_32) || \
    defined(SWC_START_SEC_VAR_FAST_CLEARED_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_FAST_CLEARED_8) || \
    defined(SWC_START_SEC_VAR_FAST_CLEARED_16) || \
    defined(SWC_START_SEC_VAR_FAST_CLEARED_32) || \
    defined(BSW_START_SEC_VAR_FAST_CLEARED_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_FAST_CLEARED_8) || \
    defined(BSW_START_SEC_VAR_FAST_CLEARED_16) || \
    defined(BSW_START_SEC_VAR_FAST_CLEARED_32) || \
    defined(MCAL_START_SEC_VAR_FAST_CLEARED_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_FAST_CLEARED_8) || \
    defined(MCAL_START_SEC_VAR_FAST_CLEARED_16) || \
    defined(MCAL_START_SEC_VAR_FAST_CLEARED_32) || \
    defined(RTE_START_SEC_VAR_FAST_CLEARED_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_FAST_CLEARED_8) || \
    defined(RTE_START_SEC_VAR_FAST_CLEARED_16) || \
    defined(RTE_START_SEC_VAR_FAST_CLEARED_32)
#undef START_SEC_VAR_FAST_CLEARED_UNSPECIFIED
#undef START_SEC_VAR_FAST_CLEARED_8
#undef START_SEC_VAR_FAST_CLEARED_16
#undef START_SEC_VAR_FAST_CLEARED_32
#undef SWC_START_SEC_VAR_FAST_CLEARED_UNSPECIFIED
#undef SWC_START_SEC_VAR_FAST_CLEARED_8
#undef SWC_START_SEC_VAR_FAST_CLEARED_16
#undef SWC_START_SEC_VAR_FAST_CLEARED_32
#undef BSW_START_SEC_VAR_FAST_CLEARED_UNSPECIFIED
#undef BSW_START_SEC_VAR_FAST_CLEARED_8
#undef BSW_START_SEC_VAR_FAST_CLEARED_16
#undef BSW_START_SEC_VAR_FAST_CLEARED_32
#undef MCAL_START_SEC_VAR_FAST_CLEARED_UNSPECIFIED
#undef MCAL_START_SEC_VAR_FAST_CLEARED_8
#undef MCAL_START_SEC_VAR_FAST_CLEARED_16
#undef MCAL_START_SEC_VAR_FAST_CLEARED_32
#undef RTE_START_SEC_VAR_FAST_CLEARED_UNSPECIFIED
#undef RTE_START_SEC_VAR_FAST_CLEARED_8
#undef RTE_START_SEC_VAR_FAST_CLEARED_16
#undef RTE_START_SEC_VAR_FAST_CLEARED_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".sbss.autosar_var_fast"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".sbss.autosar_var_fast" awB
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .sbss.autosar_var_fast
#endif

#elif defined(STOP_SEC_VAR_FAST_CLEARED_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_FAST_CLEARED_8) || \
    defined(STOP_SEC_VAR_FAST_CLEARED_16) || \
    defined(STOP_SEC_VAR_FAST_CLEARED_32) || \
    defined(SWC_STOP_SEC_VAR_FAST_CLEARED_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_FAST_CLEARED_8) || \
    defined(SWC_STOP_SEC_VAR_FAST_CLEARED_16) || \
    defined(SWC_STOP_SEC_VAR_FAST_CLEARED_32) || \
    defined(BSW_STOP_SEC_VAR_FAST_CLEARED_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_FAST_CLEARED_8) || \
    defined(BSW_STOP_SEC_VAR_FAST_CLEARED_16) || \
    defined(BSW_STOP_SEC_VAR_FAST_CLEARED_32) || \
    defined(MCAL_STOP_SEC_VAR_FAST_CLEARED_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_FAST_CLEARED_8) || \
    defined(MCAL_STOP_SEC_VAR_FAST_CLEARED_16) || \
    defined(MCAL_STOP_SEC_VAR_FAST_CLEARED_32) || \
    defined(RTE_STOP_SEC_VAR_FAST_CLEARED_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_FAST_CLEARED_8) || \
    defined(RTE_STOP_SEC_VAR_FAST_CLEARED_16) || \
    defined(RTE_STOP_SEC_VAR_FAST_CLEARED_32)
#undef STOP_SEC_VAR_FAST_CLEARED_UNSPECIFIED
#undef STOP_SEC_VAR_FAST_CLEARED_8
#undef STOP_SEC_VAR_FAST_CLEARED_16
#undef STOP_SEC_VAR_FAST_CLEARED_32
#undef SWC_STOP_SEC_VAR_FAST_CLEARED_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_FAST_CLEARED_8
#undef SWC_STOP_SEC_VAR_FAST_CLEARED_16
#undef SWC_STOP_SEC_VAR_FAST_CLEARED_32
#undef BSW_STOP_SEC_VAR_FAST_CLEARED_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_FAST_CLEARED_8
#undef BSW_STOP_SEC_VAR_FAST_CLEARED_16
#undef BSW_STOP_SEC_VAR_FAST_CLEARED_32
#undef MCAL_STOP_SEC_VAR_FAST_CLEARED_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_FAST_CLEARED_8
#undef MCAL_STOP_SEC_VAR_FAST_CLEARED_16
#undef MCAL_STOP_SEC_VAR_FAST_CLEARED_32
#undef RTE_STOP_SEC_VAR_FAST_CLEARED_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_FAST_CLEARED_8
#undef RTE_STOP_SEC_VAR_FAST_CLEARED_16
#undef RTE_STOP_SEC_VAR_FAST_CLEARED_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * Fast non-initialized variable sections (.noinit.autosar_var_fast)
 * ========================================================================= */
#elif defined(START_SEC_VAR_FAST_NO_INIT_UNSPECIFIED) || \
    defined(START_SEC_VAR_FAST_NO_INIT_8) || \
    defined(START_SEC_VAR_FAST_NO_INIT_16) || \
    defined(START_SEC_VAR_FAST_NO_INIT_32) || \
    defined(START_SEC_VAR_FAST_NOINIT_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_FAST_NO_INIT_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_FAST_NO_INIT_8) || \
    defined(SWC_START_SEC_VAR_FAST_NO_INIT_16) || \
    defined(SWC_START_SEC_VAR_FAST_NO_INIT_32) || \
    defined(SWC_START_SEC_VAR_FAST_NOINIT_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_FAST_NO_INIT_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_FAST_NO_INIT_8) || \
    defined(BSW_START_SEC_VAR_FAST_NO_INIT_16) || \
    defined(BSW_START_SEC_VAR_FAST_NO_INIT_32) || \
    defined(BSW_START_SEC_VAR_FAST_NOINIT_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_FAST_NO_INIT_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_FAST_NO_INIT_8) || \
    defined(MCAL_START_SEC_VAR_FAST_NO_INIT_16) || \
    defined(MCAL_START_SEC_VAR_FAST_NO_INIT_32) || \
    defined(MCAL_START_SEC_VAR_FAST_NOINIT_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_FAST_NO_INIT_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_FAST_NO_INIT_8) || \
    defined(RTE_START_SEC_VAR_FAST_NO_INIT_16) || \
    defined(RTE_START_SEC_VAR_FAST_NO_INIT_32) || \
    defined(RTE_START_SEC_VAR_FAST_NOINIT_UNSPECIFIED)
#undef START_SEC_VAR_FAST_NO_INIT_UNSPECIFIED
#undef START_SEC_VAR_FAST_NO_INIT_8
#undef START_SEC_VAR_FAST_NO_INIT_16
#undef START_SEC_VAR_FAST_NO_INIT_32
#undef START_SEC_VAR_FAST_NOINIT_UNSPECIFIED
#undef SWC_START_SEC_VAR_FAST_NO_INIT_UNSPECIFIED
#undef SWC_START_SEC_VAR_FAST_NO_INIT_8
#undef SWC_START_SEC_VAR_FAST_NO_INIT_16
#undef SWC_START_SEC_VAR_FAST_NO_INIT_32
#undef SWC_START_SEC_VAR_FAST_NOINIT_UNSPECIFIED
#undef BSW_START_SEC_VAR_FAST_NO_INIT_UNSPECIFIED
#undef BSW_START_SEC_VAR_FAST_NO_INIT_8
#undef BSW_START_SEC_VAR_FAST_NO_INIT_16
#undef BSW_START_SEC_VAR_FAST_NO_INIT_32
#undef BSW_START_SEC_VAR_FAST_NOINIT_UNSPECIFIED
#undef MCAL_START_SEC_VAR_FAST_NO_INIT_UNSPECIFIED
#undef MCAL_START_SEC_VAR_FAST_NO_INIT_8
#undef MCAL_START_SEC_VAR_FAST_NO_INIT_16
#undef MCAL_START_SEC_VAR_FAST_NO_INIT_32
#undef MCAL_START_SEC_VAR_FAST_NOINIT_UNSPECIFIED
#undef RTE_START_SEC_VAR_FAST_NO_INIT_UNSPECIFIED
#undef RTE_START_SEC_VAR_FAST_NO_INIT_8
#undef RTE_START_SEC_VAR_FAST_NO_INIT_16
#undef RTE_START_SEC_VAR_FAST_NO_INIT_32
#undef RTE_START_SEC_VAR_FAST_NOINIT_UNSPECIFIED
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".noinit.autosar_var_fast"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".noinit.autosar_var_fast" awc
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .noinit.autosar_var_fast
#endif

#elif defined(STOP_SEC_VAR_FAST_NO_INIT_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_FAST_NO_INIT_8) || \
    defined(STOP_SEC_VAR_FAST_NO_INIT_16) || \
    defined(STOP_SEC_VAR_FAST_NO_INIT_32) || \
    defined(STOP_SEC_VAR_FAST_NOINIT_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_FAST_NO_INIT_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_FAST_NO_INIT_8) || \
    defined(SWC_STOP_SEC_VAR_FAST_NO_INIT_16) || \
    defined(SWC_STOP_SEC_VAR_FAST_NO_INIT_32) || \
    defined(SWC_STOP_SEC_VAR_FAST_NOINIT_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_FAST_NO_INIT_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_FAST_NO_INIT_8) || \
    defined(BSW_STOP_SEC_VAR_FAST_NO_INIT_16) || \
    defined(BSW_STOP_SEC_VAR_FAST_NO_INIT_32) || \
    defined(BSW_STOP_SEC_VAR_FAST_NOINIT_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_FAST_NO_INIT_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_FAST_NO_INIT_8) || \
    defined(MCAL_STOP_SEC_VAR_FAST_NO_INIT_16) || \
    defined(MCAL_STOP_SEC_VAR_FAST_NO_INIT_32) || \
    defined(MCAL_STOP_SEC_VAR_FAST_NOINIT_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_FAST_NO_INIT_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_FAST_NO_INIT_8) || \
    defined(RTE_STOP_SEC_VAR_FAST_NO_INIT_16) || \
    defined(RTE_STOP_SEC_VAR_FAST_NO_INIT_32) || \
    defined(RTE_STOP_SEC_VAR_FAST_NOINIT_UNSPECIFIED)
#undef STOP_SEC_VAR_FAST_NO_INIT_UNSPECIFIED
#undef STOP_SEC_VAR_FAST_NO_INIT_8
#undef STOP_SEC_VAR_FAST_NO_INIT_16
#undef STOP_SEC_VAR_FAST_NO_INIT_32
#undef STOP_SEC_VAR_FAST_NOINIT_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_FAST_NO_INIT_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_FAST_NO_INIT_8
#undef SWC_STOP_SEC_VAR_FAST_NO_INIT_16
#undef SWC_STOP_SEC_VAR_FAST_NO_INIT_32
#undef SWC_STOP_SEC_VAR_FAST_NOINIT_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_FAST_NO_INIT_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_FAST_NO_INIT_8
#undef BSW_STOP_SEC_VAR_FAST_NO_INIT_16
#undef BSW_STOP_SEC_VAR_FAST_NO_INIT_32
#undef BSW_STOP_SEC_VAR_FAST_NOINIT_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_FAST_NO_INIT_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_FAST_NO_INIT_8
#undef MCAL_STOP_SEC_VAR_FAST_NO_INIT_16
#undef MCAL_STOP_SEC_VAR_FAST_NO_INIT_32
#undef MCAL_STOP_SEC_VAR_FAST_NOINIT_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_FAST_NO_INIT_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_FAST_NO_INIT_8
#undef RTE_STOP_SEC_VAR_FAST_NO_INIT_16
#undef RTE_STOP_SEC_VAR_FAST_NO_INIT_32
#undef RTE_STOP_SEC_VAR_FAST_NOINIT_UNSPECIFIED
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * Calibration constant sections (.cal_overlay)
 * ========================================================================= */
#elif defined(START_SEC_CALIB_UNSPECIFIED) || defined(START_SEC_CALIB_8) || \
    defined(START_SEC_CALIB_16) || defined(START_SEC_CALIB_32) || \
    defined(SWC_START_SEC_CALIB_UNSPECIFIED) || \
    defined(SWC_START_SEC_CALIB_8) || defined(SWC_START_SEC_CALIB_16) || \
    defined(SWC_START_SEC_CALIB_32) || \
    defined(BSW_START_SEC_CALIB_UNSPECIFIED) || \
    defined(BSW_START_SEC_CALIB_8) || defined(BSW_START_SEC_CALIB_16) || \
    defined(BSW_START_SEC_CALIB_32) || \
    defined(MCAL_START_SEC_CALIB_UNSPECIFIED) || \
    defined(MCAL_START_SEC_CALIB_8) || defined(MCAL_START_SEC_CALIB_16) || \
    defined(MCAL_START_SEC_CALIB_32) || \
    defined(RTE_START_SEC_CALIB_UNSPECIFIED) || \
    defined(RTE_START_SEC_CALIB_8) || defined(RTE_START_SEC_CALIB_16) || \
    defined(RTE_START_SEC_CALIB_32)
#undef START_SEC_CALIB_UNSPECIFIED
#undef START_SEC_CALIB_8
#undef START_SEC_CALIB_16
#undef START_SEC_CALIB_32
#undef SWC_START_SEC_CALIB_UNSPECIFIED
#undef SWC_START_SEC_CALIB_8
#undef SWC_START_SEC_CALIB_16
#undef SWC_START_SEC_CALIB_32
#undef BSW_START_SEC_CALIB_UNSPECIFIED
#undef BSW_START_SEC_CALIB_8
#undef BSW_START_SEC_CALIB_16
#undef BSW_START_SEC_CALIB_32
#undef MCAL_START_SEC_CALIB_UNSPECIFIED
#undef MCAL_START_SEC_CALIB_8
#undef MCAL_START_SEC_CALIB_16
#undef MCAL_START_SEC_CALIB_32
#undef RTE_START_SEC_CALIB_UNSPECIFIED
#undef RTE_START_SEC_CALIB_8
#undef RTE_START_SEC_CALIB_16
#undef RTE_START_SEC_CALIB_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farrom ".cal_overlay"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".cal_overlay" a
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section const ".cal_overlay"
#endif

#elif defined(STOP_SEC_CALIB_UNSPECIFIED) || defined(STOP_SEC_CALIB_8) || \
    defined(STOP_SEC_CALIB_16) || defined(STOP_SEC_CALIB_32) || \
    defined(SWC_STOP_SEC_CALIB_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_CALIB_8) || defined(SWC_STOP_SEC_CALIB_16) || \
    defined(SWC_STOP_SEC_CALIB_32) || \
    defined(BSW_STOP_SEC_CALIB_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_CALIB_8) || defined(BSW_STOP_SEC_CALIB_16) || \
    defined(BSW_STOP_SEC_CALIB_32) || \
    defined(MCAL_STOP_SEC_CALIB_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_CALIB_8) || defined(MCAL_STOP_SEC_CALIB_16) || \
    defined(MCAL_STOP_SEC_CALIB_32) || \
    defined(RTE_STOP_SEC_CALIB_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_CALIB_8) || defined(RTE_STOP_SEC_CALIB_16) || \
    defined(RTE_STOP_SEC_CALIB_32)
#undef STOP_SEC_CALIB_UNSPECIFIED
#undef STOP_SEC_CALIB_8
#undef STOP_SEC_CALIB_16
#undef STOP_SEC_CALIB_32
#undef SWC_STOP_SEC_CALIB_UNSPECIFIED
#undef SWC_STOP_SEC_CALIB_8
#undef SWC_STOP_SEC_CALIB_16
#undef SWC_STOP_SEC_CALIB_32
#undef BSW_STOP_SEC_CALIB_UNSPECIFIED
#undef BSW_STOP_SEC_CALIB_8
#undef BSW_STOP_SEC_CALIB_16
#undef BSW_STOP_SEC_CALIB_32
#undef MCAL_STOP_SEC_CALIB_UNSPECIFIED
#undef MCAL_STOP_SEC_CALIB_8
#undef MCAL_STOP_SEC_CALIB_16
#undef MCAL_STOP_SEC_CALIB_32
#undef RTE_STOP_SEC_CALIB_UNSPECIFIED
#undef RTE_STOP_SEC_CALIB_8
#undef RTE_STOP_SEC_CALIB_16
#undef RTE_STOP_SEC_CALIB_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * TriCore CPU0 PSPR code section (.pspr_code_tc0)
 * ========================================================================= */
#elif defined(START_SEC_CODE_TC0) || defined(SWC_START_SEC_CODE_TC0) || \
    defined(BSW_START_SEC_CODE_TC0) || defined(MCAL_START_SEC_CODE_TC0) || \
    defined(RTE_START_SEC_CODE_TC0)
#undef START_SEC_CODE_TC0
#undef SWC_START_SEC_CODE_TC0
#undef BSW_START_SEC_CODE_TC0
#undef MCAL_START_SEC_CODE_TC0
#undef RTE_START_SEC_CODE_TC0
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code ".pspr_code_tc0"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".pspr_code_tc0" ax
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text .pspr_code_tc0
#endif

#elif defined(STOP_SEC_CODE_TC0) || defined(SWC_STOP_SEC_CODE_TC0) || \
    defined(BSW_STOP_SEC_CODE_TC0) || defined(MCAL_STOP_SEC_CODE_TC0) || \
    defined(RTE_STOP_SEC_CODE_TC0)
#undef STOP_SEC_CODE_TC0
#undef SWC_STOP_SEC_CODE_TC0
#undef BSW_STOP_SEC_CODE_TC0
#undef MCAL_STOP_SEC_CODE_TC0
#undef RTE_STOP_SEC_CODE_TC0
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text default
#endif

/* =========================================================================
 * TriCore CPU0 DSPR initialized data section (.data_tc0)
 * ========================================================================= */
#elif defined(START_SEC_VAR_INIT_TC0) || \
    defined(START_SEC_VAR_INIT_TC0_UNSPECIFIED) || \
    defined(START_SEC_VAR_INIT_TC0_8) || \
    defined(START_SEC_VAR_INIT_TC0_16) || \
    defined(START_SEC_VAR_INIT_TC0_32) || \
    defined(SWC_START_SEC_VAR_INIT_TC0) || \
    defined(SWC_START_SEC_VAR_INIT_TC0_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_INIT_TC0_8) || \
    defined(SWC_START_SEC_VAR_INIT_TC0_16) || \
    defined(SWC_START_SEC_VAR_INIT_TC0_32) || \
    defined(BSW_START_SEC_VAR_INIT_TC0) || \
    defined(BSW_START_SEC_VAR_INIT_TC0_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_INIT_TC0_8) || \
    defined(BSW_START_SEC_VAR_INIT_TC0_16) || \
    defined(BSW_START_SEC_VAR_INIT_TC0_32) || \
    defined(MCAL_START_SEC_VAR_INIT_TC0) || \
    defined(MCAL_START_SEC_VAR_INIT_TC0_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_INIT_TC0_8) || \
    defined(MCAL_START_SEC_VAR_INIT_TC0_16) || \
    defined(MCAL_START_SEC_VAR_INIT_TC0_32) || \
    defined(RTE_START_SEC_VAR_INIT_TC0) || \
    defined(RTE_START_SEC_VAR_INIT_TC0_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_INIT_TC0_8) || \
    defined(RTE_START_SEC_VAR_INIT_TC0_16) || \
    defined(RTE_START_SEC_VAR_INIT_TC0_32)
#undef START_SEC_VAR_INIT_TC0
#undef START_SEC_VAR_INIT_TC0_UNSPECIFIED
#undef START_SEC_VAR_INIT_TC0_8
#undef START_SEC_VAR_INIT_TC0_16
#undef START_SEC_VAR_INIT_TC0_32
#undef SWC_START_SEC_VAR_INIT_TC0
#undef SWC_START_SEC_VAR_INIT_TC0_UNSPECIFIED
#undef SWC_START_SEC_VAR_INIT_TC0_8
#undef SWC_START_SEC_VAR_INIT_TC0_16
#undef SWC_START_SEC_VAR_INIT_TC0_32
#undef BSW_START_SEC_VAR_INIT_TC0
#undef BSW_START_SEC_VAR_INIT_TC0_UNSPECIFIED
#undef BSW_START_SEC_VAR_INIT_TC0_8
#undef BSW_START_SEC_VAR_INIT_TC0_16
#undef BSW_START_SEC_VAR_INIT_TC0_32
#undef MCAL_START_SEC_VAR_INIT_TC0
#undef MCAL_START_SEC_VAR_INIT_TC0_UNSPECIFIED
#undef MCAL_START_SEC_VAR_INIT_TC0_8
#undef MCAL_START_SEC_VAR_INIT_TC0_16
#undef MCAL_START_SEC_VAR_INIT_TC0_32
#undef RTE_START_SEC_VAR_INIT_TC0
#undef RTE_START_SEC_VAR_INIT_TC0_UNSPECIFIED
#undef RTE_START_SEC_VAR_INIT_TC0_8
#undef RTE_START_SEC_VAR_INIT_TC0_16
#undef RTE_START_SEC_VAR_INIT_TC0_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section fardata ".data_tc0"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".data_tc0" aw
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section data .data_tc0
#endif

#elif defined(STOP_SEC_VAR_INIT_TC0) || \
    defined(STOP_SEC_VAR_INIT_TC0_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_INIT_TC0_8) || defined(STOP_SEC_VAR_INIT_TC0_16) || \
    defined(STOP_SEC_VAR_INIT_TC0_32) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC0) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC0_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC0_8) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC0_16) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC0_32) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC0) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC0_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC0_8) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC0_16) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC0_32) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC0) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC0_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC0_8) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC0_16) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC0_32) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC0) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC0_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC0_8) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC0_16) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC0_32)
#undef STOP_SEC_VAR_INIT_TC0
#undef STOP_SEC_VAR_INIT_TC0_UNSPECIFIED
#undef STOP_SEC_VAR_INIT_TC0_8
#undef STOP_SEC_VAR_INIT_TC0_16
#undef STOP_SEC_VAR_INIT_TC0_32
#undef SWC_STOP_SEC_VAR_INIT_TC0
#undef SWC_STOP_SEC_VAR_INIT_TC0_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_INIT_TC0_8
#undef SWC_STOP_SEC_VAR_INIT_TC0_16
#undef SWC_STOP_SEC_VAR_INIT_TC0_32
#undef BSW_STOP_SEC_VAR_INIT_TC0
#undef BSW_STOP_SEC_VAR_INIT_TC0_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_INIT_TC0_8
#undef BSW_STOP_SEC_VAR_INIT_TC0_16
#undef BSW_STOP_SEC_VAR_INIT_TC0_32
#undef MCAL_STOP_SEC_VAR_INIT_TC0
#undef MCAL_STOP_SEC_VAR_INIT_TC0_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_INIT_TC0_8
#undef MCAL_STOP_SEC_VAR_INIT_TC0_16
#undef MCAL_STOP_SEC_VAR_INIT_TC0_32
#undef RTE_STOP_SEC_VAR_INIT_TC0
#undef RTE_STOP_SEC_VAR_INIT_TC0_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_INIT_TC0_8
#undef RTE_STOP_SEC_VAR_INIT_TC0_16
#undef RTE_STOP_SEC_VAR_INIT_TC0_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * TriCore CPU0 DSPR cleared BSS section (.bss_tc0)
 * ========================================================================= */
#elif defined(START_SEC_VAR_CLEARED_TC0) || \
    defined(START_SEC_VAR_CLEARED_TC0_UNSPECIFIED) || \
    defined(START_SEC_VAR_CLEARED_TC0_8) || \
    defined(START_SEC_VAR_CLEARED_TC0_16) || \
    defined(START_SEC_VAR_CLEARED_TC0_32) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC0) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC0_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC0_8) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC0_16) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC0_32) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC0) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC0_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC0_8) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC0_16) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC0_32) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC0) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC0_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC0_8) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC0_16) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC0_32) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC0) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC0_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC0_8) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC0_16) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC0_32)
#undef START_SEC_VAR_CLEARED_TC0
#undef START_SEC_VAR_CLEARED_TC0_UNSPECIFIED
#undef START_SEC_VAR_CLEARED_TC0_8
#undef START_SEC_VAR_CLEARED_TC0_16
#undef START_SEC_VAR_CLEARED_TC0_32
#undef SWC_START_SEC_VAR_CLEARED_TC0
#undef SWC_START_SEC_VAR_CLEARED_TC0_UNSPECIFIED
#undef SWC_START_SEC_VAR_CLEARED_TC0_8
#undef SWC_START_SEC_VAR_CLEARED_TC0_16
#undef SWC_START_SEC_VAR_CLEARED_TC0_32
#undef BSW_START_SEC_VAR_CLEARED_TC0
#undef BSW_START_SEC_VAR_CLEARED_TC0_UNSPECIFIED
#undef BSW_START_SEC_VAR_CLEARED_TC0_8
#undef BSW_START_SEC_VAR_CLEARED_TC0_16
#undef BSW_START_SEC_VAR_CLEARED_TC0_32
#undef MCAL_START_SEC_VAR_CLEARED_TC0
#undef MCAL_START_SEC_VAR_CLEARED_TC0_UNSPECIFIED
#undef MCAL_START_SEC_VAR_CLEARED_TC0_8
#undef MCAL_START_SEC_VAR_CLEARED_TC0_16
#undef MCAL_START_SEC_VAR_CLEARED_TC0_32
#undef RTE_START_SEC_VAR_CLEARED_TC0
#undef RTE_START_SEC_VAR_CLEARED_TC0_UNSPECIFIED
#undef RTE_START_SEC_VAR_CLEARED_TC0_8
#undef RTE_START_SEC_VAR_CLEARED_TC0_16
#undef RTE_START_SEC_VAR_CLEARED_TC0_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".bss_tc0"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".bss_tc0" awB
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .bss_tc0
#endif

#elif defined(STOP_SEC_VAR_CLEARED_TC0) || \
    defined(STOP_SEC_VAR_CLEARED_TC0_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_CLEARED_TC0_8) || \
    defined(STOP_SEC_VAR_CLEARED_TC0_16) || \
    defined(STOP_SEC_VAR_CLEARED_TC0_32) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC0) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC0_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC0_8) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC0_16) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC0_32) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC0) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC0_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC0_8) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC0_16) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC0_32) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC0) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC0_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC0_8) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC0_16) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC0_32) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC0) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC0_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC0_8) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC0_16) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC0_32)
#undef STOP_SEC_VAR_CLEARED_TC0
#undef STOP_SEC_VAR_CLEARED_TC0_UNSPECIFIED
#undef STOP_SEC_VAR_CLEARED_TC0_8
#undef STOP_SEC_VAR_CLEARED_TC0_16
#undef STOP_SEC_VAR_CLEARED_TC0_32
#undef SWC_STOP_SEC_VAR_CLEARED_TC0
#undef SWC_STOP_SEC_VAR_CLEARED_TC0_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_CLEARED_TC0_8
#undef SWC_STOP_SEC_VAR_CLEARED_TC0_16
#undef SWC_STOP_SEC_VAR_CLEARED_TC0_32
#undef BSW_STOP_SEC_VAR_CLEARED_TC0
#undef BSW_STOP_SEC_VAR_CLEARED_TC0_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_CLEARED_TC0_8
#undef BSW_STOP_SEC_VAR_CLEARED_TC0_16
#undef BSW_STOP_SEC_VAR_CLEARED_TC0_32
#undef MCAL_STOP_SEC_VAR_CLEARED_TC0
#undef MCAL_STOP_SEC_VAR_CLEARED_TC0_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_CLEARED_TC0_8
#undef MCAL_STOP_SEC_VAR_CLEARED_TC0_16
#undef MCAL_STOP_SEC_VAR_CLEARED_TC0_32
#undef RTE_STOP_SEC_VAR_CLEARED_TC0
#undef RTE_STOP_SEC_VAR_CLEARED_TC0_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_CLEARED_TC0_8
#undef RTE_STOP_SEC_VAR_CLEARED_TC0_16
#undef RTE_STOP_SEC_VAR_CLEARED_TC0_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * TriCore CPU0 DSPR no-init section (.noinit_tc0)
 * ========================================================================= */
#elif defined(START_SEC_VAR_NO_INIT_TC0) || \
    defined(START_SEC_VAR_NO_INIT_TC0_UNSPECIFIED) || \
    defined(START_SEC_VAR_NO_INIT_TC0_8) || \
    defined(START_SEC_VAR_NO_INIT_TC0_16) || \
    defined(START_SEC_VAR_NO_INIT_TC0_32) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC0) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC0_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC0_8) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC0_16) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC0_32) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC0) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC0_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC0_8) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC0_16) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC0_32) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC0) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC0_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC0_8) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC0_16) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC0_32) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC0) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC0_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC0_8) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC0_16) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC0_32)
#undef START_SEC_VAR_NO_INIT_TC0
#undef START_SEC_VAR_NO_INIT_TC0_UNSPECIFIED
#undef START_SEC_VAR_NO_INIT_TC0_8
#undef START_SEC_VAR_NO_INIT_TC0_16
#undef START_SEC_VAR_NO_INIT_TC0_32
#undef SWC_START_SEC_VAR_NO_INIT_TC0
#undef SWC_START_SEC_VAR_NO_INIT_TC0_UNSPECIFIED
#undef SWC_START_SEC_VAR_NO_INIT_TC0_8
#undef SWC_START_SEC_VAR_NO_INIT_TC0_16
#undef SWC_START_SEC_VAR_NO_INIT_TC0_32
#undef BSW_START_SEC_VAR_NO_INIT_TC0
#undef BSW_START_SEC_VAR_NO_INIT_TC0_UNSPECIFIED
#undef BSW_START_SEC_VAR_NO_INIT_TC0_8
#undef BSW_START_SEC_VAR_NO_INIT_TC0_16
#undef BSW_START_SEC_VAR_NO_INIT_TC0_32
#undef MCAL_START_SEC_VAR_NO_INIT_TC0
#undef MCAL_START_SEC_VAR_NO_INIT_TC0_UNSPECIFIED
#undef MCAL_START_SEC_VAR_NO_INIT_TC0_8
#undef MCAL_START_SEC_VAR_NO_INIT_TC0_16
#undef MCAL_START_SEC_VAR_NO_INIT_TC0_32
#undef RTE_START_SEC_VAR_NO_INIT_TC0
#undef RTE_START_SEC_VAR_NO_INIT_TC0_UNSPECIFIED
#undef RTE_START_SEC_VAR_NO_INIT_TC0_8
#undef RTE_START_SEC_VAR_NO_INIT_TC0_16
#undef RTE_START_SEC_VAR_NO_INIT_TC0_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".noinit_tc0"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".noinit_tc0" awc
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .noinit_tc0
#endif

#elif defined(STOP_SEC_VAR_NO_INIT_TC0) || \
    defined(STOP_SEC_VAR_NO_INIT_TC0_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_NO_INIT_TC0_8) || \
    defined(STOP_SEC_VAR_NO_INIT_TC0_16) || \
    defined(STOP_SEC_VAR_NO_INIT_TC0_32) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC0) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC0_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC0_8) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC0_16) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC0_32) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC0) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC0_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC0_8) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC0_16) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC0_32) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC0) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC0_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC0_8) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC0_16) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC0_32) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC0) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC0_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC0_8) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC0_16) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC0_32)
#undef STOP_SEC_VAR_NO_INIT_TC0
#undef STOP_SEC_VAR_NO_INIT_TC0_UNSPECIFIED
#undef STOP_SEC_VAR_NO_INIT_TC0_8
#undef STOP_SEC_VAR_NO_INIT_TC0_16
#undef STOP_SEC_VAR_NO_INIT_TC0_32
#undef SWC_STOP_SEC_VAR_NO_INIT_TC0
#undef SWC_STOP_SEC_VAR_NO_INIT_TC0_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_NO_INIT_TC0_8
#undef SWC_STOP_SEC_VAR_NO_INIT_TC0_16
#undef SWC_STOP_SEC_VAR_NO_INIT_TC0_32
#undef BSW_STOP_SEC_VAR_NO_INIT_TC0
#undef BSW_STOP_SEC_VAR_NO_INIT_TC0_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_NO_INIT_TC0_8
#undef BSW_STOP_SEC_VAR_NO_INIT_TC0_16
#undef BSW_STOP_SEC_VAR_NO_INIT_TC0_32
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC0
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC0_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC0_8
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC0_16
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC0_32
#undef RTE_STOP_SEC_VAR_NO_INIT_TC0
#undef RTE_STOP_SEC_VAR_NO_INIT_TC0_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_NO_INIT_TC0_8
#undef RTE_STOP_SEC_VAR_NO_INIT_TC0_16
#undef RTE_STOP_SEC_VAR_NO_INIT_TC0_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * TriCore CPU1 PSPR code section (.pspr_code_tc1)
 * ========================================================================= */
#elif defined(START_SEC_CODE_TC1) || defined(SWC_START_SEC_CODE_TC1) || \
    defined(BSW_START_SEC_CODE_TC1) || defined(MCAL_START_SEC_CODE_TC1) || \
    defined(RTE_START_SEC_CODE_TC1)
#undef START_SEC_CODE_TC1
#undef SWC_START_SEC_CODE_TC1
#undef BSW_START_SEC_CODE_TC1
#undef MCAL_START_SEC_CODE_TC1
#undef RTE_START_SEC_CODE_TC1
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code ".pspr_code_tc1"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".pspr_code_tc1" ax
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text .pspr_code_tc1
#endif

#elif defined(STOP_SEC_CODE_TC1) || defined(SWC_STOP_SEC_CODE_TC1) || \
    defined(BSW_STOP_SEC_CODE_TC1) || defined(MCAL_STOP_SEC_CODE_TC1) || \
    defined(RTE_STOP_SEC_CODE_TC1)
#undef STOP_SEC_CODE_TC1
#undef SWC_STOP_SEC_CODE_TC1
#undef BSW_STOP_SEC_CODE_TC1
#undef MCAL_STOP_SEC_CODE_TC1
#undef RTE_STOP_SEC_CODE_TC1
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text default
#endif

/* =========================================================================
 * TriCore CPU1 DSPR initialized data section (.data_tc1)
 * ========================================================================= */
#elif defined(START_SEC_VAR_INIT_TC1) || \
    defined(START_SEC_VAR_INIT_TC1_UNSPECIFIED) || \
    defined(START_SEC_VAR_INIT_TC1_8) || \
    defined(START_SEC_VAR_INIT_TC1_16) || \
    defined(START_SEC_VAR_INIT_TC1_32) || \
    defined(SWC_START_SEC_VAR_INIT_TC1) || \
    defined(SWC_START_SEC_VAR_INIT_TC1_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_INIT_TC1_8) || \
    defined(SWC_START_SEC_VAR_INIT_TC1_16) || \
    defined(SWC_START_SEC_VAR_INIT_TC1_32) || \
    defined(BSW_START_SEC_VAR_INIT_TC1) || \
    defined(BSW_START_SEC_VAR_INIT_TC1_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_INIT_TC1_8) || \
    defined(BSW_START_SEC_VAR_INIT_TC1_16) || \
    defined(BSW_START_SEC_VAR_INIT_TC1_32) || \
    defined(MCAL_START_SEC_VAR_INIT_TC1) || \
    defined(MCAL_START_SEC_VAR_INIT_TC1_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_INIT_TC1_8) || \
    defined(MCAL_START_SEC_VAR_INIT_TC1_16) || \
    defined(MCAL_START_SEC_VAR_INIT_TC1_32) || \
    defined(RTE_START_SEC_VAR_INIT_TC1) || \
    defined(RTE_START_SEC_VAR_INIT_TC1_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_INIT_TC1_8) || \
    defined(RTE_START_SEC_VAR_INIT_TC1_16) || \
    defined(RTE_START_SEC_VAR_INIT_TC1_32)
#undef START_SEC_VAR_INIT_TC1
#undef START_SEC_VAR_INIT_TC1_UNSPECIFIED
#undef START_SEC_VAR_INIT_TC1_8
#undef START_SEC_VAR_INIT_TC1_16
#undef START_SEC_VAR_INIT_TC1_32
#undef SWC_START_SEC_VAR_INIT_TC1
#undef SWC_START_SEC_VAR_INIT_TC1_UNSPECIFIED
#undef SWC_START_SEC_VAR_INIT_TC1_8
#undef SWC_START_SEC_VAR_INIT_TC1_16
#undef SWC_START_SEC_VAR_INIT_TC1_32
#undef BSW_START_SEC_VAR_INIT_TC1
#undef BSW_START_SEC_VAR_INIT_TC1_UNSPECIFIED
#undef BSW_START_SEC_VAR_INIT_TC1_8
#undef BSW_START_SEC_VAR_INIT_TC1_16
#undef BSW_START_SEC_VAR_INIT_TC1_32
#undef MCAL_START_SEC_VAR_INIT_TC1
#undef MCAL_START_SEC_VAR_INIT_TC1_UNSPECIFIED
#undef MCAL_START_SEC_VAR_INIT_TC1_8
#undef MCAL_START_SEC_VAR_INIT_TC1_16
#undef MCAL_START_SEC_VAR_INIT_TC1_32
#undef RTE_START_SEC_VAR_INIT_TC1
#undef RTE_START_SEC_VAR_INIT_TC1_UNSPECIFIED
#undef RTE_START_SEC_VAR_INIT_TC1_8
#undef RTE_START_SEC_VAR_INIT_TC1_16
#undef RTE_START_SEC_VAR_INIT_TC1_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section fardata ".data_tc1"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".data_tc1" aw
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section data .data_tc1
#endif

#elif defined(STOP_SEC_VAR_INIT_TC1) || \
    defined(STOP_SEC_VAR_INIT_TC1_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_INIT_TC1_8) || defined(STOP_SEC_VAR_INIT_TC1_16) || \
    defined(STOP_SEC_VAR_INIT_TC1_32) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC1) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC1_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC1_8) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC1_16) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC1_32) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC1) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC1_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC1_8) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC1_16) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC1_32) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC1) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC1_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC1_8) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC1_16) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC1_32) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC1) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC1_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC1_8) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC1_16) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC1_32)
#undef STOP_SEC_VAR_INIT_TC1
#undef STOP_SEC_VAR_INIT_TC1_UNSPECIFIED
#undef STOP_SEC_VAR_INIT_TC1_8
#undef STOP_SEC_VAR_INIT_TC1_16
#undef STOP_SEC_VAR_INIT_TC1_32
#undef SWC_STOP_SEC_VAR_INIT_TC1
#undef SWC_STOP_SEC_VAR_INIT_TC1_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_INIT_TC1_8
#undef SWC_STOP_SEC_VAR_INIT_TC1_16
#undef SWC_STOP_SEC_VAR_INIT_TC1_32
#undef BSW_STOP_SEC_VAR_INIT_TC1
#undef BSW_STOP_SEC_VAR_INIT_TC1_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_INIT_TC1_8
#undef BSW_STOP_SEC_VAR_INIT_TC1_16
#undef BSW_STOP_SEC_VAR_INIT_TC1_32
#undef MCAL_STOP_SEC_VAR_INIT_TC1
#undef MCAL_STOP_SEC_VAR_INIT_TC1_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_INIT_TC1_8
#undef MCAL_STOP_SEC_VAR_INIT_TC1_16
#undef MCAL_STOP_SEC_VAR_INIT_TC1_32
#undef RTE_STOP_SEC_VAR_INIT_TC1
#undef RTE_STOP_SEC_VAR_INIT_TC1_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_INIT_TC1_8
#undef RTE_STOP_SEC_VAR_INIT_TC1_16
#undef RTE_STOP_SEC_VAR_INIT_TC1_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * TriCore CPU1 DSPR cleared BSS section (.bss_tc1)
 * ========================================================================= */
#elif defined(START_SEC_VAR_CLEARED_TC1) || \
    defined(START_SEC_VAR_CLEARED_TC1_UNSPECIFIED) || \
    defined(START_SEC_VAR_CLEARED_TC1_8) || \
    defined(START_SEC_VAR_CLEARED_TC1_16) || \
    defined(START_SEC_VAR_CLEARED_TC1_32) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC1) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC1_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC1_8) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC1_16) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC1_32) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC1) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC1_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC1_8) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC1_16) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC1_32) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC1) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC1_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC1_8) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC1_16) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC1_32) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC1) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC1_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC1_8) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC1_16) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC1_32)
#undef START_SEC_VAR_CLEARED_TC1
#undef START_SEC_VAR_CLEARED_TC1_UNSPECIFIED
#undef START_SEC_VAR_CLEARED_TC1_8
#undef START_SEC_VAR_CLEARED_TC1_16
#undef START_SEC_VAR_CLEARED_TC1_32
#undef SWC_START_SEC_VAR_CLEARED_TC1
#undef SWC_START_SEC_VAR_CLEARED_TC1_UNSPECIFIED
#undef SWC_START_SEC_VAR_CLEARED_TC1_8
#undef SWC_START_SEC_VAR_CLEARED_TC1_16
#undef SWC_START_SEC_VAR_CLEARED_TC1_32
#undef BSW_START_SEC_VAR_CLEARED_TC1
#undef BSW_START_SEC_VAR_CLEARED_TC1_UNSPECIFIED
#undef BSW_START_SEC_VAR_CLEARED_TC1_8
#undef BSW_START_SEC_VAR_CLEARED_TC1_16
#undef BSW_START_SEC_VAR_CLEARED_TC1_32
#undef MCAL_START_SEC_VAR_CLEARED_TC1
#undef MCAL_START_SEC_VAR_CLEARED_TC1_UNSPECIFIED
#undef MCAL_START_SEC_VAR_CLEARED_TC1_8
#undef MCAL_START_SEC_VAR_CLEARED_TC1_16
#undef MCAL_START_SEC_VAR_CLEARED_TC1_32
#undef RTE_START_SEC_VAR_CLEARED_TC1
#undef RTE_START_SEC_VAR_CLEARED_TC1_UNSPECIFIED
#undef RTE_START_SEC_VAR_CLEARED_TC1_8
#undef RTE_START_SEC_VAR_CLEARED_TC1_16
#undef RTE_START_SEC_VAR_CLEARED_TC1_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".bss_tc1"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".bss_tc1" awB
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .bss_tc1
#endif

#elif defined(STOP_SEC_VAR_CLEARED_TC1) || \
    defined(STOP_SEC_VAR_CLEARED_TC1_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_CLEARED_TC1_8) || \
    defined(STOP_SEC_VAR_CLEARED_TC1_16) || \
    defined(STOP_SEC_VAR_CLEARED_TC1_32) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC1) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC1_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC1_8) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC1_16) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC1_32) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC1) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC1_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC1_8) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC1_16) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC1_32) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC1) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC1_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC1_8) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC1_16) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC1_32) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC1) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC1_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC1_8) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC1_16) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC1_32)
#undef STOP_SEC_VAR_CLEARED_TC1
#undef STOP_SEC_VAR_CLEARED_TC1_UNSPECIFIED
#undef STOP_SEC_VAR_CLEARED_TC1_8
#undef STOP_SEC_VAR_CLEARED_TC1_16
#undef STOP_SEC_VAR_CLEARED_TC1_32
#undef SWC_STOP_SEC_VAR_CLEARED_TC1
#undef SWC_STOP_SEC_VAR_CLEARED_TC1_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_CLEARED_TC1_8
#undef SWC_STOP_SEC_VAR_CLEARED_TC1_16
#undef SWC_STOP_SEC_VAR_CLEARED_TC1_32
#undef BSW_STOP_SEC_VAR_CLEARED_TC1
#undef BSW_STOP_SEC_VAR_CLEARED_TC1_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_CLEARED_TC1_8
#undef BSW_STOP_SEC_VAR_CLEARED_TC1_16
#undef BSW_STOP_SEC_VAR_CLEARED_TC1_32
#undef MCAL_STOP_SEC_VAR_CLEARED_TC1
#undef MCAL_STOP_SEC_VAR_CLEARED_TC1_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_CLEARED_TC1_8
#undef MCAL_STOP_SEC_VAR_CLEARED_TC1_16
#undef MCAL_STOP_SEC_VAR_CLEARED_TC1_32
#undef RTE_STOP_SEC_VAR_CLEARED_TC1
#undef RTE_STOP_SEC_VAR_CLEARED_TC1_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_CLEARED_TC1_8
#undef RTE_STOP_SEC_VAR_CLEARED_TC1_16
#undef RTE_STOP_SEC_VAR_CLEARED_TC1_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * TriCore CPU1 DSPR no-init section (.noinit_tc1)
 * ========================================================================= */
#elif defined(START_SEC_VAR_NO_INIT_TC1) || \
    defined(START_SEC_VAR_NO_INIT_TC1_UNSPECIFIED) || \
    defined(START_SEC_VAR_NO_INIT_TC1_8) || \
    defined(START_SEC_VAR_NO_INIT_TC1_16) || \
    defined(START_SEC_VAR_NO_INIT_TC1_32) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC1) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC1_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC1_8) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC1_16) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC1_32) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC1) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC1_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC1_8) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC1_16) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC1_32) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC1) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC1_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC1_8) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC1_16) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC1_32) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC1) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC1_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC1_8) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC1_16) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC1_32)
#undef START_SEC_VAR_NO_INIT_TC1
#undef START_SEC_VAR_NO_INIT_TC1_UNSPECIFIED
#undef START_SEC_VAR_NO_INIT_TC1_8
#undef START_SEC_VAR_NO_INIT_TC1_16
#undef START_SEC_VAR_NO_INIT_TC1_32
#undef SWC_START_SEC_VAR_NO_INIT_TC1
#undef SWC_START_SEC_VAR_NO_INIT_TC1_UNSPECIFIED
#undef SWC_START_SEC_VAR_NO_INIT_TC1_8
#undef SWC_START_SEC_VAR_NO_INIT_TC1_16
#undef SWC_START_SEC_VAR_NO_INIT_TC1_32
#undef BSW_START_SEC_VAR_NO_INIT_TC1
#undef BSW_START_SEC_VAR_NO_INIT_TC1_UNSPECIFIED
#undef BSW_START_SEC_VAR_NO_INIT_TC1_8
#undef BSW_START_SEC_VAR_NO_INIT_TC1_16
#undef BSW_START_SEC_VAR_NO_INIT_TC1_32
#undef MCAL_START_SEC_VAR_NO_INIT_TC1
#undef MCAL_START_SEC_VAR_NO_INIT_TC1_UNSPECIFIED
#undef MCAL_START_SEC_VAR_NO_INIT_TC1_8
#undef MCAL_START_SEC_VAR_NO_INIT_TC1_16
#undef MCAL_START_SEC_VAR_NO_INIT_TC1_32
#undef RTE_START_SEC_VAR_NO_INIT_TC1
#undef RTE_START_SEC_VAR_NO_INIT_TC1_UNSPECIFIED
#undef RTE_START_SEC_VAR_NO_INIT_TC1_8
#undef RTE_START_SEC_VAR_NO_INIT_TC1_16
#undef RTE_START_SEC_VAR_NO_INIT_TC1_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".noinit_tc1"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".noinit_tc1" awc
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .noinit_tc1
#endif

#elif defined(STOP_SEC_VAR_NO_INIT_TC1) || \
    defined(STOP_SEC_VAR_NO_INIT_TC1_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_NO_INIT_TC1_8) || \
    defined(STOP_SEC_VAR_NO_INIT_TC1_16) || \
    defined(STOP_SEC_VAR_NO_INIT_TC1_32) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC1) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC1_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC1_8) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC1_16) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC1_32) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC1) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC1_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC1_8) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC1_16) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC1_32) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC1) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC1_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC1_8) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC1_16) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC1_32) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC1) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC1_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC1_8) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC1_16) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC1_32)
#undef STOP_SEC_VAR_NO_INIT_TC1
#undef STOP_SEC_VAR_NO_INIT_TC1_UNSPECIFIED
#undef STOP_SEC_VAR_NO_INIT_TC1_8
#undef STOP_SEC_VAR_NO_INIT_TC1_16
#undef STOP_SEC_VAR_NO_INIT_TC1_32
#undef SWC_STOP_SEC_VAR_NO_INIT_TC1
#undef SWC_STOP_SEC_VAR_NO_INIT_TC1_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_NO_INIT_TC1_8
#undef SWC_STOP_SEC_VAR_NO_INIT_TC1_16
#undef SWC_STOP_SEC_VAR_NO_INIT_TC1_32
#undef BSW_STOP_SEC_VAR_NO_INIT_TC1
#undef BSW_STOP_SEC_VAR_NO_INIT_TC1_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_NO_INIT_TC1_8
#undef BSW_STOP_SEC_VAR_NO_INIT_TC1_16
#undef BSW_STOP_SEC_VAR_NO_INIT_TC1_32
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC1
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC1_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC1_8
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC1_16
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC1_32
#undef RTE_STOP_SEC_VAR_NO_INIT_TC1
#undef RTE_STOP_SEC_VAR_NO_INIT_TC1_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_NO_INIT_TC1_8
#undef RTE_STOP_SEC_VAR_NO_INIT_TC1_16
#undef RTE_STOP_SEC_VAR_NO_INIT_TC1_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * TriCore CPU2 PSPR code section (.pspr_code_tc2)
 * ========================================================================= */
#elif defined(START_SEC_CODE_TC2) || defined(SWC_START_SEC_CODE_TC2) || \
    defined(BSW_START_SEC_CODE_TC2) || defined(MCAL_START_SEC_CODE_TC2) || \
    defined(RTE_START_SEC_CODE_TC2)
#undef START_SEC_CODE_TC2
#undef SWC_START_SEC_CODE_TC2
#undef BSW_START_SEC_CODE_TC2
#undef MCAL_START_SEC_CODE_TC2
#undef RTE_START_SEC_CODE_TC2
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code ".pspr_code_tc2"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".pspr_code_tc2" ax
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text .pspr_code_tc2
#endif

#elif defined(STOP_SEC_CODE_TC2) || defined(SWC_STOP_SEC_CODE_TC2) || \
    defined(BSW_STOP_SEC_CODE_TC2) || defined(MCAL_STOP_SEC_CODE_TC2) || \
    defined(RTE_STOP_SEC_CODE_TC2)
#undef STOP_SEC_CODE_TC2
#undef SWC_STOP_SEC_CODE_TC2
#undef BSW_STOP_SEC_CODE_TC2
#undef MCAL_STOP_SEC_CODE_TC2
#undef RTE_STOP_SEC_CODE_TC2
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text default
#endif

/* =========================================================================
 * TriCore CPU2 DSPR initialized data section (.data_tc2)
 * ========================================================================= */
#elif defined(START_SEC_VAR_INIT_TC2) || \
    defined(START_SEC_VAR_INIT_TC2_UNSPECIFIED) || \
    defined(START_SEC_VAR_INIT_TC2_8) || \
    defined(START_SEC_VAR_INIT_TC2_16) || \
    defined(START_SEC_VAR_INIT_TC2_32) || \
    defined(SWC_START_SEC_VAR_INIT_TC2) || \
    defined(SWC_START_SEC_VAR_INIT_TC2_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_INIT_TC2_8) || \
    defined(SWC_START_SEC_VAR_INIT_TC2_16) || \
    defined(SWC_START_SEC_VAR_INIT_TC2_32) || \
    defined(BSW_START_SEC_VAR_INIT_TC2) || \
    defined(BSW_START_SEC_VAR_INIT_TC2_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_INIT_TC2_8) || \
    defined(BSW_START_SEC_VAR_INIT_TC2_16) || \
    defined(BSW_START_SEC_VAR_INIT_TC2_32) || \
    defined(MCAL_START_SEC_VAR_INIT_TC2) || \
    defined(MCAL_START_SEC_VAR_INIT_TC2_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_INIT_TC2_8) || \
    defined(MCAL_START_SEC_VAR_INIT_TC2_16) || \
    defined(MCAL_START_SEC_VAR_INIT_TC2_32) || \
    defined(RTE_START_SEC_VAR_INIT_TC2) || \
    defined(RTE_START_SEC_VAR_INIT_TC2_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_INIT_TC2_8) || \
    defined(RTE_START_SEC_VAR_INIT_TC2_16) || \
    defined(RTE_START_SEC_VAR_INIT_TC2_32)
#undef START_SEC_VAR_INIT_TC2
#undef START_SEC_VAR_INIT_TC2_UNSPECIFIED
#undef START_SEC_VAR_INIT_TC2_8
#undef START_SEC_VAR_INIT_TC2_16
#undef START_SEC_VAR_INIT_TC2_32
#undef SWC_START_SEC_VAR_INIT_TC2
#undef SWC_START_SEC_VAR_INIT_TC2_UNSPECIFIED
#undef SWC_START_SEC_VAR_INIT_TC2_8
#undef SWC_START_SEC_VAR_INIT_TC2_16
#undef SWC_START_SEC_VAR_INIT_TC2_32
#undef BSW_START_SEC_VAR_INIT_TC2
#undef BSW_START_SEC_VAR_INIT_TC2_UNSPECIFIED
#undef BSW_START_SEC_VAR_INIT_TC2_8
#undef BSW_START_SEC_VAR_INIT_TC2_16
#undef BSW_START_SEC_VAR_INIT_TC2_32
#undef MCAL_START_SEC_VAR_INIT_TC2
#undef MCAL_START_SEC_VAR_INIT_TC2_UNSPECIFIED
#undef MCAL_START_SEC_VAR_INIT_TC2_8
#undef MCAL_START_SEC_VAR_INIT_TC2_16
#undef MCAL_START_SEC_VAR_INIT_TC2_32
#undef RTE_START_SEC_VAR_INIT_TC2
#undef RTE_START_SEC_VAR_INIT_TC2_UNSPECIFIED
#undef RTE_START_SEC_VAR_INIT_TC2_8
#undef RTE_START_SEC_VAR_INIT_TC2_16
#undef RTE_START_SEC_VAR_INIT_TC2_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section fardata ".data_tc2"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".data_tc2" aw
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section data .data_tc2
#endif

#elif defined(STOP_SEC_VAR_INIT_TC2) || \
    defined(STOP_SEC_VAR_INIT_TC2_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_INIT_TC2_8) || defined(STOP_SEC_VAR_INIT_TC2_16) || \
    defined(STOP_SEC_VAR_INIT_TC2_32) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC2) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC2_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC2_8) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC2_16) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC2_32) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC2) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC2_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC2_8) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC2_16) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC2_32) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC2) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC2_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC2_8) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC2_16) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC2_32) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC2) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC2_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC2_8) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC2_16) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC2_32)
#undef STOP_SEC_VAR_INIT_TC2
#undef STOP_SEC_VAR_INIT_TC2_UNSPECIFIED
#undef STOP_SEC_VAR_INIT_TC2_8
#undef STOP_SEC_VAR_INIT_TC2_16
#undef STOP_SEC_VAR_INIT_TC2_32
#undef SWC_STOP_SEC_VAR_INIT_TC2
#undef SWC_STOP_SEC_VAR_INIT_TC2_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_INIT_TC2_8
#undef SWC_STOP_SEC_VAR_INIT_TC2_16
#undef SWC_STOP_SEC_VAR_INIT_TC2_32
#undef BSW_STOP_SEC_VAR_INIT_TC2
#undef BSW_STOP_SEC_VAR_INIT_TC2_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_INIT_TC2_8
#undef BSW_STOP_SEC_VAR_INIT_TC2_16
#undef BSW_STOP_SEC_VAR_INIT_TC2_32
#undef MCAL_STOP_SEC_VAR_INIT_TC2
#undef MCAL_STOP_SEC_VAR_INIT_TC2_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_INIT_TC2_8
#undef MCAL_STOP_SEC_VAR_INIT_TC2_16
#undef MCAL_STOP_SEC_VAR_INIT_TC2_32
#undef RTE_STOP_SEC_VAR_INIT_TC2
#undef RTE_STOP_SEC_VAR_INIT_TC2_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_INIT_TC2_8
#undef RTE_STOP_SEC_VAR_INIT_TC2_16
#undef RTE_STOP_SEC_VAR_INIT_TC2_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * TriCore CPU2 DSPR cleared BSS section (.bss_tc2)
 * ========================================================================= */
#elif defined(START_SEC_VAR_CLEARED_TC2) || \
    defined(START_SEC_VAR_CLEARED_TC2_UNSPECIFIED) || \
    defined(START_SEC_VAR_CLEARED_TC2_8) || \
    defined(START_SEC_VAR_CLEARED_TC2_16) || \
    defined(START_SEC_VAR_CLEARED_TC2_32) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC2) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC2_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC2_8) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC2_16) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC2_32) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC2) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC2_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC2_8) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC2_16) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC2_32) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC2) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC2_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC2_8) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC2_16) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC2_32) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC2) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC2_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC2_8) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC2_16) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC2_32)
#undef START_SEC_VAR_CLEARED_TC2
#undef START_SEC_VAR_CLEARED_TC2_UNSPECIFIED
#undef START_SEC_VAR_CLEARED_TC2_8
#undef START_SEC_VAR_CLEARED_TC2_16
#undef START_SEC_VAR_CLEARED_TC2_32
#undef SWC_START_SEC_VAR_CLEARED_TC2
#undef SWC_START_SEC_VAR_CLEARED_TC2_UNSPECIFIED
#undef SWC_START_SEC_VAR_CLEARED_TC2_8
#undef SWC_START_SEC_VAR_CLEARED_TC2_16
#undef SWC_START_SEC_VAR_CLEARED_TC2_32
#undef BSW_START_SEC_VAR_CLEARED_TC2
#undef BSW_START_SEC_VAR_CLEARED_TC2_UNSPECIFIED
#undef BSW_START_SEC_VAR_CLEARED_TC2_8
#undef BSW_START_SEC_VAR_CLEARED_TC2_16
#undef BSW_START_SEC_VAR_CLEARED_TC2_32
#undef MCAL_START_SEC_VAR_CLEARED_TC2
#undef MCAL_START_SEC_VAR_CLEARED_TC2_UNSPECIFIED
#undef MCAL_START_SEC_VAR_CLEARED_TC2_8
#undef MCAL_START_SEC_VAR_CLEARED_TC2_16
#undef MCAL_START_SEC_VAR_CLEARED_TC2_32
#undef RTE_START_SEC_VAR_CLEARED_TC2
#undef RTE_START_SEC_VAR_CLEARED_TC2_UNSPECIFIED
#undef RTE_START_SEC_VAR_CLEARED_TC2_8
#undef RTE_START_SEC_VAR_CLEARED_TC2_16
#undef RTE_START_SEC_VAR_CLEARED_TC2_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".bss_tc2"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".bss_tc2" awB
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .bss_tc2
#endif

#elif defined(STOP_SEC_VAR_CLEARED_TC2) || \
    defined(STOP_SEC_VAR_CLEARED_TC2_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_CLEARED_TC2_8) || \
    defined(STOP_SEC_VAR_CLEARED_TC2_16) || \
    defined(STOP_SEC_VAR_CLEARED_TC2_32) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC2) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC2_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC2_8) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC2_16) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC2_32) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC2) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC2_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC2_8) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC2_16) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC2_32) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC2) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC2_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC2_8) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC2_16) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC2_32) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC2) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC2_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC2_8) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC2_16) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC2_32)
#undef STOP_SEC_VAR_CLEARED_TC2
#undef STOP_SEC_VAR_CLEARED_TC2_UNSPECIFIED
#undef STOP_SEC_VAR_CLEARED_TC2_8
#undef STOP_SEC_VAR_CLEARED_TC2_16
#undef STOP_SEC_VAR_CLEARED_TC2_32
#undef SWC_STOP_SEC_VAR_CLEARED_TC2
#undef SWC_STOP_SEC_VAR_CLEARED_TC2_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_CLEARED_TC2_8
#undef SWC_STOP_SEC_VAR_CLEARED_TC2_16
#undef SWC_STOP_SEC_VAR_CLEARED_TC2_32
#undef BSW_STOP_SEC_VAR_CLEARED_TC2
#undef BSW_STOP_SEC_VAR_CLEARED_TC2_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_CLEARED_TC2_8
#undef BSW_STOP_SEC_VAR_CLEARED_TC2_16
#undef BSW_STOP_SEC_VAR_CLEARED_TC2_32
#undef MCAL_STOP_SEC_VAR_CLEARED_TC2
#undef MCAL_STOP_SEC_VAR_CLEARED_TC2_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_CLEARED_TC2_8
#undef MCAL_STOP_SEC_VAR_CLEARED_TC2_16
#undef MCAL_STOP_SEC_VAR_CLEARED_TC2_32
#undef RTE_STOP_SEC_VAR_CLEARED_TC2
#undef RTE_STOP_SEC_VAR_CLEARED_TC2_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_CLEARED_TC2_8
#undef RTE_STOP_SEC_VAR_CLEARED_TC2_16
#undef RTE_STOP_SEC_VAR_CLEARED_TC2_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * TriCore CPU2 DSPR no-init section (.noinit_tc2)
 * ========================================================================= */
#elif defined(START_SEC_VAR_NO_INIT_TC2) || \
    defined(START_SEC_VAR_NO_INIT_TC2_UNSPECIFIED) || \
    defined(START_SEC_VAR_NO_INIT_TC2_8) || \
    defined(START_SEC_VAR_NO_INIT_TC2_16) || \
    defined(START_SEC_VAR_NO_INIT_TC2_32) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC2) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC2_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC2_8) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC2_16) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC2_32) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC2) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC2_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC2_8) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC2_16) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC2_32) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC2) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC2_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC2_8) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC2_16) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC2_32) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC2) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC2_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC2_8) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC2_16) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC2_32)
#undef START_SEC_VAR_NO_INIT_TC2
#undef START_SEC_VAR_NO_INIT_TC2_UNSPECIFIED
#undef START_SEC_VAR_NO_INIT_TC2_8
#undef START_SEC_VAR_NO_INIT_TC2_16
#undef START_SEC_VAR_NO_INIT_TC2_32
#undef SWC_START_SEC_VAR_NO_INIT_TC2
#undef SWC_START_SEC_VAR_NO_INIT_TC2_UNSPECIFIED
#undef SWC_START_SEC_VAR_NO_INIT_TC2_8
#undef SWC_START_SEC_VAR_NO_INIT_TC2_16
#undef SWC_START_SEC_VAR_NO_INIT_TC2_32
#undef BSW_START_SEC_VAR_NO_INIT_TC2
#undef BSW_START_SEC_VAR_NO_INIT_TC2_UNSPECIFIED
#undef BSW_START_SEC_VAR_NO_INIT_TC2_8
#undef BSW_START_SEC_VAR_NO_INIT_TC2_16
#undef BSW_START_SEC_VAR_NO_INIT_TC2_32
#undef MCAL_START_SEC_VAR_NO_INIT_TC2
#undef MCAL_START_SEC_VAR_NO_INIT_TC2_UNSPECIFIED
#undef MCAL_START_SEC_VAR_NO_INIT_TC2_8
#undef MCAL_START_SEC_VAR_NO_INIT_TC2_16
#undef MCAL_START_SEC_VAR_NO_INIT_TC2_32
#undef RTE_START_SEC_VAR_NO_INIT_TC2
#undef RTE_START_SEC_VAR_NO_INIT_TC2_UNSPECIFIED
#undef RTE_START_SEC_VAR_NO_INIT_TC2_8
#undef RTE_START_SEC_VAR_NO_INIT_TC2_16
#undef RTE_START_SEC_VAR_NO_INIT_TC2_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".noinit_tc2"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".noinit_tc2" awc
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .noinit_tc2
#endif

#elif defined(STOP_SEC_VAR_NO_INIT_TC2) || \
    defined(STOP_SEC_VAR_NO_INIT_TC2_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_NO_INIT_TC2_8) || \
    defined(STOP_SEC_VAR_NO_INIT_TC2_16) || \
    defined(STOP_SEC_VAR_NO_INIT_TC2_32) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC2) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC2_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC2_8) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC2_16) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC2_32) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC2) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC2_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC2_8) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC2_16) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC2_32) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC2) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC2_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC2_8) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC2_16) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC2_32) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC2) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC2_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC2_8) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC2_16) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC2_32)
#undef STOP_SEC_VAR_NO_INIT_TC2
#undef STOP_SEC_VAR_NO_INIT_TC2_UNSPECIFIED
#undef STOP_SEC_VAR_NO_INIT_TC2_8
#undef STOP_SEC_VAR_NO_INIT_TC2_16
#undef STOP_SEC_VAR_NO_INIT_TC2_32
#undef SWC_STOP_SEC_VAR_NO_INIT_TC2
#undef SWC_STOP_SEC_VAR_NO_INIT_TC2_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_NO_INIT_TC2_8
#undef SWC_STOP_SEC_VAR_NO_INIT_TC2_16
#undef SWC_STOP_SEC_VAR_NO_INIT_TC2_32
#undef BSW_STOP_SEC_VAR_NO_INIT_TC2
#undef BSW_STOP_SEC_VAR_NO_INIT_TC2_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_NO_INIT_TC2_8
#undef BSW_STOP_SEC_VAR_NO_INIT_TC2_16
#undef BSW_STOP_SEC_VAR_NO_INIT_TC2_32
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC2
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC2_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC2_8
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC2_16
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC2_32
#undef RTE_STOP_SEC_VAR_NO_INIT_TC2
#undef RTE_STOP_SEC_VAR_NO_INIT_TC2_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_NO_INIT_TC2_8
#undef RTE_STOP_SEC_VAR_NO_INIT_TC2_16
#undef RTE_STOP_SEC_VAR_NO_INIT_TC2_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * TriCore CPU3 PSPR code section (.pspr_code_tc3)
 * ========================================================================= */
#elif defined(START_SEC_CODE_TC3) || defined(SWC_START_SEC_CODE_TC3) || \
    defined(BSW_START_SEC_CODE_TC3) || defined(MCAL_START_SEC_CODE_TC3) || \
    defined(RTE_START_SEC_CODE_TC3)
#undef START_SEC_CODE_TC3
#undef SWC_START_SEC_CODE_TC3
#undef BSW_START_SEC_CODE_TC3
#undef MCAL_START_SEC_CODE_TC3
#undef RTE_START_SEC_CODE_TC3
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code ".pspr_code_tc3"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".pspr_code_tc3" ax
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text .pspr_code_tc3
#endif

#elif defined(STOP_SEC_CODE_TC3) || defined(SWC_STOP_SEC_CODE_TC3) || \
    defined(BSW_STOP_SEC_CODE_TC3) || defined(MCAL_STOP_SEC_CODE_TC3) || \
    defined(RTE_STOP_SEC_CODE_TC3)
#undef STOP_SEC_CODE_TC3
#undef SWC_STOP_SEC_CODE_TC3
#undef BSW_STOP_SEC_CODE_TC3
#undef MCAL_STOP_SEC_CODE_TC3
#undef RTE_STOP_SEC_CODE_TC3
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text default
#endif

/* =========================================================================
 * TriCore CPU3 DSPR initialized data section (.data_tc3)
 * ========================================================================= */
#elif defined(START_SEC_VAR_INIT_TC3) || \
    defined(START_SEC_VAR_INIT_TC3_UNSPECIFIED) || \
    defined(START_SEC_VAR_INIT_TC3_8) || \
    defined(START_SEC_VAR_INIT_TC3_16) || \
    defined(START_SEC_VAR_INIT_TC3_32) || \
    defined(SWC_START_SEC_VAR_INIT_TC3) || \
    defined(SWC_START_SEC_VAR_INIT_TC3_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_INIT_TC3_8) || \
    defined(SWC_START_SEC_VAR_INIT_TC3_16) || \
    defined(SWC_START_SEC_VAR_INIT_TC3_32) || \
    defined(BSW_START_SEC_VAR_INIT_TC3) || \
    defined(BSW_START_SEC_VAR_INIT_TC3_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_INIT_TC3_8) || \
    defined(BSW_START_SEC_VAR_INIT_TC3_16) || \
    defined(BSW_START_SEC_VAR_INIT_TC3_32) || \
    defined(MCAL_START_SEC_VAR_INIT_TC3) || \
    defined(MCAL_START_SEC_VAR_INIT_TC3_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_INIT_TC3_8) || \
    defined(MCAL_START_SEC_VAR_INIT_TC3_16) || \
    defined(MCAL_START_SEC_VAR_INIT_TC3_32) || \
    defined(RTE_START_SEC_VAR_INIT_TC3) || \
    defined(RTE_START_SEC_VAR_INIT_TC3_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_INIT_TC3_8) || \
    defined(RTE_START_SEC_VAR_INIT_TC3_16) || \
    defined(RTE_START_SEC_VAR_INIT_TC3_32)
#undef START_SEC_VAR_INIT_TC3
#undef START_SEC_VAR_INIT_TC3_UNSPECIFIED
#undef START_SEC_VAR_INIT_TC3_8
#undef START_SEC_VAR_INIT_TC3_16
#undef START_SEC_VAR_INIT_TC3_32
#undef SWC_START_SEC_VAR_INIT_TC3
#undef SWC_START_SEC_VAR_INIT_TC3_UNSPECIFIED
#undef SWC_START_SEC_VAR_INIT_TC3_8
#undef SWC_START_SEC_VAR_INIT_TC3_16
#undef SWC_START_SEC_VAR_INIT_TC3_32
#undef BSW_START_SEC_VAR_INIT_TC3
#undef BSW_START_SEC_VAR_INIT_TC3_UNSPECIFIED
#undef BSW_START_SEC_VAR_INIT_TC3_8
#undef BSW_START_SEC_VAR_INIT_TC3_16
#undef BSW_START_SEC_VAR_INIT_TC3_32
#undef MCAL_START_SEC_VAR_INIT_TC3
#undef MCAL_START_SEC_VAR_INIT_TC3_UNSPECIFIED
#undef MCAL_START_SEC_VAR_INIT_TC3_8
#undef MCAL_START_SEC_VAR_INIT_TC3_16
#undef MCAL_START_SEC_VAR_INIT_TC3_32
#undef RTE_START_SEC_VAR_INIT_TC3
#undef RTE_START_SEC_VAR_INIT_TC3_UNSPECIFIED
#undef RTE_START_SEC_VAR_INIT_TC3_8
#undef RTE_START_SEC_VAR_INIT_TC3_16
#undef RTE_START_SEC_VAR_INIT_TC3_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section fardata ".data_tc3"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".data_tc3" aw
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section data .data_tc3
#endif

#elif defined(STOP_SEC_VAR_INIT_TC3) || \
    defined(STOP_SEC_VAR_INIT_TC3_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_INIT_TC3_8) || defined(STOP_SEC_VAR_INIT_TC3_16) || \
    defined(STOP_SEC_VAR_INIT_TC3_32) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC3) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC3_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC3_8) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC3_16) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC3_32) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC3) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC3_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC3_8) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC3_16) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC3_32) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC3) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC3_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC3_8) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC3_16) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC3_32) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC3) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC3_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC3_8) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC3_16) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC3_32)
#undef STOP_SEC_VAR_INIT_TC3
#undef STOP_SEC_VAR_INIT_TC3_UNSPECIFIED
#undef STOP_SEC_VAR_INIT_TC3_8
#undef STOP_SEC_VAR_INIT_TC3_16
#undef STOP_SEC_VAR_INIT_TC3_32
#undef SWC_STOP_SEC_VAR_INIT_TC3
#undef SWC_STOP_SEC_VAR_INIT_TC3_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_INIT_TC3_8
#undef SWC_STOP_SEC_VAR_INIT_TC3_16
#undef SWC_STOP_SEC_VAR_INIT_TC3_32
#undef BSW_STOP_SEC_VAR_INIT_TC3
#undef BSW_STOP_SEC_VAR_INIT_TC3_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_INIT_TC3_8
#undef BSW_STOP_SEC_VAR_INIT_TC3_16
#undef BSW_STOP_SEC_VAR_INIT_TC3_32
#undef MCAL_STOP_SEC_VAR_INIT_TC3
#undef MCAL_STOP_SEC_VAR_INIT_TC3_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_INIT_TC3_8
#undef MCAL_STOP_SEC_VAR_INIT_TC3_16
#undef MCAL_STOP_SEC_VAR_INIT_TC3_32
#undef RTE_STOP_SEC_VAR_INIT_TC3
#undef RTE_STOP_SEC_VAR_INIT_TC3_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_INIT_TC3_8
#undef RTE_STOP_SEC_VAR_INIT_TC3_16
#undef RTE_STOP_SEC_VAR_INIT_TC3_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * TriCore CPU3 DSPR cleared BSS section (.bss_tc3)
 * ========================================================================= */
#elif defined(START_SEC_VAR_CLEARED_TC3) || \
    defined(START_SEC_VAR_CLEARED_TC3_UNSPECIFIED) || \
    defined(START_SEC_VAR_CLEARED_TC3_8) || \
    defined(START_SEC_VAR_CLEARED_TC3_16) || \
    defined(START_SEC_VAR_CLEARED_TC3_32) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC3) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC3_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC3_8) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC3_16) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC3_32) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC3) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC3_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC3_8) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC3_16) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC3_32) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC3) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC3_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC3_8) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC3_16) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC3_32) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC3) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC3_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC3_8) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC3_16) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC3_32)
#undef START_SEC_VAR_CLEARED_TC3
#undef START_SEC_VAR_CLEARED_TC3_UNSPECIFIED
#undef START_SEC_VAR_CLEARED_TC3_8
#undef START_SEC_VAR_CLEARED_TC3_16
#undef START_SEC_VAR_CLEARED_TC3_32
#undef SWC_START_SEC_VAR_CLEARED_TC3
#undef SWC_START_SEC_VAR_CLEARED_TC3_UNSPECIFIED
#undef SWC_START_SEC_VAR_CLEARED_TC3_8
#undef SWC_START_SEC_VAR_CLEARED_TC3_16
#undef SWC_START_SEC_VAR_CLEARED_TC3_32
#undef BSW_START_SEC_VAR_CLEARED_TC3
#undef BSW_START_SEC_VAR_CLEARED_TC3_UNSPECIFIED
#undef BSW_START_SEC_VAR_CLEARED_TC3_8
#undef BSW_START_SEC_VAR_CLEARED_TC3_16
#undef BSW_START_SEC_VAR_CLEARED_TC3_32
#undef MCAL_START_SEC_VAR_CLEARED_TC3
#undef MCAL_START_SEC_VAR_CLEARED_TC3_UNSPECIFIED
#undef MCAL_START_SEC_VAR_CLEARED_TC3_8
#undef MCAL_START_SEC_VAR_CLEARED_TC3_16
#undef MCAL_START_SEC_VAR_CLEARED_TC3_32
#undef RTE_START_SEC_VAR_CLEARED_TC3
#undef RTE_START_SEC_VAR_CLEARED_TC3_UNSPECIFIED
#undef RTE_START_SEC_VAR_CLEARED_TC3_8
#undef RTE_START_SEC_VAR_CLEARED_TC3_16
#undef RTE_START_SEC_VAR_CLEARED_TC3_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".bss_tc3"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".bss_tc3" awB
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .bss_tc3
#endif

#elif defined(STOP_SEC_VAR_CLEARED_TC3) || \
    defined(STOP_SEC_VAR_CLEARED_TC3_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_CLEARED_TC3_8) || \
    defined(STOP_SEC_VAR_CLEARED_TC3_16) || \
    defined(STOP_SEC_VAR_CLEARED_TC3_32) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC3) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC3_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC3_8) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC3_16) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC3_32) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC3) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC3_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC3_8) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC3_16) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC3_32) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC3) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC3_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC3_8) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC3_16) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC3_32) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC3) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC3_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC3_8) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC3_16) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC3_32)
#undef STOP_SEC_VAR_CLEARED_TC3
#undef STOP_SEC_VAR_CLEARED_TC3_UNSPECIFIED
#undef STOP_SEC_VAR_CLEARED_TC3_8
#undef STOP_SEC_VAR_CLEARED_TC3_16
#undef STOP_SEC_VAR_CLEARED_TC3_32
#undef SWC_STOP_SEC_VAR_CLEARED_TC3
#undef SWC_STOP_SEC_VAR_CLEARED_TC3_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_CLEARED_TC3_8
#undef SWC_STOP_SEC_VAR_CLEARED_TC3_16
#undef SWC_STOP_SEC_VAR_CLEARED_TC3_32
#undef BSW_STOP_SEC_VAR_CLEARED_TC3
#undef BSW_STOP_SEC_VAR_CLEARED_TC3_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_CLEARED_TC3_8
#undef BSW_STOP_SEC_VAR_CLEARED_TC3_16
#undef BSW_STOP_SEC_VAR_CLEARED_TC3_32
#undef MCAL_STOP_SEC_VAR_CLEARED_TC3
#undef MCAL_STOP_SEC_VAR_CLEARED_TC3_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_CLEARED_TC3_8
#undef MCAL_STOP_SEC_VAR_CLEARED_TC3_16
#undef MCAL_STOP_SEC_VAR_CLEARED_TC3_32
#undef RTE_STOP_SEC_VAR_CLEARED_TC3
#undef RTE_STOP_SEC_VAR_CLEARED_TC3_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_CLEARED_TC3_8
#undef RTE_STOP_SEC_VAR_CLEARED_TC3_16
#undef RTE_STOP_SEC_VAR_CLEARED_TC3_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * TriCore CPU3 DSPR no-init section (.noinit_tc3)
 * ========================================================================= */
#elif defined(START_SEC_VAR_NO_INIT_TC3) || \
    defined(START_SEC_VAR_NO_INIT_TC3_UNSPECIFIED) || \
    defined(START_SEC_VAR_NO_INIT_TC3_8) || \
    defined(START_SEC_VAR_NO_INIT_TC3_16) || \
    defined(START_SEC_VAR_NO_INIT_TC3_32) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC3) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC3_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC3_8) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC3_16) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC3_32) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC3) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC3_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC3_8) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC3_16) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC3_32) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC3) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC3_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC3_8) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC3_16) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC3_32) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC3) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC3_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC3_8) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC3_16) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC3_32)
#undef START_SEC_VAR_NO_INIT_TC3
#undef START_SEC_VAR_NO_INIT_TC3_UNSPECIFIED
#undef START_SEC_VAR_NO_INIT_TC3_8
#undef START_SEC_VAR_NO_INIT_TC3_16
#undef START_SEC_VAR_NO_INIT_TC3_32
#undef SWC_START_SEC_VAR_NO_INIT_TC3
#undef SWC_START_SEC_VAR_NO_INIT_TC3_UNSPECIFIED
#undef SWC_START_SEC_VAR_NO_INIT_TC3_8
#undef SWC_START_SEC_VAR_NO_INIT_TC3_16
#undef SWC_START_SEC_VAR_NO_INIT_TC3_32
#undef BSW_START_SEC_VAR_NO_INIT_TC3
#undef BSW_START_SEC_VAR_NO_INIT_TC3_UNSPECIFIED
#undef BSW_START_SEC_VAR_NO_INIT_TC3_8
#undef BSW_START_SEC_VAR_NO_INIT_TC3_16
#undef BSW_START_SEC_VAR_NO_INIT_TC3_32
#undef MCAL_START_SEC_VAR_NO_INIT_TC3
#undef MCAL_START_SEC_VAR_NO_INIT_TC3_UNSPECIFIED
#undef MCAL_START_SEC_VAR_NO_INIT_TC3_8
#undef MCAL_START_SEC_VAR_NO_INIT_TC3_16
#undef MCAL_START_SEC_VAR_NO_INIT_TC3_32
#undef RTE_START_SEC_VAR_NO_INIT_TC3
#undef RTE_START_SEC_VAR_NO_INIT_TC3_UNSPECIFIED
#undef RTE_START_SEC_VAR_NO_INIT_TC3_8
#undef RTE_START_SEC_VAR_NO_INIT_TC3_16
#undef RTE_START_SEC_VAR_NO_INIT_TC3_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".noinit_tc3"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".noinit_tc3" awc
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .noinit_tc3
#endif

#elif defined(STOP_SEC_VAR_NO_INIT_TC3) || \
    defined(STOP_SEC_VAR_NO_INIT_TC3_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_NO_INIT_TC3_8) || \
    defined(STOP_SEC_VAR_NO_INIT_TC3_16) || \
    defined(STOP_SEC_VAR_NO_INIT_TC3_32) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC3) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC3_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC3_8) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC3_16) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC3_32) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC3) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC3_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC3_8) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC3_16) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC3_32) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC3) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC3_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC3_8) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC3_16) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC3_32) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC3) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC3_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC3_8) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC3_16) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC3_32)
#undef STOP_SEC_VAR_NO_INIT_TC3
#undef STOP_SEC_VAR_NO_INIT_TC3_UNSPECIFIED
#undef STOP_SEC_VAR_NO_INIT_TC3_8
#undef STOP_SEC_VAR_NO_INIT_TC3_16
#undef STOP_SEC_VAR_NO_INIT_TC3_32
#undef SWC_STOP_SEC_VAR_NO_INIT_TC3
#undef SWC_STOP_SEC_VAR_NO_INIT_TC3_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_NO_INIT_TC3_8
#undef SWC_STOP_SEC_VAR_NO_INIT_TC3_16
#undef SWC_STOP_SEC_VAR_NO_INIT_TC3_32
#undef BSW_STOP_SEC_VAR_NO_INIT_TC3
#undef BSW_STOP_SEC_VAR_NO_INIT_TC3_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_NO_INIT_TC3_8
#undef BSW_STOP_SEC_VAR_NO_INIT_TC3_16
#undef BSW_STOP_SEC_VAR_NO_INIT_TC3_32
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC3
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC3_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC3_8
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC3_16
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC3_32
#undef RTE_STOP_SEC_VAR_NO_INIT_TC3
#undef RTE_STOP_SEC_VAR_NO_INIT_TC3_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_NO_INIT_TC3_8
#undef RTE_STOP_SEC_VAR_NO_INIT_TC3_16
#undef RTE_STOP_SEC_VAR_NO_INIT_TC3_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * TriCore CPU4 PSPR code section (.pspr_code_tc4)
 * ========================================================================= */
#elif defined(START_SEC_CODE_TC4) || defined(SWC_START_SEC_CODE_TC4) || \
    defined(BSW_START_SEC_CODE_TC4) || defined(MCAL_START_SEC_CODE_TC4) || \
    defined(RTE_START_SEC_CODE_TC4)
#undef START_SEC_CODE_TC4
#undef SWC_START_SEC_CODE_TC4
#undef BSW_START_SEC_CODE_TC4
#undef MCAL_START_SEC_CODE_TC4
#undef RTE_START_SEC_CODE_TC4
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code ".pspr_code_tc4"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".pspr_code_tc4" ax
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text .pspr_code_tc4
#endif

#elif defined(STOP_SEC_CODE_TC4) || defined(SWC_STOP_SEC_CODE_TC4) || \
    defined(BSW_STOP_SEC_CODE_TC4) || defined(MCAL_STOP_SEC_CODE_TC4) || \
    defined(RTE_STOP_SEC_CODE_TC4)
#undef STOP_SEC_CODE_TC4
#undef SWC_STOP_SEC_CODE_TC4
#undef BSW_STOP_SEC_CODE_TC4
#undef MCAL_STOP_SEC_CODE_TC4
#undef RTE_STOP_SEC_CODE_TC4
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text default
#endif

/* =========================================================================
 * TriCore CPU4 DSPR initialized data section (.data_tc4)
 * ========================================================================= */
#elif defined(START_SEC_VAR_INIT_TC4) || \
    defined(START_SEC_VAR_INIT_TC4_UNSPECIFIED) || \
    defined(START_SEC_VAR_INIT_TC4_8) || \
    defined(START_SEC_VAR_INIT_TC4_16) || \
    defined(START_SEC_VAR_INIT_TC4_32) || \
    defined(SWC_START_SEC_VAR_INIT_TC4) || \
    defined(SWC_START_SEC_VAR_INIT_TC4_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_INIT_TC4_8) || \
    defined(SWC_START_SEC_VAR_INIT_TC4_16) || \
    defined(SWC_START_SEC_VAR_INIT_TC4_32) || \
    defined(BSW_START_SEC_VAR_INIT_TC4) || \
    defined(BSW_START_SEC_VAR_INIT_TC4_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_INIT_TC4_8) || \
    defined(BSW_START_SEC_VAR_INIT_TC4_16) || \
    defined(BSW_START_SEC_VAR_INIT_TC4_32) || \
    defined(MCAL_START_SEC_VAR_INIT_TC4) || \
    defined(MCAL_START_SEC_VAR_INIT_TC4_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_INIT_TC4_8) || \
    defined(MCAL_START_SEC_VAR_INIT_TC4_16) || \
    defined(MCAL_START_SEC_VAR_INIT_TC4_32) || \
    defined(RTE_START_SEC_VAR_INIT_TC4) || \
    defined(RTE_START_SEC_VAR_INIT_TC4_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_INIT_TC4_8) || \
    defined(RTE_START_SEC_VAR_INIT_TC4_16) || \
    defined(RTE_START_SEC_VAR_INIT_TC4_32)
#undef START_SEC_VAR_INIT_TC4
#undef START_SEC_VAR_INIT_TC4_UNSPECIFIED
#undef START_SEC_VAR_INIT_TC4_8
#undef START_SEC_VAR_INIT_TC4_16
#undef START_SEC_VAR_INIT_TC4_32
#undef SWC_START_SEC_VAR_INIT_TC4
#undef SWC_START_SEC_VAR_INIT_TC4_UNSPECIFIED
#undef SWC_START_SEC_VAR_INIT_TC4_8
#undef SWC_START_SEC_VAR_INIT_TC4_16
#undef SWC_START_SEC_VAR_INIT_TC4_32
#undef BSW_START_SEC_VAR_INIT_TC4
#undef BSW_START_SEC_VAR_INIT_TC4_UNSPECIFIED
#undef BSW_START_SEC_VAR_INIT_TC4_8
#undef BSW_START_SEC_VAR_INIT_TC4_16
#undef BSW_START_SEC_VAR_INIT_TC4_32
#undef MCAL_START_SEC_VAR_INIT_TC4
#undef MCAL_START_SEC_VAR_INIT_TC4_UNSPECIFIED
#undef MCAL_START_SEC_VAR_INIT_TC4_8
#undef MCAL_START_SEC_VAR_INIT_TC4_16
#undef MCAL_START_SEC_VAR_INIT_TC4_32
#undef RTE_START_SEC_VAR_INIT_TC4
#undef RTE_START_SEC_VAR_INIT_TC4_UNSPECIFIED
#undef RTE_START_SEC_VAR_INIT_TC4_8
#undef RTE_START_SEC_VAR_INIT_TC4_16
#undef RTE_START_SEC_VAR_INIT_TC4_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section fardata ".data_tc4"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".data_tc4" aw
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section data .data_tc4
#endif

#elif defined(STOP_SEC_VAR_INIT_TC4) || \
    defined(STOP_SEC_VAR_INIT_TC4_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_INIT_TC4_8) || defined(STOP_SEC_VAR_INIT_TC4_16) || \
    defined(STOP_SEC_VAR_INIT_TC4_32) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC4) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC4_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC4_8) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC4_16) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC4_32) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC4) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC4_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC4_8) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC4_16) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC4_32) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC4) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC4_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC4_8) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC4_16) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC4_32) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC4) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC4_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC4_8) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC4_16) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC4_32)
#undef STOP_SEC_VAR_INIT_TC4
#undef STOP_SEC_VAR_INIT_TC4_UNSPECIFIED
#undef STOP_SEC_VAR_INIT_TC4_8
#undef STOP_SEC_VAR_INIT_TC4_16
#undef STOP_SEC_VAR_INIT_TC4_32
#undef SWC_STOP_SEC_VAR_INIT_TC4
#undef SWC_STOP_SEC_VAR_INIT_TC4_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_INIT_TC4_8
#undef SWC_STOP_SEC_VAR_INIT_TC4_16
#undef SWC_STOP_SEC_VAR_INIT_TC4_32
#undef BSW_STOP_SEC_VAR_INIT_TC4
#undef BSW_STOP_SEC_VAR_INIT_TC4_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_INIT_TC4_8
#undef BSW_STOP_SEC_VAR_INIT_TC4_16
#undef BSW_STOP_SEC_VAR_INIT_TC4_32
#undef MCAL_STOP_SEC_VAR_INIT_TC4
#undef MCAL_STOP_SEC_VAR_INIT_TC4_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_INIT_TC4_8
#undef MCAL_STOP_SEC_VAR_INIT_TC4_16
#undef MCAL_STOP_SEC_VAR_INIT_TC4_32
#undef RTE_STOP_SEC_VAR_INIT_TC4
#undef RTE_STOP_SEC_VAR_INIT_TC4_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_INIT_TC4_8
#undef RTE_STOP_SEC_VAR_INIT_TC4_16
#undef RTE_STOP_SEC_VAR_INIT_TC4_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * TriCore CPU4 DSPR cleared BSS section (.bss_tc4)
 * ========================================================================= */
#elif defined(START_SEC_VAR_CLEARED_TC4) || \
    defined(START_SEC_VAR_CLEARED_TC4_UNSPECIFIED) || \
    defined(START_SEC_VAR_CLEARED_TC4_8) || \
    defined(START_SEC_VAR_CLEARED_TC4_16) || \
    defined(START_SEC_VAR_CLEARED_TC4_32) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC4) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC4_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC4_8) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC4_16) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC4_32) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC4) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC4_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC4_8) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC4_16) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC4_32) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC4) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC4_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC4_8) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC4_16) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC4_32) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC4) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC4_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC4_8) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC4_16) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC4_32)
#undef START_SEC_VAR_CLEARED_TC4
#undef START_SEC_VAR_CLEARED_TC4_UNSPECIFIED
#undef START_SEC_VAR_CLEARED_TC4_8
#undef START_SEC_VAR_CLEARED_TC4_16
#undef START_SEC_VAR_CLEARED_TC4_32
#undef SWC_START_SEC_VAR_CLEARED_TC4
#undef SWC_START_SEC_VAR_CLEARED_TC4_UNSPECIFIED
#undef SWC_START_SEC_VAR_CLEARED_TC4_8
#undef SWC_START_SEC_VAR_CLEARED_TC4_16
#undef SWC_START_SEC_VAR_CLEARED_TC4_32
#undef BSW_START_SEC_VAR_CLEARED_TC4
#undef BSW_START_SEC_VAR_CLEARED_TC4_UNSPECIFIED
#undef BSW_START_SEC_VAR_CLEARED_TC4_8
#undef BSW_START_SEC_VAR_CLEARED_TC4_16
#undef BSW_START_SEC_VAR_CLEARED_TC4_32
#undef MCAL_START_SEC_VAR_CLEARED_TC4
#undef MCAL_START_SEC_VAR_CLEARED_TC4_UNSPECIFIED
#undef MCAL_START_SEC_VAR_CLEARED_TC4_8
#undef MCAL_START_SEC_VAR_CLEARED_TC4_16
#undef MCAL_START_SEC_VAR_CLEARED_TC4_32
#undef RTE_START_SEC_VAR_CLEARED_TC4
#undef RTE_START_SEC_VAR_CLEARED_TC4_UNSPECIFIED
#undef RTE_START_SEC_VAR_CLEARED_TC4_8
#undef RTE_START_SEC_VAR_CLEARED_TC4_16
#undef RTE_START_SEC_VAR_CLEARED_TC4_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".bss_tc4"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".bss_tc4" awB
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .bss_tc4
#endif

#elif defined(STOP_SEC_VAR_CLEARED_TC4) || \
    defined(STOP_SEC_VAR_CLEARED_TC4_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_CLEARED_TC4_8) || \
    defined(STOP_SEC_VAR_CLEARED_TC4_16) || \
    defined(STOP_SEC_VAR_CLEARED_TC4_32) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC4) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC4_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC4_8) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC4_16) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC4_32) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC4) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC4_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC4_8) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC4_16) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC4_32) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC4) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC4_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC4_8) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC4_16) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC4_32) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC4) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC4_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC4_8) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC4_16) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC4_32)
#undef STOP_SEC_VAR_CLEARED_TC4
#undef STOP_SEC_VAR_CLEARED_TC4_UNSPECIFIED
#undef STOP_SEC_VAR_CLEARED_TC4_8
#undef STOP_SEC_VAR_CLEARED_TC4_16
#undef STOP_SEC_VAR_CLEARED_TC4_32
#undef SWC_STOP_SEC_VAR_CLEARED_TC4
#undef SWC_STOP_SEC_VAR_CLEARED_TC4_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_CLEARED_TC4_8
#undef SWC_STOP_SEC_VAR_CLEARED_TC4_16
#undef SWC_STOP_SEC_VAR_CLEARED_TC4_32
#undef BSW_STOP_SEC_VAR_CLEARED_TC4
#undef BSW_STOP_SEC_VAR_CLEARED_TC4_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_CLEARED_TC4_8
#undef BSW_STOP_SEC_VAR_CLEARED_TC4_16
#undef BSW_STOP_SEC_VAR_CLEARED_TC4_32
#undef MCAL_STOP_SEC_VAR_CLEARED_TC4
#undef MCAL_STOP_SEC_VAR_CLEARED_TC4_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_CLEARED_TC4_8
#undef MCAL_STOP_SEC_VAR_CLEARED_TC4_16
#undef MCAL_STOP_SEC_VAR_CLEARED_TC4_32
#undef RTE_STOP_SEC_VAR_CLEARED_TC4
#undef RTE_STOP_SEC_VAR_CLEARED_TC4_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_CLEARED_TC4_8
#undef RTE_STOP_SEC_VAR_CLEARED_TC4_16
#undef RTE_STOP_SEC_VAR_CLEARED_TC4_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * TriCore CPU4 DSPR no-init section (.noinit_tc4)
 * ========================================================================= */
#elif defined(START_SEC_VAR_NO_INIT_TC4) || \
    defined(START_SEC_VAR_NO_INIT_TC4_UNSPECIFIED) || \
    defined(START_SEC_VAR_NO_INIT_TC4_8) || \
    defined(START_SEC_VAR_NO_INIT_TC4_16) || \
    defined(START_SEC_VAR_NO_INIT_TC4_32) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC4) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC4_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC4_8) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC4_16) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC4_32) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC4) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC4_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC4_8) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC4_16) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC4_32) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC4) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC4_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC4_8) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC4_16) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC4_32) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC4) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC4_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC4_8) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC4_16) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC4_32)
#undef START_SEC_VAR_NO_INIT_TC4
#undef START_SEC_VAR_NO_INIT_TC4_UNSPECIFIED
#undef START_SEC_VAR_NO_INIT_TC4_8
#undef START_SEC_VAR_NO_INIT_TC4_16
#undef START_SEC_VAR_NO_INIT_TC4_32
#undef SWC_START_SEC_VAR_NO_INIT_TC4
#undef SWC_START_SEC_VAR_NO_INIT_TC4_UNSPECIFIED
#undef SWC_START_SEC_VAR_NO_INIT_TC4_8
#undef SWC_START_SEC_VAR_NO_INIT_TC4_16
#undef SWC_START_SEC_VAR_NO_INIT_TC4_32
#undef BSW_START_SEC_VAR_NO_INIT_TC4
#undef BSW_START_SEC_VAR_NO_INIT_TC4_UNSPECIFIED
#undef BSW_START_SEC_VAR_NO_INIT_TC4_8
#undef BSW_START_SEC_VAR_NO_INIT_TC4_16
#undef BSW_START_SEC_VAR_NO_INIT_TC4_32
#undef MCAL_START_SEC_VAR_NO_INIT_TC4
#undef MCAL_START_SEC_VAR_NO_INIT_TC4_UNSPECIFIED
#undef MCAL_START_SEC_VAR_NO_INIT_TC4_8
#undef MCAL_START_SEC_VAR_NO_INIT_TC4_16
#undef MCAL_START_SEC_VAR_NO_INIT_TC4_32
#undef RTE_START_SEC_VAR_NO_INIT_TC4
#undef RTE_START_SEC_VAR_NO_INIT_TC4_UNSPECIFIED
#undef RTE_START_SEC_VAR_NO_INIT_TC4_8
#undef RTE_START_SEC_VAR_NO_INIT_TC4_16
#undef RTE_START_SEC_VAR_NO_INIT_TC4_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".noinit_tc4"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".noinit_tc4" awc
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .noinit_tc4
#endif

#elif defined(STOP_SEC_VAR_NO_INIT_TC4) || \
    defined(STOP_SEC_VAR_NO_INIT_TC4_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_NO_INIT_TC4_8) || \
    defined(STOP_SEC_VAR_NO_INIT_TC4_16) || \
    defined(STOP_SEC_VAR_NO_INIT_TC4_32) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC4) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC4_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC4_8) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC4_16) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC4_32) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC4) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC4_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC4_8) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC4_16) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC4_32) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC4) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC4_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC4_8) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC4_16) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC4_32) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC4) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC4_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC4_8) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC4_16) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC4_32)
#undef STOP_SEC_VAR_NO_INIT_TC4
#undef STOP_SEC_VAR_NO_INIT_TC4_UNSPECIFIED
#undef STOP_SEC_VAR_NO_INIT_TC4_8
#undef STOP_SEC_VAR_NO_INIT_TC4_16
#undef STOP_SEC_VAR_NO_INIT_TC4_32
#undef SWC_STOP_SEC_VAR_NO_INIT_TC4
#undef SWC_STOP_SEC_VAR_NO_INIT_TC4_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_NO_INIT_TC4_8
#undef SWC_STOP_SEC_VAR_NO_INIT_TC4_16
#undef SWC_STOP_SEC_VAR_NO_INIT_TC4_32
#undef BSW_STOP_SEC_VAR_NO_INIT_TC4
#undef BSW_STOP_SEC_VAR_NO_INIT_TC4_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_NO_INIT_TC4_8
#undef BSW_STOP_SEC_VAR_NO_INIT_TC4_16
#undef BSW_STOP_SEC_VAR_NO_INIT_TC4_32
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC4
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC4_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC4_8
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC4_16
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC4_32
#undef RTE_STOP_SEC_VAR_NO_INIT_TC4
#undef RTE_STOP_SEC_VAR_NO_INIT_TC4_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_NO_INIT_TC4_8
#undef RTE_STOP_SEC_VAR_NO_INIT_TC4_16
#undef RTE_STOP_SEC_VAR_NO_INIT_TC4_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * TriCore CPU5 PSPR code section (.pspr_code_tc5)
 * ========================================================================= */
#elif defined(START_SEC_CODE_TC5) || defined(SWC_START_SEC_CODE_TC5) || \
    defined(BSW_START_SEC_CODE_TC5) || defined(MCAL_START_SEC_CODE_TC5) || \
    defined(RTE_START_SEC_CODE_TC5)
#undef START_SEC_CODE_TC5
#undef SWC_START_SEC_CODE_TC5
#undef BSW_START_SEC_CODE_TC5
#undef MCAL_START_SEC_CODE_TC5
#undef RTE_START_SEC_CODE_TC5
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code ".pspr_code_tc5"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".pspr_code_tc5" ax
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text .pspr_code_tc5
#endif

#elif defined(STOP_SEC_CODE_TC5) || defined(SWC_STOP_SEC_CODE_TC5) || \
    defined(BSW_STOP_SEC_CODE_TC5) || defined(MCAL_STOP_SEC_CODE_TC5) || \
    defined(RTE_STOP_SEC_CODE_TC5)
#undef STOP_SEC_CODE_TC5
#undef SWC_STOP_SEC_CODE_TC5
#undef BSW_STOP_SEC_CODE_TC5
#undef MCAL_STOP_SEC_CODE_TC5
#undef RTE_STOP_SEC_CODE_TC5
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text default
#endif

/* =========================================================================
 * TriCore CPU5 DSPR initialized data section (.data_tc5)
 * ========================================================================= */
#elif defined(START_SEC_VAR_INIT_TC5) || \
    defined(START_SEC_VAR_INIT_TC5_UNSPECIFIED) || \
    defined(START_SEC_VAR_INIT_TC5_8) || \
    defined(START_SEC_VAR_INIT_TC5_16) || \
    defined(START_SEC_VAR_INIT_TC5_32) || \
    defined(SWC_START_SEC_VAR_INIT_TC5) || \
    defined(SWC_START_SEC_VAR_INIT_TC5_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_INIT_TC5_8) || \
    defined(SWC_START_SEC_VAR_INIT_TC5_16) || \
    defined(SWC_START_SEC_VAR_INIT_TC5_32) || \
    defined(BSW_START_SEC_VAR_INIT_TC5) || \
    defined(BSW_START_SEC_VAR_INIT_TC5_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_INIT_TC5_8) || \
    defined(BSW_START_SEC_VAR_INIT_TC5_16) || \
    defined(BSW_START_SEC_VAR_INIT_TC5_32) || \
    defined(MCAL_START_SEC_VAR_INIT_TC5) || \
    defined(MCAL_START_SEC_VAR_INIT_TC5_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_INIT_TC5_8) || \
    defined(MCAL_START_SEC_VAR_INIT_TC5_16) || \
    defined(MCAL_START_SEC_VAR_INIT_TC5_32) || \
    defined(RTE_START_SEC_VAR_INIT_TC5) || \
    defined(RTE_START_SEC_VAR_INIT_TC5_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_INIT_TC5_8) || \
    defined(RTE_START_SEC_VAR_INIT_TC5_16) || \
    defined(RTE_START_SEC_VAR_INIT_TC5_32)
#undef START_SEC_VAR_INIT_TC5
#undef START_SEC_VAR_INIT_TC5_UNSPECIFIED
#undef START_SEC_VAR_INIT_TC5_8
#undef START_SEC_VAR_INIT_TC5_16
#undef START_SEC_VAR_INIT_TC5_32
#undef SWC_START_SEC_VAR_INIT_TC5
#undef SWC_START_SEC_VAR_INIT_TC5_UNSPECIFIED
#undef SWC_START_SEC_VAR_INIT_TC5_8
#undef SWC_START_SEC_VAR_INIT_TC5_16
#undef SWC_START_SEC_VAR_INIT_TC5_32
#undef BSW_START_SEC_VAR_INIT_TC5
#undef BSW_START_SEC_VAR_INIT_TC5_UNSPECIFIED
#undef BSW_START_SEC_VAR_INIT_TC5_8
#undef BSW_START_SEC_VAR_INIT_TC5_16
#undef BSW_START_SEC_VAR_INIT_TC5_32
#undef MCAL_START_SEC_VAR_INIT_TC5
#undef MCAL_START_SEC_VAR_INIT_TC5_UNSPECIFIED
#undef MCAL_START_SEC_VAR_INIT_TC5_8
#undef MCAL_START_SEC_VAR_INIT_TC5_16
#undef MCAL_START_SEC_VAR_INIT_TC5_32
#undef RTE_START_SEC_VAR_INIT_TC5
#undef RTE_START_SEC_VAR_INIT_TC5_UNSPECIFIED
#undef RTE_START_SEC_VAR_INIT_TC5_8
#undef RTE_START_SEC_VAR_INIT_TC5_16
#undef RTE_START_SEC_VAR_INIT_TC5_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section fardata ".data_tc5"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".data_tc5" aw
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section data .data_tc5
#endif

#elif defined(STOP_SEC_VAR_INIT_TC5) || \
    defined(STOP_SEC_VAR_INIT_TC5_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_INIT_TC5_8) || defined(STOP_SEC_VAR_INIT_TC5_16) || \
    defined(STOP_SEC_VAR_INIT_TC5_32) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC5) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC5_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC5_8) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC5_16) || \
    defined(SWC_STOP_SEC_VAR_INIT_TC5_32) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC5) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC5_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC5_8) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC5_16) || \
    defined(BSW_STOP_SEC_VAR_INIT_TC5_32) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC5) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC5_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC5_8) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC5_16) || \
    defined(MCAL_STOP_SEC_VAR_INIT_TC5_32) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC5) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC5_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC5_8) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC5_16) || \
    defined(RTE_STOP_SEC_VAR_INIT_TC5_32)
#undef STOP_SEC_VAR_INIT_TC5
#undef STOP_SEC_VAR_INIT_TC5_UNSPECIFIED
#undef STOP_SEC_VAR_INIT_TC5_8
#undef STOP_SEC_VAR_INIT_TC5_16
#undef STOP_SEC_VAR_INIT_TC5_32
#undef SWC_STOP_SEC_VAR_INIT_TC5
#undef SWC_STOP_SEC_VAR_INIT_TC5_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_INIT_TC5_8
#undef SWC_STOP_SEC_VAR_INIT_TC5_16
#undef SWC_STOP_SEC_VAR_INIT_TC5_32
#undef BSW_STOP_SEC_VAR_INIT_TC5
#undef BSW_STOP_SEC_VAR_INIT_TC5_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_INIT_TC5_8
#undef BSW_STOP_SEC_VAR_INIT_TC5_16
#undef BSW_STOP_SEC_VAR_INIT_TC5_32
#undef MCAL_STOP_SEC_VAR_INIT_TC5
#undef MCAL_STOP_SEC_VAR_INIT_TC5_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_INIT_TC5_8
#undef MCAL_STOP_SEC_VAR_INIT_TC5_16
#undef MCAL_STOP_SEC_VAR_INIT_TC5_32
#undef RTE_STOP_SEC_VAR_INIT_TC5
#undef RTE_STOP_SEC_VAR_INIT_TC5_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_INIT_TC5_8
#undef RTE_STOP_SEC_VAR_INIT_TC5_16
#undef RTE_STOP_SEC_VAR_INIT_TC5_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * TriCore CPU5 DSPR cleared BSS section (.bss_tc5)
 * ========================================================================= */
#elif defined(START_SEC_VAR_CLEARED_TC5) || \
    defined(START_SEC_VAR_CLEARED_TC5_UNSPECIFIED) || \
    defined(START_SEC_VAR_CLEARED_TC5_8) || \
    defined(START_SEC_VAR_CLEARED_TC5_16) || \
    defined(START_SEC_VAR_CLEARED_TC5_32) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC5) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC5_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC5_8) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC5_16) || \
    defined(SWC_START_SEC_VAR_CLEARED_TC5_32) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC5) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC5_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC5_8) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC5_16) || \
    defined(BSW_START_SEC_VAR_CLEARED_TC5_32) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC5) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC5_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC5_8) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC5_16) || \
    defined(MCAL_START_SEC_VAR_CLEARED_TC5_32) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC5) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC5_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC5_8) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC5_16) || \
    defined(RTE_START_SEC_VAR_CLEARED_TC5_32)
#undef START_SEC_VAR_CLEARED_TC5
#undef START_SEC_VAR_CLEARED_TC5_UNSPECIFIED
#undef START_SEC_VAR_CLEARED_TC5_8
#undef START_SEC_VAR_CLEARED_TC5_16
#undef START_SEC_VAR_CLEARED_TC5_32
#undef SWC_START_SEC_VAR_CLEARED_TC5
#undef SWC_START_SEC_VAR_CLEARED_TC5_UNSPECIFIED
#undef SWC_START_SEC_VAR_CLEARED_TC5_8
#undef SWC_START_SEC_VAR_CLEARED_TC5_16
#undef SWC_START_SEC_VAR_CLEARED_TC5_32
#undef BSW_START_SEC_VAR_CLEARED_TC5
#undef BSW_START_SEC_VAR_CLEARED_TC5_UNSPECIFIED
#undef BSW_START_SEC_VAR_CLEARED_TC5_8
#undef BSW_START_SEC_VAR_CLEARED_TC5_16
#undef BSW_START_SEC_VAR_CLEARED_TC5_32
#undef MCAL_START_SEC_VAR_CLEARED_TC5
#undef MCAL_START_SEC_VAR_CLEARED_TC5_UNSPECIFIED
#undef MCAL_START_SEC_VAR_CLEARED_TC5_8
#undef MCAL_START_SEC_VAR_CLEARED_TC5_16
#undef MCAL_START_SEC_VAR_CLEARED_TC5_32
#undef RTE_START_SEC_VAR_CLEARED_TC5
#undef RTE_START_SEC_VAR_CLEARED_TC5_UNSPECIFIED
#undef RTE_START_SEC_VAR_CLEARED_TC5_8
#undef RTE_START_SEC_VAR_CLEARED_TC5_16
#undef RTE_START_SEC_VAR_CLEARED_TC5_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".bss_tc5"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".bss_tc5" awB
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .bss_tc5
#endif

#elif defined(STOP_SEC_VAR_CLEARED_TC5) || \
    defined(STOP_SEC_VAR_CLEARED_TC5_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_CLEARED_TC5_8) || \
    defined(STOP_SEC_VAR_CLEARED_TC5_16) || \
    defined(STOP_SEC_VAR_CLEARED_TC5_32) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC5) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC5_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC5_8) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC5_16) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_TC5_32) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC5) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC5_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC5_8) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC5_16) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_TC5_32) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC5) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC5_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC5_8) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC5_16) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_TC5_32) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC5) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC5_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC5_8) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC5_16) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_TC5_32)
#undef STOP_SEC_VAR_CLEARED_TC5
#undef STOP_SEC_VAR_CLEARED_TC5_UNSPECIFIED
#undef STOP_SEC_VAR_CLEARED_TC5_8
#undef STOP_SEC_VAR_CLEARED_TC5_16
#undef STOP_SEC_VAR_CLEARED_TC5_32
#undef SWC_STOP_SEC_VAR_CLEARED_TC5
#undef SWC_STOP_SEC_VAR_CLEARED_TC5_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_CLEARED_TC5_8
#undef SWC_STOP_SEC_VAR_CLEARED_TC5_16
#undef SWC_STOP_SEC_VAR_CLEARED_TC5_32
#undef BSW_STOP_SEC_VAR_CLEARED_TC5
#undef BSW_STOP_SEC_VAR_CLEARED_TC5_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_CLEARED_TC5_8
#undef BSW_STOP_SEC_VAR_CLEARED_TC5_16
#undef BSW_STOP_SEC_VAR_CLEARED_TC5_32
#undef MCAL_STOP_SEC_VAR_CLEARED_TC5
#undef MCAL_STOP_SEC_VAR_CLEARED_TC5_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_CLEARED_TC5_8
#undef MCAL_STOP_SEC_VAR_CLEARED_TC5_16
#undef MCAL_STOP_SEC_VAR_CLEARED_TC5_32
#undef RTE_STOP_SEC_VAR_CLEARED_TC5
#undef RTE_STOP_SEC_VAR_CLEARED_TC5_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_CLEARED_TC5_8
#undef RTE_STOP_SEC_VAR_CLEARED_TC5_16
#undef RTE_STOP_SEC_VAR_CLEARED_TC5_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * TriCore CPU5 DSPR no-init section (.noinit_tc5)
 * ========================================================================= */
#elif defined(START_SEC_VAR_NO_INIT_TC5) || \
    defined(START_SEC_VAR_NO_INIT_TC5_UNSPECIFIED) || \
    defined(START_SEC_VAR_NO_INIT_TC5_8) || \
    defined(START_SEC_VAR_NO_INIT_TC5_16) || \
    defined(START_SEC_VAR_NO_INIT_TC5_32) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC5) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC5_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC5_8) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC5_16) || \
    defined(SWC_START_SEC_VAR_NO_INIT_TC5_32) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC5) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC5_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC5_8) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC5_16) || \
    defined(BSW_START_SEC_VAR_NO_INIT_TC5_32) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC5) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC5_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC5_8) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC5_16) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_TC5_32) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC5) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC5_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC5_8) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC5_16) || \
    defined(RTE_START_SEC_VAR_NO_INIT_TC5_32)
#undef START_SEC_VAR_NO_INIT_TC5
#undef START_SEC_VAR_NO_INIT_TC5_UNSPECIFIED
#undef START_SEC_VAR_NO_INIT_TC5_8
#undef START_SEC_VAR_NO_INIT_TC5_16
#undef START_SEC_VAR_NO_INIT_TC5_32
#undef SWC_START_SEC_VAR_NO_INIT_TC5
#undef SWC_START_SEC_VAR_NO_INIT_TC5_UNSPECIFIED
#undef SWC_START_SEC_VAR_NO_INIT_TC5_8
#undef SWC_START_SEC_VAR_NO_INIT_TC5_16
#undef SWC_START_SEC_VAR_NO_INIT_TC5_32
#undef BSW_START_SEC_VAR_NO_INIT_TC5
#undef BSW_START_SEC_VAR_NO_INIT_TC5_UNSPECIFIED
#undef BSW_START_SEC_VAR_NO_INIT_TC5_8
#undef BSW_START_SEC_VAR_NO_INIT_TC5_16
#undef BSW_START_SEC_VAR_NO_INIT_TC5_32
#undef MCAL_START_SEC_VAR_NO_INIT_TC5
#undef MCAL_START_SEC_VAR_NO_INIT_TC5_UNSPECIFIED
#undef MCAL_START_SEC_VAR_NO_INIT_TC5_8
#undef MCAL_START_SEC_VAR_NO_INIT_TC5_16
#undef MCAL_START_SEC_VAR_NO_INIT_TC5_32
#undef RTE_START_SEC_VAR_NO_INIT_TC5
#undef RTE_START_SEC_VAR_NO_INIT_TC5_UNSPECIFIED
#undef RTE_START_SEC_VAR_NO_INIT_TC5_8
#undef RTE_START_SEC_VAR_NO_INIT_TC5_16
#undef RTE_START_SEC_VAR_NO_INIT_TC5_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".noinit_tc5"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".noinit_tc5" awc
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .noinit_tc5
#endif

#elif defined(STOP_SEC_VAR_NO_INIT_TC5) || \
    defined(STOP_SEC_VAR_NO_INIT_TC5_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_NO_INIT_TC5_8) || \
    defined(STOP_SEC_VAR_NO_INIT_TC5_16) || \
    defined(STOP_SEC_VAR_NO_INIT_TC5_32) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC5) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC5_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC5_8) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC5_16) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_TC5_32) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC5) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC5_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC5_8) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC5_16) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_TC5_32) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC5) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC5_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC5_8) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC5_16) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_TC5_32) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC5) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC5_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC5_8) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC5_16) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_TC5_32)
#undef STOP_SEC_VAR_NO_INIT_TC5
#undef STOP_SEC_VAR_NO_INIT_TC5_UNSPECIFIED
#undef STOP_SEC_VAR_NO_INIT_TC5_8
#undef STOP_SEC_VAR_NO_INIT_TC5_16
#undef STOP_SEC_VAR_NO_INIT_TC5_32
#undef SWC_STOP_SEC_VAR_NO_INIT_TC5
#undef SWC_STOP_SEC_VAR_NO_INIT_TC5_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_NO_INIT_TC5_8
#undef SWC_STOP_SEC_VAR_NO_INIT_TC5_16
#undef SWC_STOP_SEC_VAR_NO_INIT_TC5_32
#undef BSW_STOP_SEC_VAR_NO_INIT_TC5
#undef BSW_STOP_SEC_VAR_NO_INIT_TC5_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_NO_INIT_TC5_8
#undef BSW_STOP_SEC_VAR_NO_INIT_TC5_16
#undef BSW_STOP_SEC_VAR_NO_INIT_TC5_32
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC5
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC5_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC5_8
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC5_16
#undef MCAL_STOP_SEC_VAR_NO_INIT_TC5_32
#undef RTE_STOP_SEC_VAR_NO_INIT_TC5
#undef RTE_STOP_SEC_VAR_NO_INIT_TC5_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_NO_INIT_TC5_8
#undef RTE_STOP_SEC_VAR_NO_INIT_TC5_16
#undef RTE_STOP_SEC_VAR_NO_INIT_TC5_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * RH850 PE0 Local RAM initialized data section (.data_pe0)
 * ========================================================================= */
#elif defined(START_SEC_VAR_INIT_PE0) || \
    defined(START_SEC_VAR_INIT_PE0_UNSPECIFIED) || \
    defined(START_SEC_VAR_INIT_PE0_8) || \
    defined(START_SEC_VAR_INIT_PE0_16) || \
    defined(START_SEC_VAR_INIT_PE0_32) || \
    defined(SWC_START_SEC_VAR_INIT_PE0) || \
    defined(SWC_START_SEC_VAR_INIT_PE0_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_INIT_PE0_8) || \
    defined(SWC_START_SEC_VAR_INIT_PE0_16) || \
    defined(SWC_START_SEC_VAR_INIT_PE0_32) || \
    defined(BSW_START_SEC_VAR_INIT_PE0) || \
    defined(BSW_START_SEC_VAR_INIT_PE0_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_INIT_PE0_8) || \
    defined(BSW_START_SEC_VAR_INIT_PE0_16) || \
    defined(BSW_START_SEC_VAR_INIT_PE0_32) || \
    defined(MCAL_START_SEC_VAR_INIT_PE0) || \
    defined(MCAL_START_SEC_VAR_INIT_PE0_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_INIT_PE0_8) || \
    defined(MCAL_START_SEC_VAR_INIT_PE0_16) || \
    defined(MCAL_START_SEC_VAR_INIT_PE0_32) || \
    defined(RTE_START_SEC_VAR_INIT_PE0) || \
    defined(RTE_START_SEC_VAR_INIT_PE0_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_INIT_PE0_8) || \
    defined(RTE_START_SEC_VAR_INIT_PE0_16) || \
    defined(RTE_START_SEC_VAR_INIT_PE0_32)
#undef START_SEC_VAR_INIT_PE0
#undef START_SEC_VAR_INIT_PE0_UNSPECIFIED
#undef START_SEC_VAR_INIT_PE0_8
#undef START_SEC_VAR_INIT_PE0_16
#undef START_SEC_VAR_INIT_PE0_32
#undef SWC_START_SEC_VAR_INIT_PE0
#undef SWC_START_SEC_VAR_INIT_PE0_UNSPECIFIED
#undef SWC_START_SEC_VAR_INIT_PE0_8
#undef SWC_START_SEC_VAR_INIT_PE0_16
#undef SWC_START_SEC_VAR_INIT_PE0_32
#undef BSW_START_SEC_VAR_INIT_PE0
#undef BSW_START_SEC_VAR_INIT_PE0_UNSPECIFIED
#undef BSW_START_SEC_VAR_INIT_PE0_8
#undef BSW_START_SEC_VAR_INIT_PE0_16
#undef BSW_START_SEC_VAR_INIT_PE0_32
#undef MCAL_START_SEC_VAR_INIT_PE0
#undef MCAL_START_SEC_VAR_INIT_PE0_UNSPECIFIED
#undef MCAL_START_SEC_VAR_INIT_PE0_8
#undef MCAL_START_SEC_VAR_INIT_PE0_16
#undef MCAL_START_SEC_VAR_INIT_PE0_32
#undef RTE_START_SEC_VAR_INIT_PE0
#undef RTE_START_SEC_VAR_INIT_PE0_UNSPECIFIED
#undef RTE_START_SEC_VAR_INIT_PE0_8
#undef RTE_START_SEC_VAR_INIT_PE0_16
#undef RTE_START_SEC_VAR_INIT_PE0_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section fardata ".data_pe0"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".data_pe0" aw
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section data .data_pe0
#endif

#elif defined(STOP_SEC_VAR_INIT_PE0) || \
    defined(STOP_SEC_VAR_INIT_PE0_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_INIT_PE0_8) || defined(STOP_SEC_VAR_INIT_PE0_16) || \
    defined(STOP_SEC_VAR_INIT_PE0_32) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE0) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE0_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE0_8) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE0_16) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE0_32) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE0) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE0_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE0_8) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE0_16) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE0_32) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE0) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE0_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE0_8) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE0_16) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE0_32) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE0) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE0_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE0_8) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE0_16) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE0_32)
#undef STOP_SEC_VAR_INIT_PE0
#undef STOP_SEC_VAR_INIT_PE0_UNSPECIFIED
#undef STOP_SEC_VAR_INIT_PE0_8
#undef STOP_SEC_VAR_INIT_PE0_16
#undef STOP_SEC_VAR_INIT_PE0_32
#undef SWC_STOP_SEC_VAR_INIT_PE0
#undef SWC_STOP_SEC_VAR_INIT_PE0_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_INIT_PE0_8
#undef SWC_STOP_SEC_VAR_INIT_PE0_16
#undef SWC_STOP_SEC_VAR_INIT_PE0_32
#undef BSW_STOP_SEC_VAR_INIT_PE0
#undef BSW_STOP_SEC_VAR_INIT_PE0_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_INIT_PE0_8
#undef BSW_STOP_SEC_VAR_INIT_PE0_16
#undef BSW_STOP_SEC_VAR_INIT_PE0_32
#undef MCAL_STOP_SEC_VAR_INIT_PE0
#undef MCAL_STOP_SEC_VAR_INIT_PE0_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_INIT_PE0_8
#undef MCAL_STOP_SEC_VAR_INIT_PE0_16
#undef MCAL_STOP_SEC_VAR_INIT_PE0_32
#undef RTE_STOP_SEC_VAR_INIT_PE0
#undef RTE_STOP_SEC_VAR_INIT_PE0_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_INIT_PE0_8
#undef RTE_STOP_SEC_VAR_INIT_PE0_16
#undef RTE_STOP_SEC_VAR_INIT_PE0_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * RH850 PE0 Local RAM cleared BSS section (.bss_pe0)
 * ========================================================================= */
#elif defined(START_SEC_VAR_CLEARED_PE0) || \
    defined(START_SEC_VAR_CLEARED_PE0_UNSPECIFIED) || \
    defined(START_SEC_VAR_CLEARED_PE0_8) || \
    defined(START_SEC_VAR_CLEARED_PE0_16) || \
    defined(START_SEC_VAR_CLEARED_PE0_32) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE0) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE0_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE0_8) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE0_16) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE0_32) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE0) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE0_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE0_8) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE0_16) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE0_32) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE0) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE0_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE0_8) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE0_16) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE0_32) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE0) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE0_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE0_8) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE0_16) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE0_32)
#undef START_SEC_VAR_CLEARED_PE0
#undef START_SEC_VAR_CLEARED_PE0_UNSPECIFIED
#undef START_SEC_VAR_CLEARED_PE0_8
#undef START_SEC_VAR_CLEARED_PE0_16
#undef START_SEC_VAR_CLEARED_PE0_32
#undef SWC_START_SEC_VAR_CLEARED_PE0
#undef SWC_START_SEC_VAR_CLEARED_PE0_UNSPECIFIED
#undef SWC_START_SEC_VAR_CLEARED_PE0_8
#undef SWC_START_SEC_VAR_CLEARED_PE0_16
#undef SWC_START_SEC_VAR_CLEARED_PE0_32
#undef BSW_START_SEC_VAR_CLEARED_PE0
#undef BSW_START_SEC_VAR_CLEARED_PE0_UNSPECIFIED
#undef BSW_START_SEC_VAR_CLEARED_PE0_8
#undef BSW_START_SEC_VAR_CLEARED_PE0_16
#undef BSW_START_SEC_VAR_CLEARED_PE0_32
#undef MCAL_START_SEC_VAR_CLEARED_PE0
#undef MCAL_START_SEC_VAR_CLEARED_PE0_UNSPECIFIED
#undef MCAL_START_SEC_VAR_CLEARED_PE0_8
#undef MCAL_START_SEC_VAR_CLEARED_PE0_16
#undef MCAL_START_SEC_VAR_CLEARED_PE0_32
#undef RTE_START_SEC_VAR_CLEARED_PE0
#undef RTE_START_SEC_VAR_CLEARED_PE0_UNSPECIFIED
#undef RTE_START_SEC_VAR_CLEARED_PE0_8
#undef RTE_START_SEC_VAR_CLEARED_PE0_16
#undef RTE_START_SEC_VAR_CLEARED_PE0_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".bss_pe0"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".bss_pe0" awB
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .bss_pe0
#endif

#elif defined(STOP_SEC_VAR_CLEARED_PE0) || \
    defined(STOP_SEC_VAR_CLEARED_PE0_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_CLEARED_PE0_8) || \
    defined(STOP_SEC_VAR_CLEARED_PE0_16) || \
    defined(STOP_SEC_VAR_CLEARED_PE0_32) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE0) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE0_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE0_8) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE0_16) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE0_32) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE0) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE0_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE0_8) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE0_16) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE0_32) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE0) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE0_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE0_8) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE0_16) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE0_32) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE0) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE0_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE0_8) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE0_16) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE0_32)
#undef STOP_SEC_VAR_CLEARED_PE0
#undef STOP_SEC_VAR_CLEARED_PE0_UNSPECIFIED
#undef STOP_SEC_VAR_CLEARED_PE0_8
#undef STOP_SEC_VAR_CLEARED_PE0_16
#undef STOP_SEC_VAR_CLEARED_PE0_32
#undef SWC_STOP_SEC_VAR_CLEARED_PE0
#undef SWC_STOP_SEC_VAR_CLEARED_PE0_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_CLEARED_PE0_8
#undef SWC_STOP_SEC_VAR_CLEARED_PE0_16
#undef SWC_STOP_SEC_VAR_CLEARED_PE0_32
#undef BSW_STOP_SEC_VAR_CLEARED_PE0
#undef BSW_STOP_SEC_VAR_CLEARED_PE0_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_CLEARED_PE0_8
#undef BSW_STOP_SEC_VAR_CLEARED_PE0_16
#undef BSW_STOP_SEC_VAR_CLEARED_PE0_32
#undef MCAL_STOP_SEC_VAR_CLEARED_PE0
#undef MCAL_STOP_SEC_VAR_CLEARED_PE0_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_CLEARED_PE0_8
#undef MCAL_STOP_SEC_VAR_CLEARED_PE0_16
#undef MCAL_STOP_SEC_VAR_CLEARED_PE0_32
#undef RTE_STOP_SEC_VAR_CLEARED_PE0
#undef RTE_STOP_SEC_VAR_CLEARED_PE0_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_CLEARED_PE0_8
#undef RTE_STOP_SEC_VAR_CLEARED_PE0_16
#undef RTE_STOP_SEC_VAR_CLEARED_PE0_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * RH850 PE1 Local RAM initialized data section (.data_pe1)
 * ========================================================================= */
#elif defined(START_SEC_VAR_INIT_PE1) || \
    defined(START_SEC_VAR_INIT_PE1_UNSPECIFIED) || \
    defined(START_SEC_VAR_INIT_PE1_8) || \
    defined(START_SEC_VAR_INIT_PE1_16) || \
    defined(START_SEC_VAR_INIT_PE1_32) || \
    defined(SWC_START_SEC_VAR_INIT_PE1) || \
    defined(SWC_START_SEC_VAR_INIT_PE1_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_INIT_PE1_8) || \
    defined(SWC_START_SEC_VAR_INIT_PE1_16) || \
    defined(SWC_START_SEC_VAR_INIT_PE1_32) || \
    defined(BSW_START_SEC_VAR_INIT_PE1) || \
    defined(BSW_START_SEC_VAR_INIT_PE1_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_INIT_PE1_8) || \
    defined(BSW_START_SEC_VAR_INIT_PE1_16) || \
    defined(BSW_START_SEC_VAR_INIT_PE1_32) || \
    defined(MCAL_START_SEC_VAR_INIT_PE1) || \
    defined(MCAL_START_SEC_VAR_INIT_PE1_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_INIT_PE1_8) || \
    defined(MCAL_START_SEC_VAR_INIT_PE1_16) || \
    defined(MCAL_START_SEC_VAR_INIT_PE1_32) || \
    defined(RTE_START_SEC_VAR_INIT_PE1) || \
    defined(RTE_START_SEC_VAR_INIT_PE1_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_INIT_PE1_8) || \
    defined(RTE_START_SEC_VAR_INIT_PE1_16) || \
    defined(RTE_START_SEC_VAR_INIT_PE1_32)
#undef START_SEC_VAR_INIT_PE1
#undef START_SEC_VAR_INIT_PE1_UNSPECIFIED
#undef START_SEC_VAR_INIT_PE1_8
#undef START_SEC_VAR_INIT_PE1_16
#undef START_SEC_VAR_INIT_PE1_32
#undef SWC_START_SEC_VAR_INIT_PE1
#undef SWC_START_SEC_VAR_INIT_PE1_UNSPECIFIED
#undef SWC_START_SEC_VAR_INIT_PE1_8
#undef SWC_START_SEC_VAR_INIT_PE1_16
#undef SWC_START_SEC_VAR_INIT_PE1_32
#undef BSW_START_SEC_VAR_INIT_PE1
#undef BSW_START_SEC_VAR_INIT_PE1_UNSPECIFIED
#undef BSW_START_SEC_VAR_INIT_PE1_8
#undef BSW_START_SEC_VAR_INIT_PE1_16
#undef BSW_START_SEC_VAR_INIT_PE1_32
#undef MCAL_START_SEC_VAR_INIT_PE1
#undef MCAL_START_SEC_VAR_INIT_PE1_UNSPECIFIED
#undef MCAL_START_SEC_VAR_INIT_PE1_8
#undef MCAL_START_SEC_VAR_INIT_PE1_16
#undef MCAL_START_SEC_VAR_INIT_PE1_32
#undef RTE_START_SEC_VAR_INIT_PE1
#undef RTE_START_SEC_VAR_INIT_PE1_UNSPECIFIED
#undef RTE_START_SEC_VAR_INIT_PE1_8
#undef RTE_START_SEC_VAR_INIT_PE1_16
#undef RTE_START_SEC_VAR_INIT_PE1_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section fardata ".data_pe1"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".data_pe1" aw
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section data .data_pe1
#endif

#elif defined(STOP_SEC_VAR_INIT_PE1) || \
    defined(STOP_SEC_VAR_INIT_PE1_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_INIT_PE1_8) || defined(STOP_SEC_VAR_INIT_PE1_16) || \
    defined(STOP_SEC_VAR_INIT_PE1_32) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE1) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE1_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE1_8) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE1_16) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE1_32) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE1) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE1_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE1_8) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE1_16) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE1_32) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE1) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE1_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE1_8) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE1_16) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE1_32) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE1) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE1_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE1_8) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE1_16) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE1_32)
#undef STOP_SEC_VAR_INIT_PE1
#undef STOP_SEC_VAR_INIT_PE1_UNSPECIFIED
#undef STOP_SEC_VAR_INIT_PE1_8
#undef STOP_SEC_VAR_INIT_PE1_16
#undef STOP_SEC_VAR_INIT_PE1_32
#undef SWC_STOP_SEC_VAR_INIT_PE1
#undef SWC_STOP_SEC_VAR_INIT_PE1_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_INIT_PE1_8
#undef SWC_STOP_SEC_VAR_INIT_PE1_16
#undef SWC_STOP_SEC_VAR_INIT_PE1_32
#undef BSW_STOP_SEC_VAR_INIT_PE1
#undef BSW_STOP_SEC_VAR_INIT_PE1_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_INIT_PE1_8
#undef BSW_STOP_SEC_VAR_INIT_PE1_16
#undef BSW_STOP_SEC_VAR_INIT_PE1_32
#undef MCAL_STOP_SEC_VAR_INIT_PE1
#undef MCAL_STOP_SEC_VAR_INIT_PE1_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_INIT_PE1_8
#undef MCAL_STOP_SEC_VAR_INIT_PE1_16
#undef MCAL_STOP_SEC_VAR_INIT_PE1_32
#undef RTE_STOP_SEC_VAR_INIT_PE1
#undef RTE_STOP_SEC_VAR_INIT_PE1_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_INIT_PE1_8
#undef RTE_STOP_SEC_VAR_INIT_PE1_16
#undef RTE_STOP_SEC_VAR_INIT_PE1_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * RH850 PE1 Local RAM cleared BSS section (.bss_pe1)
 * ========================================================================= */
#elif defined(START_SEC_VAR_CLEARED_PE1) || \
    defined(START_SEC_VAR_CLEARED_PE1_UNSPECIFIED) || \
    defined(START_SEC_VAR_CLEARED_PE1_8) || \
    defined(START_SEC_VAR_CLEARED_PE1_16) || \
    defined(START_SEC_VAR_CLEARED_PE1_32) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE1) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE1_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE1_8) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE1_16) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE1_32) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE1) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE1_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE1_8) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE1_16) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE1_32) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE1) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE1_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE1_8) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE1_16) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE1_32) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE1) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE1_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE1_8) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE1_16) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE1_32)
#undef START_SEC_VAR_CLEARED_PE1
#undef START_SEC_VAR_CLEARED_PE1_UNSPECIFIED
#undef START_SEC_VAR_CLEARED_PE1_8
#undef START_SEC_VAR_CLEARED_PE1_16
#undef START_SEC_VAR_CLEARED_PE1_32
#undef SWC_START_SEC_VAR_CLEARED_PE1
#undef SWC_START_SEC_VAR_CLEARED_PE1_UNSPECIFIED
#undef SWC_START_SEC_VAR_CLEARED_PE1_8
#undef SWC_START_SEC_VAR_CLEARED_PE1_16
#undef SWC_START_SEC_VAR_CLEARED_PE1_32
#undef BSW_START_SEC_VAR_CLEARED_PE1
#undef BSW_START_SEC_VAR_CLEARED_PE1_UNSPECIFIED
#undef BSW_START_SEC_VAR_CLEARED_PE1_8
#undef BSW_START_SEC_VAR_CLEARED_PE1_16
#undef BSW_START_SEC_VAR_CLEARED_PE1_32
#undef MCAL_START_SEC_VAR_CLEARED_PE1
#undef MCAL_START_SEC_VAR_CLEARED_PE1_UNSPECIFIED
#undef MCAL_START_SEC_VAR_CLEARED_PE1_8
#undef MCAL_START_SEC_VAR_CLEARED_PE1_16
#undef MCAL_START_SEC_VAR_CLEARED_PE1_32
#undef RTE_START_SEC_VAR_CLEARED_PE1
#undef RTE_START_SEC_VAR_CLEARED_PE1_UNSPECIFIED
#undef RTE_START_SEC_VAR_CLEARED_PE1_8
#undef RTE_START_SEC_VAR_CLEARED_PE1_16
#undef RTE_START_SEC_VAR_CLEARED_PE1_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".bss_pe1"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".bss_pe1" awB
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .bss_pe1
#endif

#elif defined(STOP_SEC_VAR_CLEARED_PE1) || \
    defined(STOP_SEC_VAR_CLEARED_PE1_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_CLEARED_PE1_8) || \
    defined(STOP_SEC_VAR_CLEARED_PE1_16) || \
    defined(STOP_SEC_VAR_CLEARED_PE1_32) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE1) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE1_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE1_8) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE1_16) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE1_32) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE1) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE1_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE1_8) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE1_16) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE1_32) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE1) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE1_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE1_8) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE1_16) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE1_32) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE1) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE1_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE1_8) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE1_16) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE1_32)
#undef STOP_SEC_VAR_CLEARED_PE1
#undef STOP_SEC_VAR_CLEARED_PE1_UNSPECIFIED
#undef STOP_SEC_VAR_CLEARED_PE1_8
#undef STOP_SEC_VAR_CLEARED_PE1_16
#undef STOP_SEC_VAR_CLEARED_PE1_32
#undef SWC_STOP_SEC_VAR_CLEARED_PE1
#undef SWC_STOP_SEC_VAR_CLEARED_PE1_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_CLEARED_PE1_8
#undef SWC_STOP_SEC_VAR_CLEARED_PE1_16
#undef SWC_STOP_SEC_VAR_CLEARED_PE1_32
#undef BSW_STOP_SEC_VAR_CLEARED_PE1
#undef BSW_STOP_SEC_VAR_CLEARED_PE1_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_CLEARED_PE1_8
#undef BSW_STOP_SEC_VAR_CLEARED_PE1_16
#undef BSW_STOP_SEC_VAR_CLEARED_PE1_32
#undef MCAL_STOP_SEC_VAR_CLEARED_PE1
#undef MCAL_STOP_SEC_VAR_CLEARED_PE1_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_CLEARED_PE1_8
#undef MCAL_STOP_SEC_VAR_CLEARED_PE1_16
#undef MCAL_STOP_SEC_VAR_CLEARED_PE1_32
#undef RTE_STOP_SEC_VAR_CLEARED_PE1
#undef RTE_STOP_SEC_VAR_CLEARED_PE1_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_CLEARED_PE1_8
#undef RTE_STOP_SEC_VAR_CLEARED_PE1_16
#undef RTE_STOP_SEC_VAR_CLEARED_PE1_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * RH850 PE2 Local RAM initialized data section (.data_pe2)
 * ========================================================================= */
#elif defined(START_SEC_VAR_INIT_PE2) || \
    defined(START_SEC_VAR_INIT_PE2_UNSPECIFIED) || \
    defined(START_SEC_VAR_INIT_PE2_8) || \
    defined(START_SEC_VAR_INIT_PE2_16) || \
    defined(START_SEC_VAR_INIT_PE2_32) || \
    defined(SWC_START_SEC_VAR_INIT_PE2) || \
    defined(SWC_START_SEC_VAR_INIT_PE2_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_INIT_PE2_8) || \
    defined(SWC_START_SEC_VAR_INIT_PE2_16) || \
    defined(SWC_START_SEC_VAR_INIT_PE2_32) || \
    defined(BSW_START_SEC_VAR_INIT_PE2) || \
    defined(BSW_START_SEC_VAR_INIT_PE2_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_INIT_PE2_8) || \
    defined(BSW_START_SEC_VAR_INIT_PE2_16) || \
    defined(BSW_START_SEC_VAR_INIT_PE2_32) || \
    defined(MCAL_START_SEC_VAR_INIT_PE2) || \
    defined(MCAL_START_SEC_VAR_INIT_PE2_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_INIT_PE2_8) || \
    defined(MCAL_START_SEC_VAR_INIT_PE2_16) || \
    defined(MCAL_START_SEC_VAR_INIT_PE2_32) || \
    defined(RTE_START_SEC_VAR_INIT_PE2) || \
    defined(RTE_START_SEC_VAR_INIT_PE2_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_INIT_PE2_8) || \
    defined(RTE_START_SEC_VAR_INIT_PE2_16) || \
    defined(RTE_START_SEC_VAR_INIT_PE2_32)
#undef START_SEC_VAR_INIT_PE2
#undef START_SEC_VAR_INIT_PE2_UNSPECIFIED
#undef START_SEC_VAR_INIT_PE2_8
#undef START_SEC_VAR_INIT_PE2_16
#undef START_SEC_VAR_INIT_PE2_32
#undef SWC_START_SEC_VAR_INIT_PE2
#undef SWC_START_SEC_VAR_INIT_PE2_UNSPECIFIED
#undef SWC_START_SEC_VAR_INIT_PE2_8
#undef SWC_START_SEC_VAR_INIT_PE2_16
#undef SWC_START_SEC_VAR_INIT_PE2_32
#undef BSW_START_SEC_VAR_INIT_PE2
#undef BSW_START_SEC_VAR_INIT_PE2_UNSPECIFIED
#undef BSW_START_SEC_VAR_INIT_PE2_8
#undef BSW_START_SEC_VAR_INIT_PE2_16
#undef BSW_START_SEC_VAR_INIT_PE2_32
#undef MCAL_START_SEC_VAR_INIT_PE2
#undef MCAL_START_SEC_VAR_INIT_PE2_UNSPECIFIED
#undef MCAL_START_SEC_VAR_INIT_PE2_8
#undef MCAL_START_SEC_VAR_INIT_PE2_16
#undef MCAL_START_SEC_VAR_INIT_PE2_32
#undef RTE_START_SEC_VAR_INIT_PE2
#undef RTE_START_SEC_VAR_INIT_PE2_UNSPECIFIED
#undef RTE_START_SEC_VAR_INIT_PE2_8
#undef RTE_START_SEC_VAR_INIT_PE2_16
#undef RTE_START_SEC_VAR_INIT_PE2_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section fardata ".data_pe2"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".data_pe2" aw
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section data .data_pe2
#endif

#elif defined(STOP_SEC_VAR_INIT_PE2) || \
    defined(STOP_SEC_VAR_INIT_PE2_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_INIT_PE2_8) || defined(STOP_SEC_VAR_INIT_PE2_16) || \
    defined(STOP_SEC_VAR_INIT_PE2_32) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE2) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE2_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE2_8) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE2_16) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE2_32) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE2) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE2_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE2_8) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE2_16) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE2_32) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE2) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE2_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE2_8) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE2_16) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE2_32) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE2) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE2_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE2_8) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE2_16) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE2_32)
#undef STOP_SEC_VAR_INIT_PE2
#undef STOP_SEC_VAR_INIT_PE2_UNSPECIFIED
#undef STOP_SEC_VAR_INIT_PE2_8
#undef STOP_SEC_VAR_INIT_PE2_16
#undef STOP_SEC_VAR_INIT_PE2_32
#undef SWC_STOP_SEC_VAR_INIT_PE2
#undef SWC_STOP_SEC_VAR_INIT_PE2_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_INIT_PE2_8
#undef SWC_STOP_SEC_VAR_INIT_PE2_16
#undef SWC_STOP_SEC_VAR_INIT_PE2_32
#undef BSW_STOP_SEC_VAR_INIT_PE2
#undef BSW_STOP_SEC_VAR_INIT_PE2_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_INIT_PE2_8
#undef BSW_STOP_SEC_VAR_INIT_PE2_16
#undef BSW_STOP_SEC_VAR_INIT_PE2_32
#undef MCAL_STOP_SEC_VAR_INIT_PE2
#undef MCAL_STOP_SEC_VAR_INIT_PE2_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_INIT_PE2_8
#undef MCAL_STOP_SEC_VAR_INIT_PE2_16
#undef MCAL_STOP_SEC_VAR_INIT_PE2_32
#undef RTE_STOP_SEC_VAR_INIT_PE2
#undef RTE_STOP_SEC_VAR_INIT_PE2_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_INIT_PE2_8
#undef RTE_STOP_SEC_VAR_INIT_PE2_16
#undef RTE_STOP_SEC_VAR_INIT_PE2_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * RH850 PE2 Local RAM cleared BSS section (.bss_pe2)
 * ========================================================================= */
#elif defined(START_SEC_VAR_CLEARED_PE2) || \
    defined(START_SEC_VAR_CLEARED_PE2_UNSPECIFIED) || \
    defined(START_SEC_VAR_CLEARED_PE2_8) || \
    defined(START_SEC_VAR_CLEARED_PE2_16) || \
    defined(START_SEC_VAR_CLEARED_PE2_32) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE2) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE2_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE2_8) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE2_16) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE2_32) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE2) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE2_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE2_8) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE2_16) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE2_32) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE2) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE2_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE2_8) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE2_16) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE2_32) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE2) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE2_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE2_8) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE2_16) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE2_32)
#undef START_SEC_VAR_CLEARED_PE2
#undef START_SEC_VAR_CLEARED_PE2_UNSPECIFIED
#undef START_SEC_VAR_CLEARED_PE2_8
#undef START_SEC_VAR_CLEARED_PE2_16
#undef START_SEC_VAR_CLEARED_PE2_32
#undef SWC_START_SEC_VAR_CLEARED_PE2
#undef SWC_START_SEC_VAR_CLEARED_PE2_UNSPECIFIED
#undef SWC_START_SEC_VAR_CLEARED_PE2_8
#undef SWC_START_SEC_VAR_CLEARED_PE2_16
#undef SWC_START_SEC_VAR_CLEARED_PE2_32
#undef BSW_START_SEC_VAR_CLEARED_PE2
#undef BSW_START_SEC_VAR_CLEARED_PE2_UNSPECIFIED
#undef BSW_START_SEC_VAR_CLEARED_PE2_8
#undef BSW_START_SEC_VAR_CLEARED_PE2_16
#undef BSW_START_SEC_VAR_CLEARED_PE2_32
#undef MCAL_START_SEC_VAR_CLEARED_PE2
#undef MCAL_START_SEC_VAR_CLEARED_PE2_UNSPECIFIED
#undef MCAL_START_SEC_VAR_CLEARED_PE2_8
#undef MCAL_START_SEC_VAR_CLEARED_PE2_16
#undef MCAL_START_SEC_VAR_CLEARED_PE2_32
#undef RTE_START_SEC_VAR_CLEARED_PE2
#undef RTE_START_SEC_VAR_CLEARED_PE2_UNSPECIFIED
#undef RTE_START_SEC_VAR_CLEARED_PE2_8
#undef RTE_START_SEC_VAR_CLEARED_PE2_16
#undef RTE_START_SEC_VAR_CLEARED_PE2_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".bss_pe2"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".bss_pe2" awB
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .bss_pe2
#endif

#elif defined(STOP_SEC_VAR_CLEARED_PE2) || \
    defined(STOP_SEC_VAR_CLEARED_PE2_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_CLEARED_PE2_8) || \
    defined(STOP_SEC_VAR_CLEARED_PE2_16) || \
    defined(STOP_SEC_VAR_CLEARED_PE2_32) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE2) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE2_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE2_8) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE2_16) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE2_32) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE2) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE2_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE2_8) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE2_16) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE2_32) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE2) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE2_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE2_8) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE2_16) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE2_32) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE2) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE2_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE2_8) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE2_16) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE2_32)
#undef STOP_SEC_VAR_CLEARED_PE2
#undef STOP_SEC_VAR_CLEARED_PE2_UNSPECIFIED
#undef STOP_SEC_VAR_CLEARED_PE2_8
#undef STOP_SEC_VAR_CLEARED_PE2_16
#undef STOP_SEC_VAR_CLEARED_PE2_32
#undef SWC_STOP_SEC_VAR_CLEARED_PE2
#undef SWC_STOP_SEC_VAR_CLEARED_PE2_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_CLEARED_PE2_8
#undef SWC_STOP_SEC_VAR_CLEARED_PE2_16
#undef SWC_STOP_SEC_VAR_CLEARED_PE2_32
#undef BSW_STOP_SEC_VAR_CLEARED_PE2
#undef BSW_STOP_SEC_VAR_CLEARED_PE2_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_CLEARED_PE2_8
#undef BSW_STOP_SEC_VAR_CLEARED_PE2_16
#undef BSW_STOP_SEC_VAR_CLEARED_PE2_32
#undef MCAL_STOP_SEC_VAR_CLEARED_PE2
#undef MCAL_STOP_SEC_VAR_CLEARED_PE2_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_CLEARED_PE2_8
#undef MCAL_STOP_SEC_VAR_CLEARED_PE2_16
#undef MCAL_STOP_SEC_VAR_CLEARED_PE2_32
#undef RTE_STOP_SEC_VAR_CLEARED_PE2
#undef RTE_STOP_SEC_VAR_CLEARED_PE2_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_CLEARED_PE2_8
#undef RTE_STOP_SEC_VAR_CLEARED_PE2_16
#undef RTE_STOP_SEC_VAR_CLEARED_PE2_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * RH850 PE3 Local RAM initialized data section (.data_pe3)
 * ========================================================================= */
#elif defined(START_SEC_VAR_INIT_PE3) || \
    defined(START_SEC_VAR_INIT_PE3_UNSPECIFIED) || \
    defined(START_SEC_VAR_INIT_PE3_8) || \
    defined(START_SEC_VAR_INIT_PE3_16) || \
    defined(START_SEC_VAR_INIT_PE3_32) || \
    defined(SWC_START_SEC_VAR_INIT_PE3) || \
    defined(SWC_START_SEC_VAR_INIT_PE3_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_INIT_PE3_8) || \
    defined(SWC_START_SEC_VAR_INIT_PE3_16) || \
    defined(SWC_START_SEC_VAR_INIT_PE3_32) || \
    defined(BSW_START_SEC_VAR_INIT_PE3) || \
    defined(BSW_START_SEC_VAR_INIT_PE3_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_INIT_PE3_8) || \
    defined(BSW_START_SEC_VAR_INIT_PE3_16) || \
    defined(BSW_START_SEC_VAR_INIT_PE3_32) || \
    defined(MCAL_START_SEC_VAR_INIT_PE3) || \
    defined(MCAL_START_SEC_VAR_INIT_PE3_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_INIT_PE3_8) || \
    defined(MCAL_START_SEC_VAR_INIT_PE3_16) || \
    defined(MCAL_START_SEC_VAR_INIT_PE3_32) || \
    defined(RTE_START_SEC_VAR_INIT_PE3) || \
    defined(RTE_START_SEC_VAR_INIT_PE3_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_INIT_PE3_8) || \
    defined(RTE_START_SEC_VAR_INIT_PE3_16) || \
    defined(RTE_START_SEC_VAR_INIT_PE3_32)
#undef START_SEC_VAR_INIT_PE3
#undef START_SEC_VAR_INIT_PE3_UNSPECIFIED
#undef START_SEC_VAR_INIT_PE3_8
#undef START_SEC_VAR_INIT_PE3_16
#undef START_SEC_VAR_INIT_PE3_32
#undef SWC_START_SEC_VAR_INIT_PE3
#undef SWC_START_SEC_VAR_INIT_PE3_UNSPECIFIED
#undef SWC_START_SEC_VAR_INIT_PE3_8
#undef SWC_START_SEC_VAR_INIT_PE3_16
#undef SWC_START_SEC_VAR_INIT_PE3_32
#undef BSW_START_SEC_VAR_INIT_PE3
#undef BSW_START_SEC_VAR_INIT_PE3_UNSPECIFIED
#undef BSW_START_SEC_VAR_INIT_PE3_8
#undef BSW_START_SEC_VAR_INIT_PE3_16
#undef BSW_START_SEC_VAR_INIT_PE3_32
#undef MCAL_START_SEC_VAR_INIT_PE3
#undef MCAL_START_SEC_VAR_INIT_PE3_UNSPECIFIED
#undef MCAL_START_SEC_VAR_INIT_PE3_8
#undef MCAL_START_SEC_VAR_INIT_PE3_16
#undef MCAL_START_SEC_VAR_INIT_PE3_32
#undef RTE_START_SEC_VAR_INIT_PE3
#undef RTE_START_SEC_VAR_INIT_PE3_UNSPECIFIED
#undef RTE_START_SEC_VAR_INIT_PE3_8
#undef RTE_START_SEC_VAR_INIT_PE3_16
#undef RTE_START_SEC_VAR_INIT_PE3_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section fardata ".data_pe3"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".data_pe3" aw
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section data .data_pe3
#endif

#elif defined(STOP_SEC_VAR_INIT_PE3) || \
    defined(STOP_SEC_VAR_INIT_PE3_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_INIT_PE3_8) || defined(STOP_SEC_VAR_INIT_PE3_16) || \
    defined(STOP_SEC_VAR_INIT_PE3_32) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE3) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE3_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE3_8) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE3_16) || \
    defined(SWC_STOP_SEC_VAR_INIT_PE3_32) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE3) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE3_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE3_8) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE3_16) || \
    defined(BSW_STOP_SEC_VAR_INIT_PE3_32) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE3) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE3_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE3_8) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE3_16) || \
    defined(MCAL_STOP_SEC_VAR_INIT_PE3_32) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE3) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE3_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE3_8) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE3_16) || \
    defined(RTE_STOP_SEC_VAR_INIT_PE3_32)
#undef STOP_SEC_VAR_INIT_PE3
#undef STOP_SEC_VAR_INIT_PE3_UNSPECIFIED
#undef STOP_SEC_VAR_INIT_PE3_8
#undef STOP_SEC_VAR_INIT_PE3_16
#undef STOP_SEC_VAR_INIT_PE3_32
#undef SWC_STOP_SEC_VAR_INIT_PE3
#undef SWC_STOP_SEC_VAR_INIT_PE3_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_INIT_PE3_8
#undef SWC_STOP_SEC_VAR_INIT_PE3_16
#undef SWC_STOP_SEC_VAR_INIT_PE3_32
#undef BSW_STOP_SEC_VAR_INIT_PE3
#undef BSW_STOP_SEC_VAR_INIT_PE3_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_INIT_PE3_8
#undef BSW_STOP_SEC_VAR_INIT_PE3_16
#undef BSW_STOP_SEC_VAR_INIT_PE3_32
#undef MCAL_STOP_SEC_VAR_INIT_PE3
#undef MCAL_STOP_SEC_VAR_INIT_PE3_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_INIT_PE3_8
#undef MCAL_STOP_SEC_VAR_INIT_PE3_16
#undef MCAL_STOP_SEC_VAR_INIT_PE3_32
#undef RTE_STOP_SEC_VAR_INIT_PE3
#undef RTE_STOP_SEC_VAR_INIT_PE3_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_INIT_PE3_8
#undef RTE_STOP_SEC_VAR_INIT_PE3_16
#undef RTE_STOP_SEC_VAR_INIT_PE3_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * RH850 PE3 Local RAM cleared BSS section (.bss_pe3)
 * ========================================================================= */
#elif defined(START_SEC_VAR_CLEARED_PE3) || \
    defined(START_SEC_VAR_CLEARED_PE3_UNSPECIFIED) || \
    defined(START_SEC_VAR_CLEARED_PE3_8) || \
    defined(START_SEC_VAR_CLEARED_PE3_16) || \
    defined(START_SEC_VAR_CLEARED_PE3_32) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE3) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE3_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE3_8) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE3_16) || \
    defined(SWC_START_SEC_VAR_CLEARED_PE3_32) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE3) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE3_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE3_8) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE3_16) || \
    defined(BSW_START_SEC_VAR_CLEARED_PE3_32) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE3) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE3_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE3_8) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE3_16) || \
    defined(MCAL_START_SEC_VAR_CLEARED_PE3_32) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE3) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE3_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE3_8) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE3_16) || \
    defined(RTE_START_SEC_VAR_CLEARED_PE3_32)
#undef START_SEC_VAR_CLEARED_PE3
#undef START_SEC_VAR_CLEARED_PE3_UNSPECIFIED
#undef START_SEC_VAR_CLEARED_PE3_8
#undef START_SEC_VAR_CLEARED_PE3_16
#undef START_SEC_VAR_CLEARED_PE3_32
#undef SWC_START_SEC_VAR_CLEARED_PE3
#undef SWC_START_SEC_VAR_CLEARED_PE3_UNSPECIFIED
#undef SWC_START_SEC_VAR_CLEARED_PE3_8
#undef SWC_START_SEC_VAR_CLEARED_PE3_16
#undef SWC_START_SEC_VAR_CLEARED_PE3_32
#undef BSW_START_SEC_VAR_CLEARED_PE3
#undef BSW_START_SEC_VAR_CLEARED_PE3_UNSPECIFIED
#undef BSW_START_SEC_VAR_CLEARED_PE3_8
#undef BSW_START_SEC_VAR_CLEARED_PE3_16
#undef BSW_START_SEC_VAR_CLEARED_PE3_32
#undef MCAL_START_SEC_VAR_CLEARED_PE3
#undef MCAL_START_SEC_VAR_CLEARED_PE3_UNSPECIFIED
#undef MCAL_START_SEC_VAR_CLEARED_PE3_8
#undef MCAL_START_SEC_VAR_CLEARED_PE3_16
#undef MCAL_START_SEC_VAR_CLEARED_PE3_32
#undef RTE_START_SEC_VAR_CLEARED_PE3
#undef RTE_START_SEC_VAR_CLEARED_PE3_UNSPECIFIED
#undef RTE_START_SEC_VAR_CLEARED_PE3_8
#undef RTE_START_SEC_VAR_CLEARED_PE3_16
#undef RTE_START_SEC_VAR_CLEARED_PE3_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".bss_pe3"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".bss_pe3" awB
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .bss_pe3
#endif

#elif defined(STOP_SEC_VAR_CLEARED_PE3) || \
    defined(STOP_SEC_VAR_CLEARED_PE3_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_CLEARED_PE3_8) || \
    defined(STOP_SEC_VAR_CLEARED_PE3_16) || \
    defined(STOP_SEC_VAR_CLEARED_PE3_32) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE3) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE3_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE3_8) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE3_16) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_PE3_32) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE3) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE3_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE3_8) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE3_16) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_PE3_32) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE3) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE3_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE3_8) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE3_16) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_PE3_32) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE3) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE3_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE3_8) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE3_16) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_PE3_32)
#undef STOP_SEC_VAR_CLEARED_PE3
#undef STOP_SEC_VAR_CLEARED_PE3_UNSPECIFIED
#undef STOP_SEC_VAR_CLEARED_PE3_8
#undef STOP_SEC_VAR_CLEARED_PE3_16
#undef STOP_SEC_VAR_CLEARED_PE3_32
#undef SWC_STOP_SEC_VAR_CLEARED_PE3
#undef SWC_STOP_SEC_VAR_CLEARED_PE3_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_CLEARED_PE3_8
#undef SWC_STOP_SEC_VAR_CLEARED_PE3_16
#undef SWC_STOP_SEC_VAR_CLEARED_PE3_32
#undef BSW_STOP_SEC_VAR_CLEARED_PE3
#undef BSW_STOP_SEC_VAR_CLEARED_PE3_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_CLEARED_PE3_8
#undef BSW_STOP_SEC_VAR_CLEARED_PE3_16
#undef BSW_STOP_SEC_VAR_CLEARED_PE3_32
#undef MCAL_STOP_SEC_VAR_CLEARED_PE3
#undef MCAL_STOP_SEC_VAR_CLEARED_PE3_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_CLEARED_PE3_8
#undef MCAL_STOP_SEC_VAR_CLEARED_PE3_16
#undef MCAL_STOP_SEC_VAR_CLEARED_PE3_32
#undef RTE_STOP_SEC_VAR_CLEARED_PE3
#undef RTE_STOP_SEC_VAR_CLEARED_PE3_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_CLEARED_PE3_8
#undef RTE_STOP_SEC_VAR_CLEARED_PE3_16
#undef RTE_STOP_SEC_VAR_CLEARED_PE3_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition QM code section (.autosar_code_qm)
 * ========================================================================= */
#elif defined(START_SEC_CODE_QM) || defined(SWC_START_SEC_CODE_QM) || \
    defined(BSW_START_SEC_CODE_QM) || defined(MCAL_START_SEC_CODE_QM) || \
    defined(RTE_START_SEC_CODE_QM)
#undef START_SEC_CODE_QM
#undef SWC_START_SEC_CODE_QM
#undef BSW_START_SEC_CODE_QM
#undef MCAL_START_SEC_CODE_QM
#undef RTE_START_SEC_CODE_QM
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code ".autosar_code_qm"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_code_qm" ax
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text .autosar_code_qm
#endif

#elif defined(STOP_SEC_CODE_QM) || defined(SWC_STOP_SEC_CODE_QM) || \
    defined(BSW_STOP_SEC_CODE_QM) || defined(MCAL_STOP_SEC_CODE_QM) || \
    defined(RTE_STOP_SEC_CODE_QM)
#undef STOP_SEC_CODE_QM
#undef SWC_STOP_SEC_CODE_QM
#undef BSW_STOP_SEC_CODE_QM
#undef MCAL_STOP_SEC_CODE_QM
#undef RTE_STOP_SEC_CODE_QM
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text default
#endif

/* =========================================================================
 * MPU safety partition QM const section (.autosar_const_qm)
 * ========================================================================= */
#elif defined(START_SEC_CONST_QM) || \
    defined(START_SEC_CONST_QM_UNSPECIFIED) || \
    defined(START_SEC_CONST_QM_8) || defined(START_SEC_CONST_QM_16) || \
    defined(START_SEC_CONST_QM_32) || defined(SWC_START_SEC_CONST_QM) || \
    defined(SWC_START_SEC_CONST_QM_UNSPECIFIED) || \
    defined(SWC_START_SEC_CONST_QM_8) || \
    defined(SWC_START_SEC_CONST_QM_16) || \
    defined(SWC_START_SEC_CONST_QM_32) || defined(BSW_START_SEC_CONST_QM) || \
    defined(BSW_START_SEC_CONST_QM_UNSPECIFIED) || \
    defined(BSW_START_SEC_CONST_QM_8) || \
    defined(BSW_START_SEC_CONST_QM_16) || \
    defined(BSW_START_SEC_CONST_QM_32) || defined(MCAL_START_SEC_CONST_QM) || \
    defined(MCAL_START_SEC_CONST_QM_UNSPECIFIED) || \
    defined(MCAL_START_SEC_CONST_QM_8) || \
    defined(MCAL_START_SEC_CONST_QM_16) || \
    defined(MCAL_START_SEC_CONST_QM_32) || defined(RTE_START_SEC_CONST_QM) || \
    defined(RTE_START_SEC_CONST_QM_UNSPECIFIED) || \
    defined(RTE_START_SEC_CONST_QM_8) || \
    defined(RTE_START_SEC_CONST_QM_16) || defined(RTE_START_SEC_CONST_QM_32)
#undef START_SEC_CONST_QM
#undef START_SEC_CONST_QM_UNSPECIFIED
#undef START_SEC_CONST_QM_8
#undef START_SEC_CONST_QM_16
#undef START_SEC_CONST_QM_32
#undef SWC_START_SEC_CONST_QM
#undef SWC_START_SEC_CONST_QM_UNSPECIFIED
#undef SWC_START_SEC_CONST_QM_8
#undef SWC_START_SEC_CONST_QM_16
#undef SWC_START_SEC_CONST_QM_32
#undef BSW_START_SEC_CONST_QM
#undef BSW_START_SEC_CONST_QM_UNSPECIFIED
#undef BSW_START_SEC_CONST_QM_8
#undef BSW_START_SEC_CONST_QM_16
#undef BSW_START_SEC_CONST_QM_32
#undef MCAL_START_SEC_CONST_QM
#undef MCAL_START_SEC_CONST_QM_UNSPECIFIED
#undef MCAL_START_SEC_CONST_QM_8
#undef MCAL_START_SEC_CONST_QM_16
#undef MCAL_START_SEC_CONST_QM_32
#undef RTE_START_SEC_CONST_QM
#undef RTE_START_SEC_CONST_QM_UNSPECIFIED
#undef RTE_START_SEC_CONST_QM_8
#undef RTE_START_SEC_CONST_QM_16
#undef RTE_START_SEC_CONST_QM_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farrom ".autosar_const_qm"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_const_qm" a
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section const ".autosar_const_qm"
#endif

#elif defined(STOP_SEC_CONST_QM) || defined(STOP_SEC_CONST_QM_UNSPECIFIED) || \
    defined(STOP_SEC_CONST_QM_8) || defined(STOP_SEC_CONST_QM_16) || \
    defined(STOP_SEC_CONST_QM_32) || defined(SWC_STOP_SEC_CONST_QM) || \
    defined(SWC_STOP_SEC_CONST_QM_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_CONST_QM_8) || defined(SWC_STOP_SEC_CONST_QM_16) || \
    defined(SWC_STOP_SEC_CONST_QM_32) || defined(BSW_STOP_SEC_CONST_QM) || \
    defined(BSW_STOP_SEC_CONST_QM_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_CONST_QM_8) || defined(BSW_STOP_SEC_CONST_QM_16) || \
    defined(BSW_STOP_SEC_CONST_QM_32) || defined(MCAL_STOP_SEC_CONST_QM) || \
    defined(MCAL_STOP_SEC_CONST_QM_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_CONST_QM_8) || \
    defined(MCAL_STOP_SEC_CONST_QM_16) || \
    defined(MCAL_STOP_SEC_CONST_QM_32) || defined(RTE_STOP_SEC_CONST_QM) || \
    defined(RTE_STOP_SEC_CONST_QM_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_CONST_QM_8) || defined(RTE_STOP_SEC_CONST_QM_16) || \
    defined(RTE_STOP_SEC_CONST_QM_32)
#undef STOP_SEC_CONST_QM
#undef STOP_SEC_CONST_QM_UNSPECIFIED
#undef STOP_SEC_CONST_QM_8
#undef STOP_SEC_CONST_QM_16
#undef STOP_SEC_CONST_QM_32
#undef SWC_STOP_SEC_CONST_QM
#undef SWC_STOP_SEC_CONST_QM_UNSPECIFIED
#undef SWC_STOP_SEC_CONST_QM_8
#undef SWC_STOP_SEC_CONST_QM_16
#undef SWC_STOP_SEC_CONST_QM_32
#undef BSW_STOP_SEC_CONST_QM
#undef BSW_STOP_SEC_CONST_QM_UNSPECIFIED
#undef BSW_STOP_SEC_CONST_QM_8
#undef BSW_STOP_SEC_CONST_QM_16
#undef BSW_STOP_SEC_CONST_QM_32
#undef MCAL_STOP_SEC_CONST_QM
#undef MCAL_STOP_SEC_CONST_QM_UNSPECIFIED
#undef MCAL_STOP_SEC_CONST_QM_8
#undef MCAL_STOP_SEC_CONST_QM_16
#undef MCAL_STOP_SEC_CONST_QM_32
#undef RTE_STOP_SEC_CONST_QM
#undef RTE_STOP_SEC_CONST_QM_UNSPECIFIED
#undef RTE_STOP_SEC_CONST_QM_8
#undef RTE_STOP_SEC_CONST_QM_16
#undef RTE_STOP_SEC_CONST_QM_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition QM initialized data section (.autosar_data_qm)
 * ========================================================================= */
#elif defined(START_SEC_VAR_INIT_QM) || \
    defined(START_SEC_VAR_INIT_QM_UNSPECIFIED) || \
    defined(START_SEC_VAR_INIT_QM_8) || defined(START_SEC_VAR_INIT_QM_16) || \
    defined(START_SEC_VAR_INIT_QM_32) || \
    defined(SWC_START_SEC_VAR_INIT_QM) || \
    defined(SWC_START_SEC_VAR_INIT_QM_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_INIT_QM_8) || \
    defined(SWC_START_SEC_VAR_INIT_QM_16) || \
    defined(SWC_START_SEC_VAR_INIT_QM_32) || \
    defined(BSW_START_SEC_VAR_INIT_QM) || \
    defined(BSW_START_SEC_VAR_INIT_QM_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_INIT_QM_8) || \
    defined(BSW_START_SEC_VAR_INIT_QM_16) || \
    defined(BSW_START_SEC_VAR_INIT_QM_32) || \
    defined(MCAL_START_SEC_VAR_INIT_QM) || \
    defined(MCAL_START_SEC_VAR_INIT_QM_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_INIT_QM_8) || \
    defined(MCAL_START_SEC_VAR_INIT_QM_16) || \
    defined(MCAL_START_SEC_VAR_INIT_QM_32) || \
    defined(RTE_START_SEC_VAR_INIT_QM) || \
    defined(RTE_START_SEC_VAR_INIT_QM_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_INIT_QM_8) || \
    defined(RTE_START_SEC_VAR_INIT_QM_16) || \
    defined(RTE_START_SEC_VAR_INIT_QM_32)
#undef START_SEC_VAR_INIT_QM
#undef START_SEC_VAR_INIT_QM_UNSPECIFIED
#undef START_SEC_VAR_INIT_QM_8
#undef START_SEC_VAR_INIT_QM_16
#undef START_SEC_VAR_INIT_QM_32
#undef SWC_START_SEC_VAR_INIT_QM
#undef SWC_START_SEC_VAR_INIT_QM_UNSPECIFIED
#undef SWC_START_SEC_VAR_INIT_QM_8
#undef SWC_START_SEC_VAR_INIT_QM_16
#undef SWC_START_SEC_VAR_INIT_QM_32
#undef BSW_START_SEC_VAR_INIT_QM
#undef BSW_START_SEC_VAR_INIT_QM_UNSPECIFIED
#undef BSW_START_SEC_VAR_INIT_QM_8
#undef BSW_START_SEC_VAR_INIT_QM_16
#undef BSW_START_SEC_VAR_INIT_QM_32
#undef MCAL_START_SEC_VAR_INIT_QM
#undef MCAL_START_SEC_VAR_INIT_QM_UNSPECIFIED
#undef MCAL_START_SEC_VAR_INIT_QM_8
#undef MCAL_START_SEC_VAR_INIT_QM_16
#undef MCAL_START_SEC_VAR_INIT_QM_32
#undef RTE_START_SEC_VAR_INIT_QM
#undef RTE_START_SEC_VAR_INIT_QM_UNSPECIFIED
#undef RTE_START_SEC_VAR_INIT_QM_8
#undef RTE_START_SEC_VAR_INIT_QM_16
#undef RTE_START_SEC_VAR_INIT_QM_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section fardata ".autosar_data_qm"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_data_qm" aw
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section data .autosar_data_qm
#endif

#elif defined(STOP_SEC_VAR_INIT_QM) || \
    defined(STOP_SEC_VAR_INIT_QM_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_INIT_QM_8) || defined(STOP_SEC_VAR_INIT_QM_16) || \
    defined(STOP_SEC_VAR_INIT_QM_32) || defined(SWC_STOP_SEC_VAR_INIT_QM) || \
    defined(SWC_STOP_SEC_VAR_INIT_QM_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_INIT_QM_8) || \
    defined(SWC_STOP_SEC_VAR_INIT_QM_16) || \
    defined(SWC_STOP_SEC_VAR_INIT_QM_32) || \
    defined(BSW_STOP_SEC_VAR_INIT_QM) || \
    defined(BSW_STOP_SEC_VAR_INIT_QM_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_INIT_QM_8) || \
    defined(BSW_STOP_SEC_VAR_INIT_QM_16) || \
    defined(BSW_STOP_SEC_VAR_INIT_QM_32) || \
    defined(MCAL_STOP_SEC_VAR_INIT_QM) || \
    defined(MCAL_STOP_SEC_VAR_INIT_QM_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_INIT_QM_8) || \
    defined(MCAL_STOP_SEC_VAR_INIT_QM_16) || \
    defined(MCAL_STOP_SEC_VAR_INIT_QM_32) || \
    defined(RTE_STOP_SEC_VAR_INIT_QM) || \
    defined(RTE_STOP_SEC_VAR_INIT_QM_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_INIT_QM_8) || \
    defined(RTE_STOP_SEC_VAR_INIT_QM_16) || \
    defined(RTE_STOP_SEC_VAR_INIT_QM_32)
#undef STOP_SEC_VAR_INIT_QM
#undef STOP_SEC_VAR_INIT_QM_UNSPECIFIED
#undef STOP_SEC_VAR_INIT_QM_8
#undef STOP_SEC_VAR_INIT_QM_16
#undef STOP_SEC_VAR_INIT_QM_32
#undef SWC_STOP_SEC_VAR_INIT_QM
#undef SWC_STOP_SEC_VAR_INIT_QM_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_INIT_QM_8
#undef SWC_STOP_SEC_VAR_INIT_QM_16
#undef SWC_STOP_SEC_VAR_INIT_QM_32
#undef BSW_STOP_SEC_VAR_INIT_QM
#undef BSW_STOP_SEC_VAR_INIT_QM_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_INIT_QM_8
#undef BSW_STOP_SEC_VAR_INIT_QM_16
#undef BSW_STOP_SEC_VAR_INIT_QM_32
#undef MCAL_STOP_SEC_VAR_INIT_QM
#undef MCAL_STOP_SEC_VAR_INIT_QM_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_INIT_QM_8
#undef MCAL_STOP_SEC_VAR_INIT_QM_16
#undef MCAL_STOP_SEC_VAR_INIT_QM_32
#undef RTE_STOP_SEC_VAR_INIT_QM
#undef RTE_STOP_SEC_VAR_INIT_QM_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_INIT_QM_8
#undef RTE_STOP_SEC_VAR_INIT_QM_16
#undef RTE_STOP_SEC_VAR_INIT_QM_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition QM cleared BSS section (.autosar_bss_qm)
 * ========================================================================= */
#elif defined(START_SEC_VAR_CLEARED_QM) || \
    defined(START_SEC_VAR_CLEARED_QM_UNSPECIFIED) || \
    defined(START_SEC_VAR_CLEARED_QM_8) || \
    defined(START_SEC_VAR_CLEARED_QM_16) || \
    defined(START_SEC_VAR_CLEARED_QM_32) || \
    defined(SWC_START_SEC_VAR_CLEARED_QM) || \
    defined(SWC_START_SEC_VAR_CLEARED_QM_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_CLEARED_QM_8) || \
    defined(SWC_START_SEC_VAR_CLEARED_QM_16) || \
    defined(SWC_START_SEC_VAR_CLEARED_QM_32) || \
    defined(BSW_START_SEC_VAR_CLEARED_QM) || \
    defined(BSW_START_SEC_VAR_CLEARED_QM_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_CLEARED_QM_8) || \
    defined(BSW_START_SEC_VAR_CLEARED_QM_16) || \
    defined(BSW_START_SEC_VAR_CLEARED_QM_32) || \
    defined(MCAL_START_SEC_VAR_CLEARED_QM) || \
    defined(MCAL_START_SEC_VAR_CLEARED_QM_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_CLEARED_QM_8) || \
    defined(MCAL_START_SEC_VAR_CLEARED_QM_16) || \
    defined(MCAL_START_SEC_VAR_CLEARED_QM_32) || \
    defined(RTE_START_SEC_VAR_CLEARED_QM) || \
    defined(RTE_START_SEC_VAR_CLEARED_QM_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_CLEARED_QM_8) || \
    defined(RTE_START_SEC_VAR_CLEARED_QM_16) || \
    defined(RTE_START_SEC_VAR_CLEARED_QM_32)
#undef START_SEC_VAR_CLEARED_QM
#undef START_SEC_VAR_CLEARED_QM_UNSPECIFIED
#undef START_SEC_VAR_CLEARED_QM_8
#undef START_SEC_VAR_CLEARED_QM_16
#undef START_SEC_VAR_CLEARED_QM_32
#undef SWC_START_SEC_VAR_CLEARED_QM
#undef SWC_START_SEC_VAR_CLEARED_QM_UNSPECIFIED
#undef SWC_START_SEC_VAR_CLEARED_QM_8
#undef SWC_START_SEC_VAR_CLEARED_QM_16
#undef SWC_START_SEC_VAR_CLEARED_QM_32
#undef BSW_START_SEC_VAR_CLEARED_QM
#undef BSW_START_SEC_VAR_CLEARED_QM_UNSPECIFIED
#undef BSW_START_SEC_VAR_CLEARED_QM_8
#undef BSW_START_SEC_VAR_CLEARED_QM_16
#undef BSW_START_SEC_VAR_CLEARED_QM_32
#undef MCAL_START_SEC_VAR_CLEARED_QM
#undef MCAL_START_SEC_VAR_CLEARED_QM_UNSPECIFIED
#undef MCAL_START_SEC_VAR_CLEARED_QM_8
#undef MCAL_START_SEC_VAR_CLEARED_QM_16
#undef MCAL_START_SEC_VAR_CLEARED_QM_32
#undef RTE_START_SEC_VAR_CLEARED_QM
#undef RTE_START_SEC_VAR_CLEARED_QM_UNSPECIFIED
#undef RTE_START_SEC_VAR_CLEARED_QM_8
#undef RTE_START_SEC_VAR_CLEARED_QM_16
#undef RTE_START_SEC_VAR_CLEARED_QM_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".autosar_bss_qm"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_bss_qm" awB
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .autosar_bss_qm
#endif

#elif defined(STOP_SEC_VAR_CLEARED_QM) || \
    defined(STOP_SEC_VAR_CLEARED_QM_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_CLEARED_QM_8) || \
    defined(STOP_SEC_VAR_CLEARED_QM_16) || \
    defined(STOP_SEC_VAR_CLEARED_QM_32) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_QM) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_QM_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_QM_8) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_QM_16) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_QM_32) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_QM) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_QM_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_QM_8) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_QM_16) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_QM_32) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_QM) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_QM_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_QM_8) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_QM_16) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_QM_32) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_QM) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_QM_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_QM_8) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_QM_16) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_QM_32)
#undef STOP_SEC_VAR_CLEARED_QM
#undef STOP_SEC_VAR_CLEARED_QM_UNSPECIFIED
#undef STOP_SEC_VAR_CLEARED_QM_8
#undef STOP_SEC_VAR_CLEARED_QM_16
#undef STOP_SEC_VAR_CLEARED_QM_32
#undef SWC_STOP_SEC_VAR_CLEARED_QM
#undef SWC_STOP_SEC_VAR_CLEARED_QM_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_CLEARED_QM_8
#undef SWC_STOP_SEC_VAR_CLEARED_QM_16
#undef SWC_STOP_SEC_VAR_CLEARED_QM_32
#undef BSW_STOP_SEC_VAR_CLEARED_QM
#undef BSW_STOP_SEC_VAR_CLEARED_QM_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_CLEARED_QM_8
#undef BSW_STOP_SEC_VAR_CLEARED_QM_16
#undef BSW_STOP_SEC_VAR_CLEARED_QM_32
#undef MCAL_STOP_SEC_VAR_CLEARED_QM
#undef MCAL_STOP_SEC_VAR_CLEARED_QM_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_CLEARED_QM_8
#undef MCAL_STOP_SEC_VAR_CLEARED_QM_16
#undef MCAL_STOP_SEC_VAR_CLEARED_QM_32
#undef RTE_STOP_SEC_VAR_CLEARED_QM
#undef RTE_STOP_SEC_VAR_CLEARED_QM_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_CLEARED_QM_8
#undef RTE_STOP_SEC_VAR_CLEARED_QM_16
#undef RTE_STOP_SEC_VAR_CLEARED_QM_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition QM no-init section (.autosar_noinit_qm)
 * ========================================================================= */
#elif defined(START_SEC_VAR_NO_INIT_QM) || \
    defined(START_SEC_VAR_NO_INIT_QM_UNSPECIFIED) || \
    defined(START_SEC_VAR_NO_INIT_QM_8) || \
    defined(START_SEC_VAR_NO_INIT_QM_16) || \
    defined(START_SEC_VAR_NO_INIT_QM_32) || \
    defined(SWC_START_SEC_VAR_NO_INIT_QM) || \
    defined(SWC_START_SEC_VAR_NO_INIT_QM_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_NO_INIT_QM_8) || \
    defined(SWC_START_SEC_VAR_NO_INIT_QM_16) || \
    defined(SWC_START_SEC_VAR_NO_INIT_QM_32) || \
    defined(BSW_START_SEC_VAR_NO_INIT_QM) || \
    defined(BSW_START_SEC_VAR_NO_INIT_QM_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_NO_INIT_QM_8) || \
    defined(BSW_START_SEC_VAR_NO_INIT_QM_16) || \
    defined(BSW_START_SEC_VAR_NO_INIT_QM_32) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_QM) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_QM_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_QM_8) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_QM_16) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_QM_32) || \
    defined(RTE_START_SEC_VAR_NO_INIT_QM) || \
    defined(RTE_START_SEC_VAR_NO_INIT_QM_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_NO_INIT_QM_8) || \
    defined(RTE_START_SEC_VAR_NO_INIT_QM_16) || \
    defined(RTE_START_SEC_VAR_NO_INIT_QM_32)
#undef START_SEC_VAR_NO_INIT_QM
#undef START_SEC_VAR_NO_INIT_QM_UNSPECIFIED
#undef START_SEC_VAR_NO_INIT_QM_8
#undef START_SEC_VAR_NO_INIT_QM_16
#undef START_SEC_VAR_NO_INIT_QM_32
#undef SWC_START_SEC_VAR_NO_INIT_QM
#undef SWC_START_SEC_VAR_NO_INIT_QM_UNSPECIFIED
#undef SWC_START_SEC_VAR_NO_INIT_QM_8
#undef SWC_START_SEC_VAR_NO_INIT_QM_16
#undef SWC_START_SEC_VAR_NO_INIT_QM_32
#undef BSW_START_SEC_VAR_NO_INIT_QM
#undef BSW_START_SEC_VAR_NO_INIT_QM_UNSPECIFIED
#undef BSW_START_SEC_VAR_NO_INIT_QM_8
#undef BSW_START_SEC_VAR_NO_INIT_QM_16
#undef BSW_START_SEC_VAR_NO_INIT_QM_32
#undef MCAL_START_SEC_VAR_NO_INIT_QM
#undef MCAL_START_SEC_VAR_NO_INIT_QM_UNSPECIFIED
#undef MCAL_START_SEC_VAR_NO_INIT_QM_8
#undef MCAL_START_SEC_VAR_NO_INIT_QM_16
#undef MCAL_START_SEC_VAR_NO_INIT_QM_32
#undef RTE_START_SEC_VAR_NO_INIT_QM
#undef RTE_START_SEC_VAR_NO_INIT_QM_UNSPECIFIED
#undef RTE_START_SEC_VAR_NO_INIT_QM_8
#undef RTE_START_SEC_VAR_NO_INIT_QM_16
#undef RTE_START_SEC_VAR_NO_INIT_QM_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".autosar_noinit_qm"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_noinit_qm" awc
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .autosar_noinit_qm
#endif

#elif defined(STOP_SEC_VAR_NO_INIT_QM) || \
    defined(STOP_SEC_VAR_NO_INIT_QM_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_NO_INIT_QM_8) || \
    defined(STOP_SEC_VAR_NO_INIT_QM_16) || \
    defined(STOP_SEC_VAR_NO_INIT_QM_32) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_QM) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_QM_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_QM_8) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_QM_16) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_QM_32) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_QM) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_QM_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_QM_8) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_QM_16) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_QM_32) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_QM) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_QM_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_QM_8) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_QM_16) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_QM_32) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_QM) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_QM_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_QM_8) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_QM_16) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_QM_32)
#undef STOP_SEC_VAR_NO_INIT_QM
#undef STOP_SEC_VAR_NO_INIT_QM_UNSPECIFIED
#undef STOP_SEC_VAR_NO_INIT_QM_8
#undef STOP_SEC_VAR_NO_INIT_QM_16
#undef STOP_SEC_VAR_NO_INIT_QM_32
#undef SWC_STOP_SEC_VAR_NO_INIT_QM
#undef SWC_STOP_SEC_VAR_NO_INIT_QM_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_NO_INIT_QM_8
#undef SWC_STOP_SEC_VAR_NO_INIT_QM_16
#undef SWC_STOP_SEC_VAR_NO_INIT_QM_32
#undef BSW_STOP_SEC_VAR_NO_INIT_QM
#undef BSW_STOP_SEC_VAR_NO_INIT_QM_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_NO_INIT_QM_8
#undef BSW_STOP_SEC_VAR_NO_INIT_QM_16
#undef BSW_STOP_SEC_VAR_NO_INIT_QM_32
#undef MCAL_STOP_SEC_VAR_NO_INIT_QM
#undef MCAL_STOP_SEC_VAR_NO_INIT_QM_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_NO_INIT_QM_8
#undef MCAL_STOP_SEC_VAR_NO_INIT_QM_16
#undef MCAL_STOP_SEC_VAR_NO_INIT_QM_32
#undef RTE_STOP_SEC_VAR_NO_INIT_QM
#undef RTE_STOP_SEC_VAR_NO_INIT_QM_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_NO_INIT_QM_8
#undef RTE_STOP_SEC_VAR_NO_INIT_QM_16
#undef RTE_STOP_SEC_VAR_NO_INIT_QM_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition ASIL_A code section (.autosar_code_asil_a)
 * ========================================================================= */
#elif defined(START_SEC_CODE_ASIL_A) || defined(SWC_START_SEC_CODE_ASIL_A) || \
    defined(BSW_START_SEC_CODE_ASIL_A) || \
    defined(MCAL_START_SEC_CODE_ASIL_A) || defined(RTE_START_SEC_CODE_ASIL_A)
#undef START_SEC_CODE_ASIL_A
#undef SWC_START_SEC_CODE_ASIL_A
#undef BSW_START_SEC_CODE_ASIL_A
#undef MCAL_START_SEC_CODE_ASIL_A
#undef RTE_START_SEC_CODE_ASIL_A
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code ".autosar_code_asil_a"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_code_asil_a" ax
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text .autosar_code_asil_a
#endif

#elif defined(STOP_SEC_CODE_ASIL_A) || defined(SWC_STOP_SEC_CODE_ASIL_A) || \
    defined(BSW_STOP_SEC_CODE_ASIL_A) || \
    defined(MCAL_STOP_SEC_CODE_ASIL_A) || defined(RTE_STOP_SEC_CODE_ASIL_A)
#undef STOP_SEC_CODE_ASIL_A
#undef SWC_STOP_SEC_CODE_ASIL_A
#undef BSW_STOP_SEC_CODE_ASIL_A
#undef MCAL_STOP_SEC_CODE_ASIL_A
#undef RTE_STOP_SEC_CODE_ASIL_A
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text default
#endif

/* =========================================================================
 * MPU safety partition ASIL_A const section (.autosar_const_asil_a)
 * ========================================================================= */
#elif defined(START_SEC_CONST_ASIL_A) || \
    defined(START_SEC_CONST_ASIL_A_UNSPECIFIED) || \
    defined(START_SEC_CONST_ASIL_A_8) || \
    defined(START_SEC_CONST_ASIL_A_16) || \
    defined(START_SEC_CONST_ASIL_A_32) || \
    defined(SWC_START_SEC_CONST_ASIL_A) || \
    defined(SWC_START_SEC_CONST_ASIL_A_UNSPECIFIED) || \
    defined(SWC_START_SEC_CONST_ASIL_A_8) || \
    defined(SWC_START_SEC_CONST_ASIL_A_16) || \
    defined(SWC_START_SEC_CONST_ASIL_A_32) || \
    defined(BSW_START_SEC_CONST_ASIL_A) || \
    defined(BSW_START_SEC_CONST_ASIL_A_UNSPECIFIED) || \
    defined(BSW_START_SEC_CONST_ASIL_A_8) || \
    defined(BSW_START_SEC_CONST_ASIL_A_16) || \
    defined(BSW_START_SEC_CONST_ASIL_A_32) || \
    defined(MCAL_START_SEC_CONST_ASIL_A) || \
    defined(MCAL_START_SEC_CONST_ASIL_A_UNSPECIFIED) || \
    defined(MCAL_START_SEC_CONST_ASIL_A_8) || \
    defined(MCAL_START_SEC_CONST_ASIL_A_16) || \
    defined(MCAL_START_SEC_CONST_ASIL_A_32) || \
    defined(RTE_START_SEC_CONST_ASIL_A) || \
    defined(RTE_START_SEC_CONST_ASIL_A_UNSPECIFIED) || \
    defined(RTE_START_SEC_CONST_ASIL_A_8) || \
    defined(RTE_START_SEC_CONST_ASIL_A_16) || \
    defined(RTE_START_SEC_CONST_ASIL_A_32)
#undef START_SEC_CONST_ASIL_A
#undef START_SEC_CONST_ASIL_A_UNSPECIFIED
#undef START_SEC_CONST_ASIL_A_8
#undef START_SEC_CONST_ASIL_A_16
#undef START_SEC_CONST_ASIL_A_32
#undef SWC_START_SEC_CONST_ASIL_A
#undef SWC_START_SEC_CONST_ASIL_A_UNSPECIFIED
#undef SWC_START_SEC_CONST_ASIL_A_8
#undef SWC_START_SEC_CONST_ASIL_A_16
#undef SWC_START_SEC_CONST_ASIL_A_32
#undef BSW_START_SEC_CONST_ASIL_A
#undef BSW_START_SEC_CONST_ASIL_A_UNSPECIFIED
#undef BSW_START_SEC_CONST_ASIL_A_8
#undef BSW_START_SEC_CONST_ASIL_A_16
#undef BSW_START_SEC_CONST_ASIL_A_32
#undef MCAL_START_SEC_CONST_ASIL_A
#undef MCAL_START_SEC_CONST_ASIL_A_UNSPECIFIED
#undef MCAL_START_SEC_CONST_ASIL_A_8
#undef MCAL_START_SEC_CONST_ASIL_A_16
#undef MCAL_START_SEC_CONST_ASIL_A_32
#undef RTE_START_SEC_CONST_ASIL_A
#undef RTE_START_SEC_CONST_ASIL_A_UNSPECIFIED
#undef RTE_START_SEC_CONST_ASIL_A_8
#undef RTE_START_SEC_CONST_ASIL_A_16
#undef RTE_START_SEC_CONST_ASIL_A_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farrom ".autosar_const_asil_a"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_const_asil_a" a
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section const ".autosar_const_asil_a"
#endif

#elif defined(STOP_SEC_CONST_ASIL_A) || \
    defined(STOP_SEC_CONST_ASIL_A_UNSPECIFIED) || \
    defined(STOP_SEC_CONST_ASIL_A_8) || defined(STOP_SEC_CONST_ASIL_A_16) || \
    defined(STOP_SEC_CONST_ASIL_A_32) || \
    defined(SWC_STOP_SEC_CONST_ASIL_A) || \
    defined(SWC_STOP_SEC_CONST_ASIL_A_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_CONST_ASIL_A_8) || \
    defined(SWC_STOP_SEC_CONST_ASIL_A_16) || \
    defined(SWC_STOP_SEC_CONST_ASIL_A_32) || \
    defined(BSW_STOP_SEC_CONST_ASIL_A) || \
    defined(BSW_STOP_SEC_CONST_ASIL_A_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_CONST_ASIL_A_8) || \
    defined(BSW_STOP_SEC_CONST_ASIL_A_16) || \
    defined(BSW_STOP_SEC_CONST_ASIL_A_32) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_A) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_A_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_A_8) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_A_16) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_A_32) || \
    defined(RTE_STOP_SEC_CONST_ASIL_A) || \
    defined(RTE_STOP_SEC_CONST_ASIL_A_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_CONST_ASIL_A_8) || \
    defined(RTE_STOP_SEC_CONST_ASIL_A_16) || \
    defined(RTE_STOP_SEC_CONST_ASIL_A_32)
#undef STOP_SEC_CONST_ASIL_A
#undef STOP_SEC_CONST_ASIL_A_UNSPECIFIED
#undef STOP_SEC_CONST_ASIL_A_8
#undef STOP_SEC_CONST_ASIL_A_16
#undef STOP_SEC_CONST_ASIL_A_32
#undef SWC_STOP_SEC_CONST_ASIL_A
#undef SWC_STOP_SEC_CONST_ASIL_A_UNSPECIFIED
#undef SWC_STOP_SEC_CONST_ASIL_A_8
#undef SWC_STOP_SEC_CONST_ASIL_A_16
#undef SWC_STOP_SEC_CONST_ASIL_A_32
#undef BSW_STOP_SEC_CONST_ASIL_A
#undef BSW_STOP_SEC_CONST_ASIL_A_UNSPECIFIED
#undef BSW_STOP_SEC_CONST_ASIL_A_8
#undef BSW_STOP_SEC_CONST_ASIL_A_16
#undef BSW_STOP_SEC_CONST_ASIL_A_32
#undef MCAL_STOP_SEC_CONST_ASIL_A
#undef MCAL_STOP_SEC_CONST_ASIL_A_UNSPECIFIED
#undef MCAL_STOP_SEC_CONST_ASIL_A_8
#undef MCAL_STOP_SEC_CONST_ASIL_A_16
#undef MCAL_STOP_SEC_CONST_ASIL_A_32
#undef RTE_STOP_SEC_CONST_ASIL_A
#undef RTE_STOP_SEC_CONST_ASIL_A_UNSPECIFIED
#undef RTE_STOP_SEC_CONST_ASIL_A_8
#undef RTE_STOP_SEC_CONST_ASIL_A_16
#undef RTE_STOP_SEC_CONST_ASIL_A_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition ASIL_A initialized data section (.autosar_data_asil_a)
 * ========================================================================= */
#elif defined(START_SEC_VAR_INIT_ASIL_A) || \
    defined(START_SEC_VAR_INIT_ASIL_A_UNSPECIFIED) || \
    defined(START_SEC_VAR_INIT_ASIL_A_8) || \
    defined(START_SEC_VAR_INIT_ASIL_A_16) || \
    defined(START_SEC_VAR_INIT_ASIL_A_32) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_A) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_A_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_A_8) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_A_16) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_A_32) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_A) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_A_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_A_8) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_A_16) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_A_32) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_A) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_A_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_A_8) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_A_16) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_A_32) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_A) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_A_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_A_8) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_A_16) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_A_32)
#undef START_SEC_VAR_INIT_ASIL_A
#undef START_SEC_VAR_INIT_ASIL_A_UNSPECIFIED
#undef START_SEC_VAR_INIT_ASIL_A_8
#undef START_SEC_VAR_INIT_ASIL_A_16
#undef START_SEC_VAR_INIT_ASIL_A_32
#undef SWC_START_SEC_VAR_INIT_ASIL_A
#undef SWC_START_SEC_VAR_INIT_ASIL_A_UNSPECIFIED
#undef SWC_START_SEC_VAR_INIT_ASIL_A_8
#undef SWC_START_SEC_VAR_INIT_ASIL_A_16
#undef SWC_START_SEC_VAR_INIT_ASIL_A_32
#undef BSW_START_SEC_VAR_INIT_ASIL_A
#undef BSW_START_SEC_VAR_INIT_ASIL_A_UNSPECIFIED
#undef BSW_START_SEC_VAR_INIT_ASIL_A_8
#undef BSW_START_SEC_VAR_INIT_ASIL_A_16
#undef BSW_START_SEC_VAR_INIT_ASIL_A_32
#undef MCAL_START_SEC_VAR_INIT_ASIL_A
#undef MCAL_START_SEC_VAR_INIT_ASIL_A_UNSPECIFIED
#undef MCAL_START_SEC_VAR_INIT_ASIL_A_8
#undef MCAL_START_SEC_VAR_INIT_ASIL_A_16
#undef MCAL_START_SEC_VAR_INIT_ASIL_A_32
#undef RTE_START_SEC_VAR_INIT_ASIL_A
#undef RTE_START_SEC_VAR_INIT_ASIL_A_UNSPECIFIED
#undef RTE_START_SEC_VAR_INIT_ASIL_A_8
#undef RTE_START_SEC_VAR_INIT_ASIL_A_16
#undef RTE_START_SEC_VAR_INIT_ASIL_A_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section fardata ".autosar_data_asil_a"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_data_asil_a" aw
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section data .autosar_data_asil_a
#endif

#elif defined(STOP_SEC_VAR_INIT_ASIL_A) || \
    defined(STOP_SEC_VAR_INIT_ASIL_A_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_INIT_ASIL_A_8) || \
    defined(STOP_SEC_VAR_INIT_ASIL_A_16) || \
    defined(STOP_SEC_VAR_INIT_ASIL_A_32) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_A) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_A_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_A_8) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_A_16) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_A_32) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_A) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_A_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_A_8) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_A_16) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_A_32) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_A) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_A_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_A_8) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_A_16) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_A_32) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_A) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_A_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_A_8) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_A_16) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_A_32)
#undef STOP_SEC_VAR_INIT_ASIL_A
#undef STOP_SEC_VAR_INIT_ASIL_A_UNSPECIFIED
#undef STOP_SEC_VAR_INIT_ASIL_A_8
#undef STOP_SEC_VAR_INIT_ASIL_A_16
#undef STOP_SEC_VAR_INIT_ASIL_A_32
#undef SWC_STOP_SEC_VAR_INIT_ASIL_A
#undef SWC_STOP_SEC_VAR_INIT_ASIL_A_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_INIT_ASIL_A_8
#undef SWC_STOP_SEC_VAR_INIT_ASIL_A_16
#undef SWC_STOP_SEC_VAR_INIT_ASIL_A_32
#undef BSW_STOP_SEC_VAR_INIT_ASIL_A
#undef BSW_STOP_SEC_VAR_INIT_ASIL_A_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_INIT_ASIL_A_8
#undef BSW_STOP_SEC_VAR_INIT_ASIL_A_16
#undef BSW_STOP_SEC_VAR_INIT_ASIL_A_32
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_A
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_A_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_A_8
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_A_16
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_A_32
#undef RTE_STOP_SEC_VAR_INIT_ASIL_A
#undef RTE_STOP_SEC_VAR_INIT_ASIL_A_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_INIT_ASIL_A_8
#undef RTE_STOP_SEC_VAR_INIT_ASIL_A_16
#undef RTE_STOP_SEC_VAR_INIT_ASIL_A_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition ASIL_A cleared BSS section (.autosar_bss_asil_a)
 * ========================================================================= */
#elif defined(START_SEC_VAR_CLEARED_ASIL_A) || \
    defined(START_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED) || \
    defined(START_SEC_VAR_CLEARED_ASIL_A_8) || \
    defined(START_SEC_VAR_CLEARED_ASIL_A_16) || \
    defined(START_SEC_VAR_CLEARED_ASIL_A_32) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_A) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_A_8) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_A_16) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_A_32) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_A) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_A_8) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_A_16) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_A_32) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_A) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_A_8) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_A_16) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_A_32) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_A) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_A_8) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_A_16) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_A_32)
#undef START_SEC_VAR_CLEARED_ASIL_A
#undef START_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED
#undef START_SEC_VAR_CLEARED_ASIL_A_8
#undef START_SEC_VAR_CLEARED_ASIL_A_16
#undef START_SEC_VAR_CLEARED_ASIL_A_32
#undef SWC_START_SEC_VAR_CLEARED_ASIL_A
#undef SWC_START_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED
#undef SWC_START_SEC_VAR_CLEARED_ASIL_A_8
#undef SWC_START_SEC_VAR_CLEARED_ASIL_A_16
#undef SWC_START_SEC_VAR_CLEARED_ASIL_A_32
#undef BSW_START_SEC_VAR_CLEARED_ASIL_A
#undef BSW_START_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED
#undef BSW_START_SEC_VAR_CLEARED_ASIL_A_8
#undef BSW_START_SEC_VAR_CLEARED_ASIL_A_16
#undef BSW_START_SEC_VAR_CLEARED_ASIL_A_32
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_A
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_A_8
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_A_16
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_A_32
#undef RTE_START_SEC_VAR_CLEARED_ASIL_A
#undef RTE_START_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED
#undef RTE_START_SEC_VAR_CLEARED_ASIL_A_8
#undef RTE_START_SEC_VAR_CLEARED_ASIL_A_16
#undef RTE_START_SEC_VAR_CLEARED_ASIL_A_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".autosar_bss_asil_a"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_bss_asil_a" awB
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .autosar_bss_asil_a
#endif

#elif defined(STOP_SEC_VAR_CLEARED_ASIL_A) || \
    defined(STOP_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_CLEARED_ASIL_A_8) || \
    defined(STOP_SEC_VAR_CLEARED_ASIL_A_16) || \
    defined(STOP_SEC_VAR_CLEARED_ASIL_A_32) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_A) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_A_8) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_A_16) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_A_32) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_A) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_A_8) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_A_16) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_A_32) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_A) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_A_8) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_A_16) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_A_32) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_A) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_A_8) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_A_16) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_A_32)
#undef STOP_SEC_VAR_CLEARED_ASIL_A
#undef STOP_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED
#undef STOP_SEC_VAR_CLEARED_ASIL_A_8
#undef STOP_SEC_VAR_CLEARED_ASIL_A_16
#undef STOP_SEC_VAR_CLEARED_ASIL_A_32
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_A
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_A_8
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_A_16
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_A_32
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_A
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_A_8
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_A_16
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_A_32
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_A
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_A_8
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_A_16
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_A_32
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_A
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_A_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_A_8
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_A_16
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_A_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition ASIL_A no-init section (.autosar_noinit_asil_a)
 * ========================================================================= */
#elif defined(START_SEC_VAR_NO_INIT_ASIL_A) || \
    defined(START_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED) || \
    defined(START_SEC_VAR_NO_INIT_ASIL_A_8) || \
    defined(START_SEC_VAR_NO_INIT_ASIL_A_16) || \
    defined(START_SEC_VAR_NO_INIT_ASIL_A_32) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_A) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_A_8) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_A_16) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_A_32) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_A) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_A_8) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_A_16) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_A_32) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_A) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_A_8) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_A_16) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_A_32) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_A) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_A_8) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_A_16) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_A_32)
#undef START_SEC_VAR_NO_INIT_ASIL_A
#undef START_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED
#undef START_SEC_VAR_NO_INIT_ASIL_A_8
#undef START_SEC_VAR_NO_INIT_ASIL_A_16
#undef START_SEC_VAR_NO_INIT_ASIL_A_32
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_A
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_A_8
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_A_16
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_A_32
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_A
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_A_8
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_A_16
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_A_32
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_A
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_A_8
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_A_16
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_A_32
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_A
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_A_8
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_A_16
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_A_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".autosar_noinit_asil_a"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_noinit_asil_a" awc
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .autosar_noinit_asil_a
#endif

#elif defined(STOP_SEC_VAR_NO_INIT_ASIL_A) || \
    defined(STOP_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_NO_INIT_ASIL_A_8) || \
    defined(STOP_SEC_VAR_NO_INIT_ASIL_A_16) || \
    defined(STOP_SEC_VAR_NO_INIT_ASIL_A_32) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_A) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_A_8) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_A_16) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_A_32) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_A) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_A_8) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_A_16) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_A_32) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_A) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_A_8) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_A_16) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_A_32) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_A) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_A_8) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_A_16) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_A_32)
#undef STOP_SEC_VAR_NO_INIT_ASIL_A
#undef STOP_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED
#undef STOP_SEC_VAR_NO_INIT_ASIL_A_8
#undef STOP_SEC_VAR_NO_INIT_ASIL_A_16
#undef STOP_SEC_VAR_NO_INIT_ASIL_A_32
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_A
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_A_8
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_A_16
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_A_32
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_A
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_A_8
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_A_16
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_A_32
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_A
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_A_8
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_A_16
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_A_32
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_A
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_A_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_A_8
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_A_16
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_A_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition ASIL_B code section (.autosar_code_asil_b)
 * ========================================================================= */
#elif defined(START_SEC_CODE_ASIL_B) || defined(SWC_START_SEC_CODE_ASIL_B) || \
    defined(BSW_START_SEC_CODE_ASIL_B) || \
    defined(MCAL_START_SEC_CODE_ASIL_B) || defined(RTE_START_SEC_CODE_ASIL_B)
#undef START_SEC_CODE_ASIL_B
#undef SWC_START_SEC_CODE_ASIL_B
#undef BSW_START_SEC_CODE_ASIL_B
#undef MCAL_START_SEC_CODE_ASIL_B
#undef RTE_START_SEC_CODE_ASIL_B
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code ".autosar_code_asil_b"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_code_asil_b" ax
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text .autosar_code_asil_b
#endif

#elif defined(STOP_SEC_CODE_ASIL_B) || defined(SWC_STOP_SEC_CODE_ASIL_B) || \
    defined(BSW_STOP_SEC_CODE_ASIL_B) || \
    defined(MCAL_STOP_SEC_CODE_ASIL_B) || defined(RTE_STOP_SEC_CODE_ASIL_B)
#undef STOP_SEC_CODE_ASIL_B
#undef SWC_STOP_SEC_CODE_ASIL_B
#undef BSW_STOP_SEC_CODE_ASIL_B
#undef MCAL_STOP_SEC_CODE_ASIL_B
#undef RTE_STOP_SEC_CODE_ASIL_B
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text default
#endif

/* =========================================================================
 * MPU safety partition ASIL_B const section (.autosar_const_asil_b)
 * ========================================================================= */
#elif defined(START_SEC_CONST_ASIL_B) || \
    defined(START_SEC_CONST_ASIL_B_UNSPECIFIED) || \
    defined(START_SEC_CONST_ASIL_B_8) || \
    defined(START_SEC_CONST_ASIL_B_16) || \
    defined(START_SEC_CONST_ASIL_B_32) || \
    defined(SWC_START_SEC_CONST_ASIL_B) || \
    defined(SWC_START_SEC_CONST_ASIL_B_UNSPECIFIED) || \
    defined(SWC_START_SEC_CONST_ASIL_B_8) || \
    defined(SWC_START_SEC_CONST_ASIL_B_16) || \
    defined(SWC_START_SEC_CONST_ASIL_B_32) || \
    defined(BSW_START_SEC_CONST_ASIL_B) || \
    defined(BSW_START_SEC_CONST_ASIL_B_UNSPECIFIED) || \
    defined(BSW_START_SEC_CONST_ASIL_B_8) || \
    defined(BSW_START_SEC_CONST_ASIL_B_16) || \
    defined(BSW_START_SEC_CONST_ASIL_B_32) || \
    defined(MCAL_START_SEC_CONST_ASIL_B) || \
    defined(MCAL_START_SEC_CONST_ASIL_B_UNSPECIFIED) || \
    defined(MCAL_START_SEC_CONST_ASIL_B_8) || \
    defined(MCAL_START_SEC_CONST_ASIL_B_16) || \
    defined(MCAL_START_SEC_CONST_ASIL_B_32) || \
    defined(RTE_START_SEC_CONST_ASIL_B) || \
    defined(RTE_START_SEC_CONST_ASIL_B_UNSPECIFIED) || \
    defined(RTE_START_SEC_CONST_ASIL_B_8) || \
    defined(RTE_START_SEC_CONST_ASIL_B_16) || \
    defined(RTE_START_SEC_CONST_ASIL_B_32)
#undef START_SEC_CONST_ASIL_B
#undef START_SEC_CONST_ASIL_B_UNSPECIFIED
#undef START_SEC_CONST_ASIL_B_8
#undef START_SEC_CONST_ASIL_B_16
#undef START_SEC_CONST_ASIL_B_32
#undef SWC_START_SEC_CONST_ASIL_B
#undef SWC_START_SEC_CONST_ASIL_B_UNSPECIFIED
#undef SWC_START_SEC_CONST_ASIL_B_8
#undef SWC_START_SEC_CONST_ASIL_B_16
#undef SWC_START_SEC_CONST_ASIL_B_32
#undef BSW_START_SEC_CONST_ASIL_B
#undef BSW_START_SEC_CONST_ASIL_B_UNSPECIFIED
#undef BSW_START_SEC_CONST_ASIL_B_8
#undef BSW_START_SEC_CONST_ASIL_B_16
#undef BSW_START_SEC_CONST_ASIL_B_32
#undef MCAL_START_SEC_CONST_ASIL_B
#undef MCAL_START_SEC_CONST_ASIL_B_UNSPECIFIED
#undef MCAL_START_SEC_CONST_ASIL_B_8
#undef MCAL_START_SEC_CONST_ASIL_B_16
#undef MCAL_START_SEC_CONST_ASIL_B_32
#undef RTE_START_SEC_CONST_ASIL_B
#undef RTE_START_SEC_CONST_ASIL_B_UNSPECIFIED
#undef RTE_START_SEC_CONST_ASIL_B_8
#undef RTE_START_SEC_CONST_ASIL_B_16
#undef RTE_START_SEC_CONST_ASIL_B_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farrom ".autosar_const_asil_b"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_const_asil_b" a
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section const ".autosar_const_asil_b"
#endif

#elif defined(STOP_SEC_CONST_ASIL_B) || \
    defined(STOP_SEC_CONST_ASIL_B_UNSPECIFIED) || \
    defined(STOP_SEC_CONST_ASIL_B_8) || defined(STOP_SEC_CONST_ASIL_B_16) || \
    defined(STOP_SEC_CONST_ASIL_B_32) || \
    defined(SWC_STOP_SEC_CONST_ASIL_B) || \
    defined(SWC_STOP_SEC_CONST_ASIL_B_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_CONST_ASIL_B_8) || \
    defined(SWC_STOP_SEC_CONST_ASIL_B_16) || \
    defined(SWC_STOP_SEC_CONST_ASIL_B_32) || \
    defined(BSW_STOP_SEC_CONST_ASIL_B) || \
    defined(BSW_STOP_SEC_CONST_ASIL_B_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_CONST_ASIL_B_8) || \
    defined(BSW_STOP_SEC_CONST_ASIL_B_16) || \
    defined(BSW_STOP_SEC_CONST_ASIL_B_32) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_B) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_B_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_B_8) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_B_16) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_B_32) || \
    defined(RTE_STOP_SEC_CONST_ASIL_B) || \
    defined(RTE_STOP_SEC_CONST_ASIL_B_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_CONST_ASIL_B_8) || \
    defined(RTE_STOP_SEC_CONST_ASIL_B_16) || \
    defined(RTE_STOP_SEC_CONST_ASIL_B_32)
#undef STOP_SEC_CONST_ASIL_B
#undef STOP_SEC_CONST_ASIL_B_UNSPECIFIED
#undef STOP_SEC_CONST_ASIL_B_8
#undef STOP_SEC_CONST_ASIL_B_16
#undef STOP_SEC_CONST_ASIL_B_32
#undef SWC_STOP_SEC_CONST_ASIL_B
#undef SWC_STOP_SEC_CONST_ASIL_B_UNSPECIFIED
#undef SWC_STOP_SEC_CONST_ASIL_B_8
#undef SWC_STOP_SEC_CONST_ASIL_B_16
#undef SWC_STOP_SEC_CONST_ASIL_B_32
#undef BSW_STOP_SEC_CONST_ASIL_B
#undef BSW_STOP_SEC_CONST_ASIL_B_UNSPECIFIED
#undef BSW_STOP_SEC_CONST_ASIL_B_8
#undef BSW_STOP_SEC_CONST_ASIL_B_16
#undef BSW_STOP_SEC_CONST_ASIL_B_32
#undef MCAL_STOP_SEC_CONST_ASIL_B
#undef MCAL_STOP_SEC_CONST_ASIL_B_UNSPECIFIED
#undef MCAL_STOP_SEC_CONST_ASIL_B_8
#undef MCAL_STOP_SEC_CONST_ASIL_B_16
#undef MCAL_STOP_SEC_CONST_ASIL_B_32
#undef RTE_STOP_SEC_CONST_ASIL_B
#undef RTE_STOP_SEC_CONST_ASIL_B_UNSPECIFIED
#undef RTE_STOP_SEC_CONST_ASIL_B_8
#undef RTE_STOP_SEC_CONST_ASIL_B_16
#undef RTE_STOP_SEC_CONST_ASIL_B_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition ASIL_B initialized data section (.autosar_data_asil_b)
 * ========================================================================= */
#elif defined(START_SEC_VAR_INIT_ASIL_B) || \
    defined(START_SEC_VAR_INIT_ASIL_B_UNSPECIFIED) || \
    defined(START_SEC_VAR_INIT_ASIL_B_8) || \
    defined(START_SEC_VAR_INIT_ASIL_B_16) || \
    defined(START_SEC_VAR_INIT_ASIL_B_32) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_B) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_B_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_B_8) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_B_16) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_B_32) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_B) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_B_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_B_8) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_B_16) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_B_32) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_B) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_B_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_B_8) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_B_16) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_B_32) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_B) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_B_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_B_8) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_B_16) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_B_32)
#undef START_SEC_VAR_INIT_ASIL_B
#undef START_SEC_VAR_INIT_ASIL_B_UNSPECIFIED
#undef START_SEC_VAR_INIT_ASIL_B_8
#undef START_SEC_VAR_INIT_ASIL_B_16
#undef START_SEC_VAR_INIT_ASIL_B_32
#undef SWC_START_SEC_VAR_INIT_ASIL_B
#undef SWC_START_SEC_VAR_INIT_ASIL_B_UNSPECIFIED
#undef SWC_START_SEC_VAR_INIT_ASIL_B_8
#undef SWC_START_SEC_VAR_INIT_ASIL_B_16
#undef SWC_START_SEC_VAR_INIT_ASIL_B_32
#undef BSW_START_SEC_VAR_INIT_ASIL_B
#undef BSW_START_SEC_VAR_INIT_ASIL_B_UNSPECIFIED
#undef BSW_START_SEC_VAR_INIT_ASIL_B_8
#undef BSW_START_SEC_VAR_INIT_ASIL_B_16
#undef BSW_START_SEC_VAR_INIT_ASIL_B_32
#undef MCAL_START_SEC_VAR_INIT_ASIL_B
#undef MCAL_START_SEC_VAR_INIT_ASIL_B_UNSPECIFIED
#undef MCAL_START_SEC_VAR_INIT_ASIL_B_8
#undef MCAL_START_SEC_VAR_INIT_ASIL_B_16
#undef MCAL_START_SEC_VAR_INIT_ASIL_B_32
#undef RTE_START_SEC_VAR_INIT_ASIL_B
#undef RTE_START_SEC_VAR_INIT_ASIL_B_UNSPECIFIED
#undef RTE_START_SEC_VAR_INIT_ASIL_B_8
#undef RTE_START_SEC_VAR_INIT_ASIL_B_16
#undef RTE_START_SEC_VAR_INIT_ASIL_B_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section fardata ".autosar_data_asil_b"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_data_asil_b" aw
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section data .autosar_data_asil_b
#endif

#elif defined(STOP_SEC_VAR_INIT_ASIL_B) || \
    defined(STOP_SEC_VAR_INIT_ASIL_B_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_INIT_ASIL_B_8) || \
    defined(STOP_SEC_VAR_INIT_ASIL_B_16) || \
    defined(STOP_SEC_VAR_INIT_ASIL_B_32) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_B) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_B_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_B_8) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_B_16) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_B_32) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_B) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_B_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_B_8) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_B_16) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_B_32) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_B) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_B_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_B_8) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_B_16) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_B_32) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_B) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_B_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_B_8) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_B_16) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_B_32)
#undef STOP_SEC_VAR_INIT_ASIL_B
#undef STOP_SEC_VAR_INIT_ASIL_B_UNSPECIFIED
#undef STOP_SEC_VAR_INIT_ASIL_B_8
#undef STOP_SEC_VAR_INIT_ASIL_B_16
#undef STOP_SEC_VAR_INIT_ASIL_B_32
#undef SWC_STOP_SEC_VAR_INIT_ASIL_B
#undef SWC_STOP_SEC_VAR_INIT_ASIL_B_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_INIT_ASIL_B_8
#undef SWC_STOP_SEC_VAR_INIT_ASIL_B_16
#undef SWC_STOP_SEC_VAR_INIT_ASIL_B_32
#undef BSW_STOP_SEC_VAR_INIT_ASIL_B
#undef BSW_STOP_SEC_VAR_INIT_ASIL_B_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_INIT_ASIL_B_8
#undef BSW_STOP_SEC_VAR_INIT_ASIL_B_16
#undef BSW_STOP_SEC_VAR_INIT_ASIL_B_32
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_B
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_B_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_B_8
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_B_16
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_B_32
#undef RTE_STOP_SEC_VAR_INIT_ASIL_B
#undef RTE_STOP_SEC_VAR_INIT_ASIL_B_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_INIT_ASIL_B_8
#undef RTE_STOP_SEC_VAR_INIT_ASIL_B_16
#undef RTE_STOP_SEC_VAR_INIT_ASIL_B_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition ASIL_B cleared BSS section (.autosar_bss_asil_b)
 * ========================================================================= */
#elif defined(START_SEC_VAR_CLEARED_ASIL_B) || \
    defined(START_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED) || \
    defined(START_SEC_VAR_CLEARED_ASIL_B_8) || \
    defined(START_SEC_VAR_CLEARED_ASIL_B_16) || \
    defined(START_SEC_VAR_CLEARED_ASIL_B_32) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_B) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_B_8) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_B_16) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_B_32) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_B) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_B_8) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_B_16) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_B_32) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_B) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_B_8) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_B_16) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_B_32) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_B) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_B_8) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_B_16) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_B_32)
#undef START_SEC_VAR_CLEARED_ASIL_B
#undef START_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED
#undef START_SEC_VAR_CLEARED_ASIL_B_8
#undef START_SEC_VAR_CLEARED_ASIL_B_16
#undef START_SEC_VAR_CLEARED_ASIL_B_32
#undef SWC_START_SEC_VAR_CLEARED_ASIL_B
#undef SWC_START_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED
#undef SWC_START_SEC_VAR_CLEARED_ASIL_B_8
#undef SWC_START_SEC_VAR_CLEARED_ASIL_B_16
#undef SWC_START_SEC_VAR_CLEARED_ASIL_B_32
#undef BSW_START_SEC_VAR_CLEARED_ASIL_B
#undef BSW_START_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED
#undef BSW_START_SEC_VAR_CLEARED_ASIL_B_8
#undef BSW_START_SEC_VAR_CLEARED_ASIL_B_16
#undef BSW_START_SEC_VAR_CLEARED_ASIL_B_32
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_B
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_B_8
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_B_16
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_B_32
#undef RTE_START_SEC_VAR_CLEARED_ASIL_B
#undef RTE_START_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED
#undef RTE_START_SEC_VAR_CLEARED_ASIL_B_8
#undef RTE_START_SEC_VAR_CLEARED_ASIL_B_16
#undef RTE_START_SEC_VAR_CLEARED_ASIL_B_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".autosar_bss_asil_b"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_bss_asil_b" awB
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .autosar_bss_asil_b
#endif

#elif defined(STOP_SEC_VAR_CLEARED_ASIL_B) || \
    defined(STOP_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_CLEARED_ASIL_B_8) || \
    defined(STOP_SEC_VAR_CLEARED_ASIL_B_16) || \
    defined(STOP_SEC_VAR_CLEARED_ASIL_B_32) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_B) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_B_8) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_B_16) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_B_32) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_B) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_B_8) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_B_16) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_B_32) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_B) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_B_8) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_B_16) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_B_32) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_B) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_B_8) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_B_16) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_B_32)
#undef STOP_SEC_VAR_CLEARED_ASIL_B
#undef STOP_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED
#undef STOP_SEC_VAR_CLEARED_ASIL_B_8
#undef STOP_SEC_VAR_CLEARED_ASIL_B_16
#undef STOP_SEC_VAR_CLEARED_ASIL_B_32
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_B
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_B_8
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_B_16
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_B_32
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_B
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_B_8
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_B_16
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_B_32
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_B
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_B_8
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_B_16
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_B_32
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_B
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_B_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_B_8
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_B_16
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_B_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition ASIL_B no-init section (.autosar_noinit_asil_b)
 * ========================================================================= */
#elif defined(START_SEC_VAR_NO_INIT_ASIL_B) || \
    defined(START_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED) || \
    defined(START_SEC_VAR_NO_INIT_ASIL_B_8) || \
    defined(START_SEC_VAR_NO_INIT_ASIL_B_16) || \
    defined(START_SEC_VAR_NO_INIT_ASIL_B_32) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_B) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_B_8) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_B_16) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_B_32) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_B) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_B_8) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_B_16) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_B_32) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_B) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_B_8) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_B_16) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_B_32) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_B) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_B_8) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_B_16) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_B_32)
#undef START_SEC_VAR_NO_INIT_ASIL_B
#undef START_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED
#undef START_SEC_VAR_NO_INIT_ASIL_B_8
#undef START_SEC_VAR_NO_INIT_ASIL_B_16
#undef START_SEC_VAR_NO_INIT_ASIL_B_32
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_B
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_B_8
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_B_16
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_B_32
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_B
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_B_8
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_B_16
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_B_32
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_B
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_B_8
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_B_16
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_B_32
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_B
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_B_8
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_B_16
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_B_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".autosar_noinit_asil_b"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_noinit_asil_b" awc
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .autosar_noinit_asil_b
#endif

#elif defined(STOP_SEC_VAR_NO_INIT_ASIL_B) || \
    defined(STOP_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_NO_INIT_ASIL_B_8) || \
    defined(STOP_SEC_VAR_NO_INIT_ASIL_B_16) || \
    defined(STOP_SEC_VAR_NO_INIT_ASIL_B_32) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_B) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_B_8) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_B_16) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_B_32) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_B) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_B_8) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_B_16) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_B_32) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_B) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_B_8) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_B_16) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_B_32) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_B) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_B_8) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_B_16) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_B_32)
#undef STOP_SEC_VAR_NO_INIT_ASIL_B
#undef STOP_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED
#undef STOP_SEC_VAR_NO_INIT_ASIL_B_8
#undef STOP_SEC_VAR_NO_INIT_ASIL_B_16
#undef STOP_SEC_VAR_NO_INIT_ASIL_B_32
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_B
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_B_8
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_B_16
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_B_32
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_B
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_B_8
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_B_16
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_B_32
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_B
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_B_8
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_B_16
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_B_32
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_B
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_B_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_B_8
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_B_16
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_B_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition ASIL_C code section (.autosar_code_asil_c)
 * ========================================================================= */
#elif defined(START_SEC_CODE_ASIL_C) || defined(SWC_START_SEC_CODE_ASIL_C) || \
    defined(BSW_START_SEC_CODE_ASIL_C) || \
    defined(MCAL_START_SEC_CODE_ASIL_C) || defined(RTE_START_SEC_CODE_ASIL_C)
#undef START_SEC_CODE_ASIL_C
#undef SWC_START_SEC_CODE_ASIL_C
#undef BSW_START_SEC_CODE_ASIL_C
#undef MCAL_START_SEC_CODE_ASIL_C
#undef RTE_START_SEC_CODE_ASIL_C
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code ".autosar_code_asil_c"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_code_asil_c" ax
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text .autosar_code_asil_c
#endif

#elif defined(STOP_SEC_CODE_ASIL_C) || defined(SWC_STOP_SEC_CODE_ASIL_C) || \
    defined(BSW_STOP_SEC_CODE_ASIL_C) || \
    defined(MCAL_STOP_SEC_CODE_ASIL_C) || defined(RTE_STOP_SEC_CODE_ASIL_C)
#undef STOP_SEC_CODE_ASIL_C
#undef SWC_STOP_SEC_CODE_ASIL_C
#undef BSW_STOP_SEC_CODE_ASIL_C
#undef MCAL_STOP_SEC_CODE_ASIL_C
#undef RTE_STOP_SEC_CODE_ASIL_C
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text default
#endif

/* =========================================================================
 * MPU safety partition ASIL_C const section (.autosar_const_asil_c)
 * ========================================================================= */
#elif defined(START_SEC_CONST_ASIL_C) || \
    defined(START_SEC_CONST_ASIL_C_UNSPECIFIED) || \
    defined(START_SEC_CONST_ASIL_C_8) || \
    defined(START_SEC_CONST_ASIL_C_16) || \
    defined(START_SEC_CONST_ASIL_C_32) || \
    defined(SWC_START_SEC_CONST_ASIL_C) || \
    defined(SWC_START_SEC_CONST_ASIL_C_UNSPECIFIED) || \
    defined(SWC_START_SEC_CONST_ASIL_C_8) || \
    defined(SWC_START_SEC_CONST_ASIL_C_16) || \
    defined(SWC_START_SEC_CONST_ASIL_C_32) || \
    defined(BSW_START_SEC_CONST_ASIL_C) || \
    defined(BSW_START_SEC_CONST_ASIL_C_UNSPECIFIED) || \
    defined(BSW_START_SEC_CONST_ASIL_C_8) || \
    defined(BSW_START_SEC_CONST_ASIL_C_16) || \
    defined(BSW_START_SEC_CONST_ASIL_C_32) || \
    defined(MCAL_START_SEC_CONST_ASIL_C) || \
    defined(MCAL_START_SEC_CONST_ASIL_C_UNSPECIFIED) || \
    defined(MCAL_START_SEC_CONST_ASIL_C_8) || \
    defined(MCAL_START_SEC_CONST_ASIL_C_16) || \
    defined(MCAL_START_SEC_CONST_ASIL_C_32) || \
    defined(RTE_START_SEC_CONST_ASIL_C) || \
    defined(RTE_START_SEC_CONST_ASIL_C_UNSPECIFIED) || \
    defined(RTE_START_SEC_CONST_ASIL_C_8) || \
    defined(RTE_START_SEC_CONST_ASIL_C_16) || \
    defined(RTE_START_SEC_CONST_ASIL_C_32)
#undef START_SEC_CONST_ASIL_C
#undef START_SEC_CONST_ASIL_C_UNSPECIFIED
#undef START_SEC_CONST_ASIL_C_8
#undef START_SEC_CONST_ASIL_C_16
#undef START_SEC_CONST_ASIL_C_32
#undef SWC_START_SEC_CONST_ASIL_C
#undef SWC_START_SEC_CONST_ASIL_C_UNSPECIFIED
#undef SWC_START_SEC_CONST_ASIL_C_8
#undef SWC_START_SEC_CONST_ASIL_C_16
#undef SWC_START_SEC_CONST_ASIL_C_32
#undef BSW_START_SEC_CONST_ASIL_C
#undef BSW_START_SEC_CONST_ASIL_C_UNSPECIFIED
#undef BSW_START_SEC_CONST_ASIL_C_8
#undef BSW_START_SEC_CONST_ASIL_C_16
#undef BSW_START_SEC_CONST_ASIL_C_32
#undef MCAL_START_SEC_CONST_ASIL_C
#undef MCAL_START_SEC_CONST_ASIL_C_UNSPECIFIED
#undef MCAL_START_SEC_CONST_ASIL_C_8
#undef MCAL_START_SEC_CONST_ASIL_C_16
#undef MCAL_START_SEC_CONST_ASIL_C_32
#undef RTE_START_SEC_CONST_ASIL_C
#undef RTE_START_SEC_CONST_ASIL_C_UNSPECIFIED
#undef RTE_START_SEC_CONST_ASIL_C_8
#undef RTE_START_SEC_CONST_ASIL_C_16
#undef RTE_START_SEC_CONST_ASIL_C_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farrom ".autosar_const_asil_c"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_const_asil_c" a
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section const ".autosar_const_asil_c"
#endif

#elif defined(STOP_SEC_CONST_ASIL_C) || \
    defined(STOP_SEC_CONST_ASIL_C_UNSPECIFIED) || \
    defined(STOP_SEC_CONST_ASIL_C_8) || defined(STOP_SEC_CONST_ASIL_C_16) || \
    defined(STOP_SEC_CONST_ASIL_C_32) || \
    defined(SWC_STOP_SEC_CONST_ASIL_C) || \
    defined(SWC_STOP_SEC_CONST_ASIL_C_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_CONST_ASIL_C_8) || \
    defined(SWC_STOP_SEC_CONST_ASIL_C_16) || \
    defined(SWC_STOP_SEC_CONST_ASIL_C_32) || \
    defined(BSW_STOP_SEC_CONST_ASIL_C) || \
    defined(BSW_STOP_SEC_CONST_ASIL_C_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_CONST_ASIL_C_8) || \
    defined(BSW_STOP_SEC_CONST_ASIL_C_16) || \
    defined(BSW_STOP_SEC_CONST_ASIL_C_32) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_C) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_C_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_C_8) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_C_16) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_C_32) || \
    defined(RTE_STOP_SEC_CONST_ASIL_C) || \
    defined(RTE_STOP_SEC_CONST_ASIL_C_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_CONST_ASIL_C_8) || \
    defined(RTE_STOP_SEC_CONST_ASIL_C_16) || \
    defined(RTE_STOP_SEC_CONST_ASIL_C_32)
#undef STOP_SEC_CONST_ASIL_C
#undef STOP_SEC_CONST_ASIL_C_UNSPECIFIED
#undef STOP_SEC_CONST_ASIL_C_8
#undef STOP_SEC_CONST_ASIL_C_16
#undef STOP_SEC_CONST_ASIL_C_32
#undef SWC_STOP_SEC_CONST_ASIL_C
#undef SWC_STOP_SEC_CONST_ASIL_C_UNSPECIFIED
#undef SWC_STOP_SEC_CONST_ASIL_C_8
#undef SWC_STOP_SEC_CONST_ASIL_C_16
#undef SWC_STOP_SEC_CONST_ASIL_C_32
#undef BSW_STOP_SEC_CONST_ASIL_C
#undef BSW_STOP_SEC_CONST_ASIL_C_UNSPECIFIED
#undef BSW_STOP_SEC_CONST_ASIL_C_8
#undef BSW_STOP_SEC_CONST_ASIL_C_16
#undef BSW_STOP_SEC_CONST_ASIL_C_32
#undef MCAL_STOP_SEC_CONST_ASIL_C
#undef MCAL_STOP_SEC_CONST_ASIL_C_UNSPECIFIED
#undef MCAL_STOP_SEC_CONST_ASIL_C_8
#undef MCAL_STOP_SEC_CONST_ASIL_C_16
#undef MCAL_STOP_SEC_CONST_ASIL_C_32
#undef RTE_STOP_SEC_CONST_ASIL_C
#undef RTE_STOP_SEC_CONST_ASIL_C_UNSPECIFIED
#undef RTE_STOP_SEC_CONST_ASIL_C_8
#undef RTE_STOP_SEC_CONST_ASIL_C_16
#undef RTE_STOP_SEC_CONST_ASIL_C_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition ASIL_C initialized data section (.autosar_data_asil_c)
 * ========================================================================= */
#elif defined(START_SEC_VAR_INIT_ASIL_C) || \
    defined(START_SEC_VAR_INIT_ASIL_C_UNSPECIFIED) || \
    defined(START_SEC_VAR_INIT_ASIL_C_8) || \
    defined(START_SEC_VAR_INIT_ASIL_C_16) || \
    defined(START_SEC_VAR_INIT_ASIL_C_32) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_C) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_C_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_C_8) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_C_16) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_C_32) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_C) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_C_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_C_8) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_C_16) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_C_32) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_C) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_C_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_C_8) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_C_16) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_C_32) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_C) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_C_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_C_8) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_C_16) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_C_32)
#undef START_SEC_VAR_INIT_ASIL_C
#undef START_SEC_VAR_INIT_ASIL_C_UNSPECIFIED
#undef START_SEC_VAR_INIT_ASIL_C_8
#undef START_SEC_VAR_INIT_ASIL_C_16
#undef START_SEC_VAR_INIT_ASIL_C_32
#undef SWC_START_SEC_VAR_INIT_ASIL_C
#undef SWC_START_SEC_VAR_INIT_ASIL_C_UNSPECIFIED
#undef SWC_START_SEC_VAR_INIT_ASIL_C_8
#undef SWC_START_SEC_VAR_INIT_ASIL_C_16
#undef SWC_START_SEC_VAR_INIT_ASIL_C_32
#undef BSW_START_SEC_VAR_INIT_ASIL_C
#undef BSW_START_SEC_VAR_INIT_ASIL_C_UNSPECIFIED
#undef BSW_START_SEC_VAR_INIT_ASIL_C_8
#undef BSW_START_SEC_VAR_INIT_ASIL_C_16
#undef BSW_START_SEC_VAR_INIT_ASIL_C_32
#undef MCAL_START_SEC_VAR_INIT_ASIL_C
#undef MCAL_START_SEC_VAR_INIT_ASIL_C_UNSPECIFIED
#undef MCAL_START_SEC_VAR_INIT_ASIL_C_8
#undef MCAL_START_SEC_VAR_INIT_ASIL_C_16
#undef MCAL_START_SEC_VAR_INIT_ASIL_C_32
#undef RTE_START_SEC_VAR_INIT_ASIL_C
#undef RTE_START_SEC_VAR_INIT_ASIL_C_UNSPECIFIED
#undef RTE_START_SEC_VAR_INIT_ASIL_C_8
#undef RTE_START_SEC_VAR_INIT_ASIL_C_16
#undef RTE_START_SEC_VAR_INIT_ASIL_C_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section fardata ".autosar_data_asil_c"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_data_asil_c" aw
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section data .autosar_data_asil_c
#endif

#elif defined(STOP_SEC_VAR_INIT_ASIL_C) || \
    defined(STOP_SEC_VAR_INIT_ASIL_C_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_INIT_ASIL_C_8) || \
    defined(STOP_SEC_VAR_INIT_ASIL_C_16) || \
    defined(STOP_SEC_VAR_INIT_ASIL_C_32) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_C) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_C_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_C_8) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_C_16) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_C_32) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_C) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_C_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_C_8) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_C_16) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_C_32) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_C) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_C_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_C_8) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_C_16) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_C_32) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_C) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_C_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_C_8) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_C_16) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_C_32)
#undef STOP_SEC_VAR_INIT_ASIL_C
#undef STOP_SEC_VAR_INIT_ASIL_C_UNSPECIFIED
#undef STOP_SEC_VAR_INIT_ASIL_C_8
#undef STOP_SEC_VAR_INIT_ASIL_C_16
#undef STOP_SEC_VAR_INIT_ASIL_C_32
#undef SWC_STOP_SEC_VAR_INIT_ASIL_C
#undef SWC_STOP_SEC_VAR_INIT_ASIL_C_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_INIT_ASIL_C_8
#undef SWC_STOP_SEC_VAR_INIT_ASIL_C_16
#undef SWC_STOP_SEC_VAR_INIT_ASIL_C_32
#undef BSW_STOP_SEC_VAR_INIT_ASIL_C
#undef BSW_STOP_SEC_VAR_INIT_ASIL_C_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_INIT_ASIL_C_8
#undef BSW_STOP_SEC_VAR_INIT_ASIL_C_16
#undef BSW_STOP_SEC_VAR_INIT_ASIL_C_32
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_C
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_C_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_C_8
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_C_16
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_C_32
#undef RTE_STOP_SEC_VAR_INIT_ASIL_C
#undef RTE_STOP_SEC_VAR_INIT_ASIL_C_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_INIT_ASIL_C_8
#undef RTE_STOP_SEC_VAR_INIT_ASIL_C_16
#undef RTE_STOP_SEC_VAR_INIT_ASIL_C_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition ASIL_C cleared BSS section (.autosar_bss_asil_c)
 * ========================================================================= */
#elif defined(START_SEC_VAR_CLEARED_ASIL_C) || \
    defined(START_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED) || \
    defined(START_SEC_VAR_CLEARED_ASIL_C_8) || \
    defined(START_SEC_VAR_CLEARED_ASIL_C_16) || \
    defined(START_SEC_VAR_CLEARED_ASIL_C_32) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_C) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_C_8) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_C_16) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_C_32) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_C) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_C_8) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_C_16) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_C_32) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_C) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_C_8) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_C_16) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_C_32) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_C) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_C_8) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_C_16) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_C_32)
#undef START_SEC_VAR_CLEARED_ASIL_C
#undef START_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED
#undef START_SEC_VAR_CLEARED_ASIL_C_8
#undef START_SEC_VAR_CLEARED_ASIL_C_16
#undef START_SEC_VAR_CLEARED_ASIL_C_32
#undef SWC_START_SEC_VAR_CLEARED_ASIL_C
#undef SWC_START_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED
#undef SWC_START_SEC_VAR_CLEARED_ASIL_C_8
#undef SWC_START_SEC_VAR_CLEARED_ASIL_C_16
#undef SWC_START_SEC_VAR_CLEARED_ASIL_C_32
#undef BSW_START_SEC_VAR_CLEARED_ASIL_C
#undef BSW_START_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED
#undef BSW_START_SEC_VAR_CLEARED_ASIL_C_8
#undef BSW_START_SEC_VAR_CLEARED_ASIL_C_16
#undef BSW_START_SEC_VAR_CLEARED_ASIL_C_32
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_C
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_C_8
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_C_16
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_C_32
#undef RTE_START_SEC_VAR_CLEARED_ASIL_C
#undef RTE_START_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED
#undef RTE_START_SEC_VAR_CLEARED_ASIL_C_8
#undef RTE_START_SEC_VAR_CLEARED_ASIL_C_16
#undef RTE_START_SEC_VAR_CLEARED_ASIL_C_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".autosar_bss_asil_c"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_bss_asil_c" awB
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .autosar_bss_asil_c
#endif

#elif defined(STOP_SEC_VAR_CLEARED_ASIL_C) || \
    defined(STOP_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_CLEARED_ASIL_C_8) || \
    defined(STOP_SEC_VAR_CLEARED_ASIL_C_16) || \
    defined(STOP_SEC_VAR_CLEARED_ASIL_C_32) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_C) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_C_8) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_C_16) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_C_32) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_C) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_C_8) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_C_16) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_C_32) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_C) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_C_8) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_C_16) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_C_32) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_C) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_C_8) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_C_16) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_C_32)
#undef STOP_SEC_VAR_CLEARED_ASIL_C
#undef STOP_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED
#undef STOP_SEC_VAR_CLEARED_ASIL_C_8
#undef STOP_SEC_VAR_CLEARED_ASIL_C_16
#undef STOP_SEC_VAR_CLEARED_ASIL_C_32
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_C
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_C_8
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_C_16
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_C_32
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_C
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_C_8
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_C_16
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_C_32
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_C
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_C_8
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_C_16
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_C_32
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_C
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_C_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_C_8
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_C_16
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_C_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition ASIL_C no-init section (.autosar_noinit_asil_c)
 * ========================================================================= */
#elif defined(START_SEC_VAR_NO_INIT_ASIL_C) || \
    defined(START_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED) || \
    defined(START_SEC_VAR_NO_INIT_ASIL_C_8) || \
    defined(START_SEC_VAR_NO_INIT_ASIL_C_16) || \
    defined(START_SEC_VAR_NO_INIT_ASIL_C_32) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_C) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_C_8) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_C_16) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_C_32) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_C) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_C_8) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_C_16) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_C_32) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_C) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_C_8) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_C_16) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_C_32) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_C) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_C_8) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_C_16) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_C_32)
#undef START_SEC_VAR_NO_INIT_ASIL_C
#undef START_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED
#undef START_SEC_VAR_NO_INIT_ASIL_C_8
#undef START_SEC_VAR_NO_INIT_ASIL_C_16
#undef START_SEC_VAR_NO_INIT_ASIL_C_32
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_C
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_C_8
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_C_16
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_C_32
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_C
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_C_8
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_C_16
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_C_32
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_C
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_C_8
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_C_16
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_C_32
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_C
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_C_8
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_C_16
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_C_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".autosar_noinit_asil_c"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_noinit_asil_c" awc
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .autosar_noinit_asil_c
#endif

#elif defined(STOP_SEC_VAR_NO_INIT_ASIL_C) || \
    defined(STOP_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_NO_INIT_ASIL_C_8) || \
    defined(STOP_SEC_VAR_NO_INIT_ASIL_C_16) || \
    defined(STOP_SEC_VAR_NO_INIT_ASIL_C_32) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_C) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_C_8) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_C_16) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_C_32) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_C) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_C_8) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_C_16) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_C_32) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_C) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_C_8) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_C_16) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_C_32) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_C) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_C_8) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_C_16) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_C_32)
#undef STOP_SEC_VAR_NO_INIT_ASIL_C
#undef STOP_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED
#undef STOP_SEC_VAR_NO_INIT_ASIL_C_8
#undef STOP_SEC_VAR_NO_INIT_ASIL_C_16
#undef STOP_SEC_VAR_NO_INIT_ASIL_C_32
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_C
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_C_8
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_C_16
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_C_32
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_C
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_C_8
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_C_16
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_C_32
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_C
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_C_8
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_C_16
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_C_32
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_C
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_C_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_C_8
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_C_16
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_C_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition ASIL_D code section (.autosar_code_asil_d)
 * ========================================================================= */
#elif defined(START_SEC_CODE_ASIL_D) || defined(SWC_START_SEC_CODE_ASIL_D) || \
    defined(BSW_START_SEC_CODE_ASIL_D) || \
    defined(MCAL_START_SEC_CODE_ASIL_D) || defined(RTE_START_SEC_CODE_ASIL_D)
#undef START_SEC_CODE_ASIL_D
#undef SWC_START_SEC_CODE_ASIL_D
#undef BSW_START_SEC_CODE_ASIL_D
#undef MCAL_START_SEC_CODE_ASIL_D
#undef RTE_START_SEC_CODE_ASIL_D
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code ".autosar_code_asil_d"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_code_asil_d" ax
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text .autosar_code_asil_d
#endif

#elif defined(STOP_SEC_CODE_ASIL_D) || defined(SWC_STOP_SEC_CODE_ASIL_D) || \
    defined(BSW_STOP_SEC_CODE_ASIL_D) || \
    defined(MCAL_STOP_SEC_CODE_ASIL_D) || defined(RTE_STOP_SEC_CODE_ASIL_D)
#undef STOP_SEC_CODE_ASIL_D
#undef SWC_STOP_SEC_CODE_ASIL_D
#undef BSW_STOP_SEC_CODE_ASIL_D
#undef MCAL_STOP_SEC_CODE_ASIL_D
#undef RTE_STOP_SEC_CODE_ASIL_D
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section code restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section text default
#endif

/* =========================================================================
 * MPU safety partition ASIL_D const section (.autosar_const_asil_d)
 * ========================================================================= */
#elif defined(START_SEC_CONST_ASIL_D) || \
    defined(START_SEC_CONST_ASIL_D_UNSPECIFIED) || \
    defined(START_SEC_CONST_ASIL_D_8) || \
    defined(START_SEC_CONST_ASIL_D_16) || \
    defined(START_SEC_CONST_ASIL_D_32) || \
    defined(SWC_START_SEC_CONST_ASIL_D) || \
    defined(SWC_START_SEC_CONST_ASIL_D_UNSPECIFIED) || \
    defined(SWC_START_SEC_CONST_ASIL_D_8) || \
    defined(SWC_START_SEC_CONST_ASIL_D_16) || \
    defined(SWC_START_SEC_CONST_ASIL_D_32) || \
    defined(BSW_START_SEC_CONST_ASIL_D) || \
    defined(BSW_START_SEC_CONST_ASIL_D_UNSPECIFIED) || \
    defined(BSW_START_SEC_CONST_ASIL_D_8) || \
    defined(BSW_START_SEC_CONST_ASIL_D_16) || \
    defined(BSW_START_SEC_CONST_ASIL_D_32) || \
    defined(MCAL_START_SEC_CONST_ASIL_D) || \
    defined(MCAL_START_SEC_CONST_ASIL_D_UNSPECIFIED) || \
    defined(MCAL_START_SEC_CONST_ASIL_D_8) || \
    defined(MCAL_START_SEC_CONST_ASIL_D_16) || \
    defined(MCAL_START_SEC_CONST_ASIL_D_32) || \
    defined(RTE_START_SEC_CONST_ASIL_D) || \
    defined(RTE_START_SEC_CONST_ASIL_D_UNSPECIFIED) || \
    defined(RTE_START_SEC_CONST_ASIL_D_8) || \
    defined(RTE_START_SEC_CONST_ASIL_D_16) || \
    defined(RTE_START_SEC_CONST_ASIL_D_32)
#undef START_SEC_CONST_ASIL_D
#undef START_SEC_CONST_ASIL_D_UNSPECIFIED
#undef START_SEC_CONST_ASIL_D_8
#undef START_SEC_CONST_ASIL_D_16
#undef START_SEC_CONST_ASIL_D_32
#undef SWC_START_SEC_CONST_ASIL_D
#undef SWC_START_SEC_CONST_ASIL_D_UNSPECIFIED
#undef SWC_START_SEC_CONST_ASIL_D_8
#undef SWC_START_SEC_CONST_ASIL_D_16
#undef SWC_START_SEC_CONST_ASIL_D_32
#undef BSW_START_SEC_CONST_ASIL_D
#undef BSW_START_SEC_CONST_ASIL_D_UNSPECIFIED
#undef BSW_START_SEC_CONST_ASIL_D_8
#undef BSW_START_SEC_CONST_ASIL_D_16
#undef BSW_START_SEC_CONST_ASIL_D_32
#undef MCAL_START_SEC_CONST_ASIL_D
#undef MCAL_START_SEC_CONST_ASIL_D_UNSPECIFIED
#undef MCAL_START_SEC_CONST_ASIL_D_8
#undef MCAL_START_SEC_CONST_ASIL_D_16
#undef MCAL_START_SEC_CONST_ASIL_D_32
#undef RTE_START_SEC_CONST_ASIL_D
#undef RTE_START_SEC_CONST_ASIL_D_UNSPECIFIED
#undef RTE_START_SEC_CONST_ASIL_D_8
#undef RTE_START_SEC_CONST_ASIL_D_16
#undef RTE_START_SEC_CONST_ASIL_D_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farrom ".autosar_const_asil_d"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_const_asil_d" a
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section const ".autosar_const_asil_d"
#endif

#elif defined(STOP_SEC_CONST_ASIL_D) || \
    defined(STOP_SEC_CONST_ASIL_D_UNSPECIFIED) || \
    defined(STOP_SEC_CONST_ASIL_D_8) || defined(STOP_SEC_CONST_ASIL_D_16) || \
    defined(STOP_SEC_CONST_ASIL_D_32) || \
    defined(SWC_STOP_SEC_CONST_ASIL_D) || \
    defined(SWC_STOP_SEC_CONST_ASIL_D_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_CONST_ASIL_D_8) || \
    defined(SWC_STOP_SEC_CONST_ASIL_D_16) || \
    defined(SWC_STOP_SEC_CONST_ASIL_D_32) || \
    defined(BSW_STOP_SEC_CONST_ASIL_D) || \
    defined(BSW_STOP_SEC_CONST_ASIL_D_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_CONST_ASIL_D_8) || \
    defined(BSW_STOP_SEC_CONST_ASIL_D_16) || \
    defined(BSW_STOP_SEC_CONST_ASIL_D_32) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_D) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_D_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_D_8) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_D_16) || \
    defined(MCAL_STOP_SEC_CONST_ASIL_D_32) || \
    defined(RTE_STOP_SEC_CONST_ASIL_D) || \
    defined(RTE_STOP_SEC_CONST_ASIL_D_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_CONST_ASIL_D_8) || \
    defined(RTE_STOP_SEC_CONST_ASIL_D_16) || \
    defined(RTE_STOP_SEC_CONST_ASIL_D_32)
#undef STOP_SEC_CONST_ASIL_D
#undef STOP_SEC_CONST_ASIL_D_UNSPECIFIED
#undef STOP_SEC_CONST_ASIL_D_8
#undef STOP_SEC_CONST_ASIL_D_16
#undef STOP_SEC_CONST_ASIL_D_32
#undef SWC_STOP_SEC_CONST_ASIL_D
#undef SWC_STOP_SEC_CONST_ASIL_D_UNSPECIFIED
#undef SWC_STOP_SEC_CONST_ASIL_D_8
#undef SWC_STOP_SEC_CONST_ASIL_D_16
#undef SWC_STOP_SEC_CONST_ASIL_D_32
#undef BSW_STOP_SEC_CONST_ASIL_D
#undef BSW_STOP_SEC_CONST_ASIL_D_UNSPECIFIED
#undef BSW_STOP_SEC_CONST_ASIL_D_8
#undef BSW_STOP_SEC_CONST_ASIL_D_16
#undef BSW_STOP_SEC_CONST_ASIL_D_32
#undef MCAL_STOP_SEC_CONST_ASIL_D
#undef MCAL_STOP_SEC_CONST_ASIL_D_UNSPECIFIED
#undef MCAL_STOP_SEC_CONST_ASIL_D_8
#undef MCAL_STOP_SEC_CONST_ASIL_D_16
#undef MCAL_STOP_SEC_CONST_ASIL_D_32
#undef RTE_STOP_SEC_CONST_ASIL_D
#undef RTE_STOP_SEC_CONST_ASIL_D_UNSPECIFIED
#undef RTE_STOP_SEC_CONST_ASIL_D_8
#undef RTE_STOP_SEC_CONST_ASIL_D_16
#undef RTE_STOP_SEC_CONST_ASIL_D_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition ASIL_D initialized data section (.autosar_data_asil_d)
 * ========================================================================= */
#elif defined(START_SEC_VAR_INIT_ASIL_D) || \
    defined(START_SEC_VAR_INIT_ASIL_D_UNSPECIFIED) || \
    defined(START_SEC_VAR_INIT_ASIL_D_8) || \
    defined(START_SEC_VAR_INIT_ASIL_D_16) || \
    defined(START_SEC_VAR_INIT_ASIL_D_32) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_D) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_D_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_D_8) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_D_16) || \
    defined(SWC_START_SEC_VAR_INIT_ASIL_D_32) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_D) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_D_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_D_8) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_D_16) || \
    defined(BSW_START_SEC_VAR_INIT_ASIL_D_32) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_D) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_D_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_D_8) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_D_16) || \
    defined(MCAL_START_SEC_VAR_INIT_ASIL_D_32) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_D) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_D_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_D_8) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_D_16) || \
    defined(RTE_START_SEC_VAR_INIT_ASIL_D_32)
#undef START_SEC_VAR_INIT_ASIL_D
#undef START_SEC_VAR_INIT_ASIL_D_UNSPECIFIED
#undef START_SEC_VAR_INIT_ASIL_D_8
#undef START_SEC_VAR_INIT_ASIL_D_16
#undef START_SEC_VAR_INIT_ASIL_D_32
#undef SWC_START_SEC_VAR_INIT_ASIL_D
#undef SWC_START_SEC_VAR_INIT_ASIL_D_UNSPECIFIED
#undef SWC_START_SEC_VAR_INIT_ASIL_D_8
#undef SWC_START_SEC_VAR_INIT_ASIL_D_16
#undef SWC_START_SEC_VAR_INIT_ASIL_D_32
#undef BSW_START_SEC_VAR_INIT_ASIL_D
#undef BSW_START_SEC_VAR_INIT_ASIL_D_UNSPECIFIED
#undef BSW_START_SEC_VAR_INIT_ASIL_D_8
#undef BSW_START_SEC_VAR_INIT_ASIL_D_16
#undef BSW_START_SEC_VAR_INIT_ASIL_D_32
#undef MCAL_START_SEC_VAR_INIT_ASIL_D
#undef MCAL_START_SEC_VAR_INIT_ASIL_D_UNSPECIFIED
#undef MCAL_START_SEC_VAR_INIT_ASIL_D_8
#undef MCAL_START_SEC_VAR_INIT_ASIL_D_16
#undef MCAL_START_SEC_VAR_INIT_ASIL_D_32
#undef RTE_START_SEC_VAR_INIT_ASIL_D
#undef RTE_START_SEC_VAR_INIT_ASIL_D_UNSPECIFIED
#undef RTE_START_SEC_VAR_INIT_ASIL_D_8
#undef RTE_START_SEC_VAR_INIT_ASIL_D_16
#undef RTE_START_SEC_VAR_INIT_ASIL_D_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section fardata ".autosar_data_asil_d"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_data_asil_d" aw
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section data .autosar_data_asil_d
#endif

#elif defined(STOP_SEC_VAR_INIT_ASIL_D) || \
    defined(STOP_SEC_VAR_INIT_ASIL_D_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_INIT_ASIL_D_8) || \
    defined(STOP_SEC_VAR_INIT_ASIL_D_16) || \
    defined(STOP_SEC_VAR_INIT_ASIL_D_32) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_D) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_D_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_D_8) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_D_16) || \
    defined(SWC_STOP_SEC_VAR_INIT_ASIL_D_32) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_D) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_D_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_D_8) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_D_16) || \
    defined(BSW_STOP_SEC_VAR_INIT_ASIL_D_32) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_D) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_D_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_D_8) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_D_16) || \
    defined(MCAL_STOP_SEC_VAR_INIT_ASIL_D_32) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_D) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_D_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_D_8) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_D_16) || \
    defined(RTE_STOP_SEC_VAR_INIT_ASIL_D_32)
#undef STOP_SEC_VAR_INIT_ASIL_D
#undef STOP_SEC_VAR_INIT_ASIL_D_UNSPECIFIED
#undef STOP_SEC_VAR_INIT_ASIL_D_8
#undef STOP_SEC_VAR_INIT_ASIL_D_16
#undef STOP_SEC_VAR_INIT_ASIL_D_32
#undef SWC_STOP_SEC_VAR_INIT_ASIL_D
#undef SWC_STOP_SEC_VAR_INIT_ASIL_D_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_INIT_ASIL_D_8
#undef SWC_STOP_SEC_VAR_INIT_ASIL_D_16
#undef SWC_STOP_SEC_VAR_INIT_ASIL_D_32
#undef BSW_STOP_SEC_VAR_INIT_ASIL_D
#undef BSW_STOP_SEC_VAR_INIT_ASIL_D_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_INIT_ASIL_D_8
#undef BSW_STOP_SEC_VAR_INIT_ASIL_D_16
#undef BSW_STOP_SEC_VAR_INIT_ASIL_D_32
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_D
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_D_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_D_8
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_D_16
#undef MCAL_STOP_SEC_VAR_INIT_ASIL_D_32
#undef RTE_STOP_SEC_VAR_INIT_ASIL_D
#undef RTE_STOP_SEC_VAR_INIT_ASIL_D_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_INIT_ASIL_D_8
#undef RTE_STOP_SEC_VAR_INIT_ASIL_D_16
#undef RTE_STOP_SEC_VAR_INIT_ASIL_D_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition ASIL_D cleared BSS section (.autosar_bss_asil_d)
 * ========================================================================= */
#elif defined(START_SEC_VAR_CLEARED_ASIL_D) || \
    defined(START_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED) || \
    defined(START_SEC_VAR_CLEARED_ASIL_D_8) || \
    defined(START_SEC_VAR_CLEARED_ASIL_D_16) || \
    defined(START_SEC_VAR_CLEARED_ASIL_D_32) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_D) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_D_8) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_D_16) || \
    defined(SWC_START_SEC_VAR_CLEARED_ASIL_D_32) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_D) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_D_8) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_D_16) || \
    defined(BSW_START_SEC_VAR_CLEARED_ASIL_D_32) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_D) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_D_8) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_D_16) || \
    defined(MCAL_START_SEC_VAR_CLEARED_ASIL_D_32) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_D) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_D_8) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_D_16) || \
    defined(RTE_START_SEC_VAR_CLEARED_ASIL_D_32)
#undef START_SEC_VAR_CLEARED_ASIL_D
#undef START_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED
#undef START_SEC_VAR_CLEARED_ASIL_D_8
#undef START_SEC_VAR_CLEARED_ASIL_D_16
#undef START_SEC_VAR_CLEARED_ASIL_D_32
#undef SWC_START_SEC_VAR_CLEARED_ASIL_D
#undef SWC_START_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED
#undef SWC_START_SEC_VAR_CLEARED_ASIL_D_8
#undef SWC_START_SEC_VAR_CLEARED_ASIL_D_16
#undef SWC_START_SEC_VAR_CLEARED_ASIL_D_32
#undef BSW_START_SEC_VAR_CLEARED_ASIL_D
#undef BSW_START_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED
#undef BSW_START_SEC_VAR_CLEARED_ASIL_D_8
#undef BSW_START_SEC_VAR_CLEARED_ASIL_D_16
#undef BSW_START_SEC_VAR_CLEARED_ASIL_D_32
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_D
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_D_8
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_D_16
#undef MCAL_START_SEC_VAR_CLEARED_ASIL_D_32
#undef RTE_START_SEC_VAR_CLEARED_ASIL_D
#undef RTE_START_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED
#undef RTE_START_SEC_VAR_CLEARED_ASIL_D_8
#undef RTE_START_SEC_VAR_CLEARED_ASIL_D_16
#undef RTE_START_SEC_VAR_CLEARED_ASIL_D_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".autosar_bss_asil_d"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_bss_asil_d" awB
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .autosar_bss_asil_d
#endif

#elif defined(STOP_SEC_VAR_CLEARED_ASIL_D) || \
    defined(STOP_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_CLEARED_ASIL_D_8) || \
    defined(STOP_SEC_VAR_CLEARED_ASIL_D_16) || \
    defined(STOP_SEC_VAR_CLEARED_ASIL_D_32) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_D) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_D_8) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_D_16) || \
    defined(SWC_STOP_SEC_VAR_CLEARED_ASIL_D_32) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_D) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_D_8) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_D_16) || \
    defined(BSW_STOP_SEC_VAR_CLEARED_ASIL_D_32) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_D) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_D_8) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_D_16) || \
    defined(MCAL_STOP_SEC_VAR_CLEARED_ASIL_D_32) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_D) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_D_8) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_D_16) || \
    defined(RTE_STOP_SEC_VAR_CLEARED_ASIL_D_32)
#undef STOP_SEC_VAR_CLEARED_ASIL_D
#undef STOP_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED
#undef STOP_SEC_VAR_CLEARED_ASIL_D_8
#undef STOP_SEC_VAR_CLEARED_ASIL_D_16
#undef STOP_SEC_VAR_CLEARED_ASIL_D_32
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_D
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_D_8
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_D_16
#undef SWC_STOP_SEC_VAR_CLEARED_ASIL_D_32
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_D
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_D_8
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_D_16
#undef BSW_STOP_SEC_VAR_CLEARED_ASIL_D_32
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_D
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_D_8
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_D_16
#undef MCAL_STOP_SEC_VAR_CLEARED_ASIL_D_32
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_D
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_D_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_D_8
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_D_16
#undef RTE_STOP_SEC_VAR_CLEARED_ASIL_D_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif

/* =========================================================================
 * MPU safety partition ASIL_D no-init section (.autosar_noinit_asil_d)
 * ========================================================================= */
#elif defined(START_SEC_VAR_NO_INIT_ASIL_D) || \
    defined(START_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED) || \
    defined(START_SEC_VAR_NO_INIT_ASIL_D_8) || \
    defined(START_SEC_VAR_NO_INIT_ASIL_D_16) || \
    defined(START_SEC_VAR_NO_INIT_ASIL_D_32) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_D) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_D_8) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_D_16) || \
    defined(SWC_START_SEC_VAR_NO_INIT_ASIL_D_32) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_D) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_D_8) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_D_16) || \
    defined(BSW_START_SEC_VAR_NO_INIT_ASIL_D_32) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_D) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_D_8) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_D_16) || \
    defined(MCAL_START_SEC_VAR_NO_INIT_ASIL_D_32) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_D) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_D_8) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_D_16) || \
    defined(RTE_START_SEC_VAR_NO_INIT_ASIL_D_32)
#undef START_SEC_VAR_NO_INIT_ASIL_D
#undef START_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED
#undef START_SEC_VAR_NO_INIT_ASIL_D_8
#undef START_SEC_VAR_NO_INIT_ASIL_D_16
#undef START_SEC_VAR_NO_INIT_ASIL_D_32
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_D
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_D_8
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_D_16
#undef SWC_START_SEC_VAR_NO_INIT_ASIL_D_32
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_D
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_D_8
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_D_16
#undef BSW_START_SEC_VAR_NO_INIT_ASIL_D_32
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_D
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_D_8
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_D_16
#undef MCAL_START_SEC_VAR_NO_INIT_ASIL_D_32
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_D
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_D_8
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_D_16
#undef RTE_START_SEC_VAR_NO_INIT_ASIL_D_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".autosar_noinit_asil_d"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".autosar_noinit_asil_d" awc
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .autosar_noinit_asil_d
#endif

#elif defined(STOP_SEC_VAR_NO_INIT_ASIL_D) || \
    defined(STOP_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED) || \
    defined(STOP_SEC_VAR_NO_INIT_ASIL_D_8) || \
    defined(STOP_SEC_VAR_NO_INIT_ASIL_D_16) || \
    defined(STOP_SEC_VAR_NO_INIT_ASIL_D_32) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_D) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_D_8) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_D_16) || \
    defined(SWC_STOP_SEC_VAR_NO_INIT_ASIL_D_32) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_D) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_D_8) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_D_16) || \
    defined(BSW_STOP_SEC_VAR_NO_INIT_ASIL_D_32) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_D) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_D_8) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_D_16) || \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_ASIL_D_32) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_D) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_D_8) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_D_16) || \
    defined(RTE_STOP_SEC_VAR_NO_INIT_ASIL_D_32)
#undef STOP_SEC_VAR_NO_INIT_ASIL_D
#undef STOP_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED
#undef STOP_SEC_VAR_NO_INIT_ASIL_D_8
#undef STOP_SEC_VAR_NO_INIT_ASIL_D_16
#undef STOP_SEC_VAR_NO_INIT_ASIL_D_32
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_D
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_D_8
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_D_16
#undef SWC_STOP_SEC_VAR_NO_INIT_ASIL_D_32
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_D
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_D_8
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_D_16
#undef BSW_STOP_SEC_VAR_NO_INIT_ASIL_D_32
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_D
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_D_8
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_D_16
#undef MCAL_STOP_SEC_VAR_NO_INIT_ASIL_D_32
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_D
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_D_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_D_8
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_D_16
#undef RTE_STOP_SEC_VAR_NO_INIT_ASIL_D_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section restore
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section default
#endif
#endif

#undef _RA_MEMMAP_USE_TASKING
#undef _RA_MEMMAP_USE_HIGHTEC
#undef _RA_MEMMAP_USE_CCRH

#ifdef MEMMAP_ERROR
#error "MemMap.h: unknown or missing AUTOSAR memory section macro"
#endif
