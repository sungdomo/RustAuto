/*
 * RustAuto AUTOSAR Classic 4.1+ Swc_MemMap.h (SWS_MemoryMapping, opt-in).
 *
 * Intentionally has NO include guard: delegates SWC_* section macros onto
 * <MemMap.h> so compiler-specific pragma dispatch stays centralized.
 */

#if defined(SWC_START_SEC_CODE)
#undef SWC_START_SEC_CODE
#define START_SEC_CODE
#include <MemMap.h>

#elif defined(SWC_STOP_SEC_CODE)
#undef SWC_STOP_SEC_CODE
#define STOP_SEC_CODE
#include <MemMap.h>

#elif defined(SWC_START_SEC_CONST_UNSPECIFIED) ||                              \
    defined(SWC_START_SEC_CONST_8) || defined(SWC_START_SEC_CONST_16) ||       \
    defined(SWC_START_SEC_CONST_32)
#undef SWC_START_SEC_CONST_UNSPECIFIED
#undef SWC_START_SEC_CONST_8
#undef SWC_START_SEC_CONST_16
#undef SWC_START_SEC_CONST_32
#define START_SEC_CONST_UNSPECIFIED
#include <MemMap.h>

#elif defined(SWC_STOP_SEC_CONST_UNSPECIFIED) ||                               \
    defined(SWC_STOP_SEC_CONST_8) || defined(SWC_STOP_SEC_CONST_16) ||         \
    defined(SWC_STOP_SEC_CONST_32)
#undef SWC_STOP_SEC_CONST_UNSPECIFIED
#undef SWC_STOP_SEC_CONST_8
#undef SWC_STOP_SEC_CONST_16
#undef SWC_STOP_SEC_CONST_32
#define STOP_SEC_CONST_UNSPECIFIED
#include <MemMap.h>

#elif defined(SWC_START_SEC_VAR_INIT_UNSPECIFIED) ||                           \
    defined(SWC_START_SEC_VAR_INIT_8) || defined(SWC_START_SEC_VAR_INIT_16) || \
    defined(SWC_START_SEC_VAR_INIT_32)
#undef SWC_START_SEC_VAR_INIT_UNSPECIFIED
#undef SWC_START_SEC_VAR_INIT_8
#undef SWC_START_SEC_VAR_INIT_16
#undef SWC_START_SEC_VAR_INIT_32
#define START_SEC_VAR_INIT_UNSPECIFIED
#include <MemMap.h>

#elif defined(SWC_STOP_SEC_VAR_INIT_UNSPECIFIED) ||                            \
    defined(SWC_STOP_SEC_VAR_INIT_8) || defined(SWC_STOP_SEC_VAR_INIT_16) ||   \
    defined(SWC_STOP_SEC_VAR_INIT_32)
#undef SWC_STOP_SEC_VAR_INIT_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_INIT_8
#undef SWC_STOP_SEC_VAR_INIT_16
#undef SWC_STOP_SEC_VAR_INIT_32
#define STOP_SEC_VAR_INIT_UNSPECIFIED
#include <MemMap.h>

#elif defined(SWC_START_SEC_VAR_CLEARED_UNSPECIFIED) ||                        \
    defined(SWC_START_SEC_VAR_CLEARED_8) ||                                    \
    defined(SWC_START_SEC_VAR_CLEARED_16) ||                                   \
    defined(SWC_START_SEC_VAR_CLEARED_32)
#undef SWC_START_SEC_VAR_CLEARED_UNSPECIFIED
#undef SWC_START_SEC_VAR_CLEARED_8
#undef SWC_START_SEC_VAR_CLEARED_16
#undef SWC_START_SEC_VAR_CLEARED_32
#define START_SEC_VAR_CLEARED_UNSPECIFIED
#include <MemMap.h>

#elif defined(SWC_STOP_SEC_VAR_CLEARED_UNSPECIFIED) ||                         \
    defined(SWC_STOP_SEC_VAR_CLEARED_8) ||                                     \
    defined(SWC_STOP_SEC_VAR_CLEARED_16) ||                                    \
    defined(SWC_STOP_SEC_VAR_CLEARED_32)
#undef SWC_STOP_SEC_VAR_CLEARED_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_CLEARED_8
#undef SWC_STOP_SEC_VAR_CLEARED_16
#undef SWC_STOP_SEC_VAR_CLEARED_32
#define STOP_SEC_VAR_CLEARED_UNSPECIFIED
#include <MemMap.h>

#elif defined(SWC_START_SEC_VAR_NO_INIT_UNSPECIFIED) ||                        \
    defined(SWC_START_SEC_VAR_NO_INIT_8) ||                                    \
    defined(SWC_START_SEC_VAR_NO_INIT_16) ||                                   \
    defined(SWC_START_SEC_VAR_NO_INIT_32)
#undef SWC_START_SEC_VAR_NO_INIT_UNSPECIFIED
#undef SWC_START_SEC_VAR_NO_INIT_8
#undef SWC_START_SEC_VAR_NO_INIT_16
#undef SWC_START_SEC_VAR_NO_INIT_32
#define START_SEC_VAR_NO_INIT_UNSPECIFIED
#include <MemMap.h>

#elif defined(SWC_STOP_SEC_VAR_NO_INIT_UNSPECIFIED) ||                         \
    defined(SWC_STOP_SEC_VAR_NO_INIT_8) ||                                     \
    defined(SWC_STOP_SEC_VAR_NO_INIT_16) ||                                    \
    defined(SWC_STOP_SEC_VAR_NO_INIT_32)
#undef SWC_STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_NO_INIT_8
#undef SWC_STOP_SEC_VAR_NO_INIT_16
#undef SWC_STOP_SEC_VAR_NO_INIT_32
#define STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#include <MemMap.h>

#else
#error "Swc_MemMap.h: unknown or missing AUTOSAR SW-C memory section macro"
#endif
