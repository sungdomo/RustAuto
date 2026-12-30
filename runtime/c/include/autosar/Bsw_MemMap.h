/*
 * RustAuto AUTOSAR Classic 4.1+ Bsw_MemMap.h (SWS_MemoryMapping, opt-in).
 *
 * Intentionally has NO include guard: delegates BSW_* section macros onto
 * <MemMap.h> so compiler-specific pragma dispatch stays centralized.
 */

#if defined(BSW_START_SEC_CODE)
#undef BSW_START_SEC_CODE
#define START_SEC_CODE
#include <MemMap.h>

#elif defined(BSW_STOP_SEC_CODE)
#undef BSW_STOP_SEC_CODE
#define STOP_SEC_CODE
#include <MemMap.h>

#elif defined(BSW_START_SEC_CONST_UNSPECIFIED) ||                              \
    defined(BSW_START_SEC_CONST_8) || defined(BSW_START_SEC_CONST_16) ||       \
    defined(BSW_START_SEC_CONST_32)
#undef BSW_START_SEC_CONST_UNSPECIFIED
#undef BSW_START_SEC_CONST_8
#undef BSW_START_SEC_CONST_16
#undef BSW_START_SEC_CONST_32
#define START_SEC_CONST_UNSPECIFIED
#include <MemMap.h>

#elif defined(BSW_STOP_SEC_CONST_UNSPECIFIED) ||                               \
    defined(BSW_STOP_SEC_CONST_8) || defined(BSW_STOP_SEC_CONST_16) ||         \
    defined(BSW_STOP_SEC_CONST_32)
#undef BSW_STOP_SEC_CONST_UNSPECIFIED
#undef BSW_STOP_SEC_CONST_8
#undef BSW_STOP_SEC_CONST_16
#undef BSW_STOP_SEC_CONST_32
#define STOP_SEC_CONST_UNSPECIFIED
#include <MemMap.h>

#elif defined(BSW_START_SEC_VAR_INIT_UNSPECIFIED) ||                           \
    defined(BSW_START_SEC_VAR_INIT_8) || defined(BSW_START_SEC_VAR_INIT_16) || \
    defined(BSW_START_SEC_VAR_INIT_32)
#undef BSW_START_SEC_VAR_INIT_UNSPECIFIED
#undef BSW_START_SEC_VAR_INIT_8
#undef BSW_START_SEC_VAR_INIT_16
#undef BSW_START_SEC_VAR_INIT_32
#define START_SEC_VAR_INIT_UNSPECIFIED
#include <MemMap.h>

#elif defined(BSW_STOP_SEC_VAR_INIT_UNSPECIFIED) ||                            \
    defined(BSW_STOP_SEC_VAR_INIT_8) || defined(BSW_STOP_SEC_VAR_INIT_16) ||   \
    defined(BSW_STOP_SEC_VAR_INIT_32)
#undef BSW_STOP_SEC_VAR_INIT_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_INIT_8
#undef BSW_STOP_SEC_VAR_INIT_16
#undef BSW_STOP_SEC_VAR_INIT_32
#define STOP_SEC_VAR_INIT_UNSPECIFIED
#include <MemMap.h>

#elif defined(BSW_START_SEC_VAR_CLEARED_UNSPECIFIED) ||                        \
    defined(BSW_START_SEC_VAR_CLEARED_8) ||                                    \
    defined(BSW_START_SEC_VAR_CLEARED_16) ||                                   \
    defined(BSW_START_SEC_VAR_CLEARED_32)
#undef BSW_START_SEC_VAR_CLEARED_UNSPECIFIED
#undef BSW_START_SEC_VAR_CLEARED_8
#undef BSW_START_SEC_VAR_CLEARED_16
#undef BSW_START_SEC_VAR_CLEARED_32
#define START_SEC_VAR_CLEARED_UNSPECIFIED
#include <MemMap.h>

#elif defined(BSW_STOP_SEC_VAR_CLEARED_UNSPECIFIED) ||                         \
    defined(BSW_STOP_SEC_VAR_CLEARED_8) ||                                     \
    defined(BSW_STOP_SEC_VAR_CLEARED_16) ||                                    \
    defined(BSW_STOP_SEC_VAR_CLEARED_32)
#undef BSW_STOP_SEC_VAR_CLEARED_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_CLEARED_8
#undef BSW_STOP_SEC_VAR_CLEARED_16
#undef BSW_STOP_SEC_VAR_CLEARED_32
#define STOP_SEC_VAR_CLEARED_UNSPECIFIED
#include <MemMap.h>

#elif defined(BSW_START_SEC_VAR_NO_INIT_UNSPECIFIED) ||                        \
    defined(BSW_START_SEC_VAR_NO_INIT_8) ||                                    \
    defined(BSW_START_SEC_VAR_NO_INIT_16) ||                                   \
    defined(BSW_START_SEC_VAR_NO_INIT_32)
#undef BSW_START_SEC_VAR_NO_INIT_UNSPECIFIED
#undef BSW_START_SEC_VAR_NO_INIT_8
#undef BSW_START_SEC_VAR_NO_INIT_16
#undef BSW_START_SEC_VAR_NO_INIT_32
#define START_SEC_VAR_NO_INIT_UNSPECIFIED
#include <MemMap.h>

#elif defined(BSW_STOP_SEC_VAR_NO_INIT_UNSPECIFIED) ||                         \
    defined(BSW_STOP_SEC_VAR_NO_INIT_8) ||                                     \
    defined(BSW_STOP_SEC_VAR_NO_INIT_16) ||                                    \
    defined(BSW_STOP_SEC_VAR_NO_INIT_32)
#undef BSW_STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#undef BSW_STOP_SEC_VAR_NO_INIT_8
#undef BSW_STOP_SEC_VAR_NO_INIT_16
#undef BSW_STOP_SEC_VAR_NO_INIT_32
#define STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#include <MemMap.h>

#else
#error "Bsw_MemMap.h: unknown or missing AUTOSAR BSW memory section macro"
#endif
