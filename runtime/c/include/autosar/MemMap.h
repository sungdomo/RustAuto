/*
 * RustAuto AUTOSAR Classic 4.x reference MemMap.h (SWS_MemoryMapping, opt-in).
 *
 * Intentionally has NO include guard: AUTOSAR modules include MemMap.h
 * repeatedly around code, const, initialized data, cleared BSS, and no-init
 * sections after defining a *_START_SEC_* or *_STOP_SEC_* macro.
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
#if defined(START_SEC_CODE) || defined(SWC_START_SEC_CODE) ||                  \
    defined(BSW_START_SEC_CODE) || defined(MCAL_START_SEC_CODE) ||             \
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

#elif defined(STOP_SEC_CODE) || defined(SWC_STOP_SEC_CODE) ||                  \
    defined(BSW_STOP_SEC_CODE) || defined(MCAL_STOP_SEC_CODE) ||               \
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
#elif defined(START_SEC_CONST_UNSPECIFIED) || defined(START_SEC_CONST_8) ||    \
    defined(START_SEC_CONST_16) || defined(START_SEC_CONST_32) ||              \
    defined(SWC_START_SEC_CONST_UNSPECIFIED) ||                                \
    defined(SWC_START_SEC_CONST_32) ||                                         \
    defined(BSW_START_SEC_CONST_UNSPECIFIED) ||                                \
    defined(BSW_START_SEC_CONST_32) ||                                         \
    defined(MCAL_START_SEC_CONST_UNSPECIFIED) ||                               \
    defined(MCAL_START_SEC_CONST_32) || defined(START_SEC_CALIB_UNSPECIFIED)
#undef START_SEC_CONST_UNSPECIFIED
#undef START_SEC_CONST_8
#undef START_SEC_CONST_16
#undef START_SEC_CONST_32
#undef SWC_START_SEC_CONST_UNSPECIFIED
#undef SWC_START_SEC_CONST_32
#undef BSW_START_SEC_CONST_UNSPECIFIED
#undef BSW_START_SEC_CONST_32
#undef MCAL_START_SEC_CONST_UNSPECIFIED
#undef MCAL_START_SEC_CONST_32
#undef START_SEC_CALIB_UNSPECIFIED
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farrom ".rodata.autosar_const"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".rodata.autosar_const" a
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section const ".rodata.autosar_const"
#endif

#elif defined(STOP_SEC_CONST_UNSPECIFIED) || defined(STOP_SEC_CONST_8) ||      \
    defined(STOP_SEC_CONST_16) || defined(STOP_SEC_CONST_32) ||                \
    defined(SWC_STOP_SEC_CONST_UNSPECIFIED) ||                                 \
    defined(SWC_STOP_SEC_CONST_32) ||                                          \
    defined(BSW_STOP_SEC_CONST_UNSPECIFIED) ||                                 \
    defined(BSW_STOP_SEC_CONST_32) ||                                          \
    defined(MCAL_STOP_SEC_CONST_UNSPECIFIED) ||                                \
    defined(MCAL_STOP_SEC_CONST_32) || defined(STOP_SEC_CALIB_UNSPECIFIED)
#undef STOP_SEC_CONST_UNSPECIFIED
#undef STOP_SEC_CONST_8
#undef STOP_SEC_CONST_16
#undef STOP_SEC_CONST_32
#undef SWC_STOP_SEC_CONST_UNSPECIFIED
#undef SWC_STOP_SEC_CONST_32
#undef BSW_STOP_SEC_CONST_UNSPECIFIED
#undef BSW_STOP_SEC_CONST_32
#undef MCAL_STOP_SEC_CONST_UNSPECIFIED
#undef MCAL_STOP_SEC_CONST_32
#undef STOP_SEC_CALIB_UNSPECIFIED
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
#elif defined(START_SEC_VAR_INIT_UNSPECIFIED) ||                               \
    defined(START_SEC_VAR_INIT_8) || defined(START_SEC_VAR_INIT_16) ||         \
    defined(START_SEC_VAR_INIT_32) ||                                          \
    defined(SWC_START_SEC_VAR_INIT_UNSPECIFIED) ||                             \
    defined(SWC_START_SEC_VAR_INIT_32) ||                                      \
    defined(BSW_START_SEC_VAR_INIT_UNSPECIFIED) ||                             \
    defined(BSW_START_SEC_VAR_INIT_32) ||                                      \
    defined(MCAL_START_SEC_VAR_INIT_UNSPECIFIED) ||                            \
    defined(MCAL_START_SEC_VAR_INIT_32)
#undef START_SEC_VAR_INIT_UNSPECIFIED
#undef START_SEC_VAR_INIT_8
#undef START_SEC_VAR_INIT_16
#undef START_SEC_VAR_INIT_32
#undef SWC_START_SEC_VAR_INIT_UNSPECIFIED
#undef SWC_START_SEC_VAR_INIT_32
#undef BSW_START_SEC_VAR_INIT_UNSPECIFIED
#undef BSW_START_SEC_VAR_INIT_32
#undef MCAL_START_SEC_VAR_INIT_UNSPECIFIED
#undef MCAL_START_SEC_VAR_INIT_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section fardata ".data.autosar_data"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".data.autosar_data" aw
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section data .data.autosar_data
#endif

#elif defined(STOP_SEC_VAR_INIT_UNSPECIFIED) ||                                \
    defined(STOP_SEC_VAR_INIT_8) || defined(STOP_SEC_VAR_INIT_16) ||           \
    defined(STOP_SEC_VAR_INIT_32) ||                                           \
    defined(SWC_STOP_SEC_VAR_INIT_UNSPECIFIED) ||                              \
    defined(SWC_STOP_SEC_VAR_INIT_32) ||                                       \
    defined(BSW_STOP_SEC_VAR_INIT_UNSPECIFIED) ||                              \
    defined(BSW_STOP_SEC_VAR_INIT_32) ||                                       \
    defined(MCAL_STOP_SEC_VAR_INIT_UNSPECIFIED) ||                             \
    defined(MCAL_STOP_SEC_VAR_INIT_32)
#undef STOP_SEC_VAR_INIT_UNSPECIFIED
#undef STOP_SEC_VAR_INIT_8
#undef STOP_SEC_VAR_INIT_16
#undef STOP_SEC_VAR_INIT_32
#undef SWC_STOP_SEC_VAR_INIT_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_INIT_32
#undef BSW_STOP_SEC_VAR_INIT_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_INIT_32
#undef MCAL_STOP_SEC_VAR_INIT_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_INIT_32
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
#elif defined(START_SEC_VAR_CLEARED_UNSPECIFIED) ||                            \
    defined(START_SEC_VAR_CLEARED_8) || defined(START_SEC_VAR_CLEARED_16) ||   \
    defined(START_SEC_VAR_CLEARED_32) ||                                       \
    defined(SWC_START_SEC_VAR_CLEARED_UNSPECIFIED) ||                          \
    defined(SWC_START_SEC_VAR_CLEARED_32) ||                                   \
    defined(BSW_START_SEC_VAR_CLEARED_UNSPECIFIED) ||                          \
    defined(BSW_START_SEC_VAR_CLEARED_32) ||                                   \
    defined(MCAL_START_SEC_VAR_CLEARED_UNSPECIFIED) ||                         \
    defined(MCAL_START_SEC_VAR_CLEARED_32)
#undef START_SEC_VAR_CLEARED_UNSPECIFIED
#undef START_SEC_VAR_CLEARED_8
#undef START_SEC_VAR_CLEARED_16
#undef START_SEC_VAR_CLEARED_32
#undef SWC_START_SEC_VAR_CLEARED_UNSPECIFIED
#undef SWC_START_SEC_VAR_CLEARED_32
#undef BSW_START_SEC_VAR_CLEARED_UNSPECIFIED
#undef BSW_START_SEC_VAR_CLEARED_32
#undef MCAL_START_SEC_VAR_CLEARED_UNSPECIFIED
#undef MCAL_START_SEC_VAR_CLEARED_32
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma section farbss ".bss.autosar_bss"
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".bss.autosar_bss" awB
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .bss.autosar_bss
#endif

#elif defined(STOP_SEC_VAR_CLEARED_UNSPECIFIED) ||                             \
    defined(STOP_SEC_VAR_CLEARED_8) || defined(STOP_SEC_VAR_CLEARED_16) ||     \
    defined(STOP_SEC_VAR_CLEARED_32) ||                                         \
    defined(SWC_STOP_SEC_VAR_CLEARED_UNSPECIFIED) ||                           \
    defined(SWC_STOP_SEC_VAR_CLEARED_32) ||                                    \
    defined(BSW_STOP_SEC_VAR_CLEARED_UNSPECIFIED) ||                           \
    defined(BSW_STOP_SEC_VAR_CLEARED_32) ||                                    \
    defined(MCAL_STOP_SEC_VAR_CLEARED_UNSPECIFIED) ||                          \
    defined(MCAL_STOP_SEC_VAR_CLEARED_32)
#undef STOP_SEC_VAR_CLEARED_UNSPECIFIED
#undef STOP_SEC_VAR_CLEARED_8
#undef STOP_SEC_VAR_CLEARED_16
#undef STOP_SEC_VAR_CLEARED_32
#undef SWC_STOP_SEC_VAR_CLEARED_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_CLEARED_32
#undef BSW_STOP_SEC_VAR_CLEARED_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_CLEARED_32
#undef MCAL_STOP_SEC_VAR_CLEARED_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_CLEARED_32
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
#elif defined(START_SEC_VAR_NO_INIT_UNSPECIFIED) ||                            \
    defined(START_SEC_VAR_NO_INIT_8) || defined(START_SEC_VAR_NO_INIT_16) ||   \
    defined(START_SEC_VAR_NO_INIT_32) ||                                       \
    defined(START_SEC_VAR_NOINIT_UNSPECIFIED) ||                               \
    defined(SWC_START_SEC_VAR_NO_INIT_UNSPECIFIED) ||                          \
    defined(BSW_START_SEC_VAR_NO_INIT_UNSPECIFIED) ||                          \
    defined(MCAL_START_SEC_VAR_NO_INIT_UNSPECIFIED)
#undef START_SEC_VAR_NO_INIT_UNSPECIFIED
#undef START_SEC_VAR_NO_INIT_8
#undef START_SEC_VAR_NO_INIT_16
#undef START_SEC_VAR_NO_INIT_32
#undef START_SEC_VAR_NOINIT_UNSPECIFIED
#undef SWC_START_SEC_VAR_NO_INIT_UNSPECIFIED
#undef BSW_START_SEC_VAR_NO_INIT_UNSPECIFIED
#undef MCAL_START_SEC_VAR_NO_INIT_UNSPECIFIED
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma noclear
#elif defined(_RA_MEMMAP_USE_HIGHTEC)
#pragma section ".noinit.autosar_noinit" awc
#elif defined(_RA_MEMMAP_USE_CCRH)
#pragma section bss .noinit.autosar_noinit
#endif

#elif defined(STOP_SEC_VAR_NO_INIT_UNSPECIFIED) ||                             \
    defined(STOP_SEC_VAR_NO_INIT_8) || defined(STOP_SEC_VAR_NO_INIT_16) ||     \
    defined(STOP_SEC_VAR_NO_INIT_32) ||                                        \
    defined(STOP_SEC_VAR_NOINIT_UNSPECIFIED) ||                                \
    defined(SWC_STOP_SEC_VAR_NO_INIT_UNSPECIFIED) ||                           \
    defined(BSW_STOP_SEC_VAR_NO_INIT_UNSPECIFIED) ||                           \
    defined(MCAL_STOP_SEC_VAR_NO_INIT_UNSPECIFIED)
#undef STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#undef STOP_SEC_VAR_NO_INIT_8
#undef STOP_SEC_VAR_NO_INIT_16
#undef STOP_SEC_VAR_NO_INIT_32
#undef STOP_SEC_VAR_NOINIT_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#undef MCAL_STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#undef MEMMAP_ERROR
#if defined(_RA_MEMMAP_USE_TASKING)
#pragma endnoclear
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
