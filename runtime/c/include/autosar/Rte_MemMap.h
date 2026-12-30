/*
 * RustAuto AUTOSAR Classic 4.1+ Rte_MemMap.h (SWS_MemoryMapping, opt-in).
 *
 * Intentionally has NO include guard: delegates RTE_* section macros onto
 * <MemMap.h> so compiler-specific pragma dispatch stays centralized.
 */

#if defined(RTE_START_SEC_CODE)
#undef RTE_START_SEC_CODE
#define START_SEC_CODE
#include <MemMap.h>

#elif defined(RTE_STOP_SEC_CODE)
#undef RTE_STOP_SEC_CODE
#define STOP_SEC_CODE
#include <MemMap.h>

#elif defined(RTE_START_SEC_CONST_UNSPECIFIED) ||                              \
    defined(RTE_START_SEC_CONST_8) || defined(RTE_START_SEC_CONST_16) ||       \
    defined(RTE_START_SEC_CONST_32)
#undef RTE_START_SEC_CONST_UNSPECIFIED
#undef RTE_START_SEC_CONST_8
#undef RTE_START_SEC_CONST_16
#undef RTE_START_SEC_CONST_32
#define START_SEC_CONST_UNSPECIFIED
#include <MemMap.h>

#elif defined(RTE_STOP_SEC_CONST_UNSPECIFIED) ||                               \
    defined(RTE_STOP_SEC_CONST_8) || defined(RTE_STOP_SEC_CONST_16) ||         \
    defined(RTE_STOP_SEC_CONST_32)
#undef RTE_STOP_SEC_CONST_UNSPECIFIED
#undef RTE_STOP_SEC_CONST_8
#undef RTE_STOP_SEC_CONST_16
#undef RTE_STOP_SEC_CONST_32
#define STOP_SEC_CONST_UNSPECIFIED
#include <MemMap.h>

#elif defined(RTE_START_SEC_VAR_INIT_UNSPECIFIED) ||                           \
    defined(RTE_START_SEC_VAR_INIT_8) || defined(RTE_START_SEC_VAR_INIT_16) || \
    defined(RTE_START_SEC_VAR_INIT_32)
#undef RTE_START_SEC_VAR_INIT_UNSPECIFIED
#undef RTE_START_SEC_VAR_INIT_8
#undef RTE_START_SEC_VAR_INIT_16
#undef RTE_START_SEC_VAR_INIT_32
#define START_SEC_VAR_INIT_UNSPECIFIED
#include <MemMap.h>

#elif defined(RTE_STOP_SEC_VAR_INIT_UNSPECIFIED) ||                            \
    defined(RTE_STOP_SEC_VAR_INIT_8) || defined(RTE_STOP_SEC_VAR_INIT_16) ||   \
    defined(RTE_STOP_SEC_VAR_INIT_32)
#undef RTE_STOP_SEC_VAR_INIT_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_INIT_8
#undef RTE_STOP_SEC_VAR_INIT_16
#undef RTE_STOP_SEC_VAR_INIT_32
#define STOP_SEC_VAR_INIT_UNSPECIFIED
#include <MemMap.h>

#elif defined(RTE_START_SEC_VAR_CLEARED_UNSPECIFIED) ||                        \
    defined(RTE_START_SEC_VAR_CLEARED_8) ||                                    \
    defined(RTE_START_SEC_VAR_CLEARED_16) ||                                   \
    defined(RTE_START_SEC_VAR_CLEARED_32)
#undef RTE_START_SEC_VAR_CLEARED_UNSPECIFIED
#undef RTE_START_SEC_VAR_CLEARED_8
#undef RTE_START_SEC_VAR_CLEARED_16
#undef RTE_START_SEC_VAR_CLEARED_32
#define START_SEC_VAR_CLEARED_UNSPECIFIED
#include <MemMap.h>

#elif defined(RTE_STOP_SEC_VAR_CLEARED_UNSPECIFIED) ||                         \
    defined(RTE_STOP_SEC_VAR_CLEARED_8) ||                                     \
    defined(RTE_STOP_SEC_VAR_CLEARED_16) ||                                    \
    defined(RTE_STOP_SEC_VAR_CLEARED_32)
#undef RTE_STOP_SEC_VAR_CLEARED_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_CLEARED_8
#undef RTE_STOP_SEC_VAR_CLEARED_16
#undef RTE_STOP_SEC_VAR_CLEARED_32
#define STOP_SEC_VAR_CLEARED_UNSPECIFIED
#include <MemMap.h>

#elif defined(RTE_START_SEC_VAR_NO_INIT_UNSPECIFIED) ||                        \
    defined(RTE_START_SEC_VAR_NO_INIT_8) ||                                    \
    defined(RTE_START_SEC_VAR_NO_INIT_16) ||                                   \
    defined(RTE_START_SEC_VAR_NO_INIT_32)
#undef RTE_START_SEC_VAR_NO_INIT_UNSPECIFIED
#undef RTE_START_SEC_VAR_NO_INIT_8
#undef RTE_START_SEC_VAR_NO_INIT_16
#undef RTE_START_SEC_VAR_NO_INIT_32
#define START_SEC_VAR_NO_INIT_UNSPECIFIED
#include <MemMap.h>

#elif defined(RTE_STOP_SEC_VAR_NO_INIT_UNSPECIFIED) ||                         \
    defined(RTE_STOP_SEC_VAR_NO_INIT_8) ||                                     \
    defined(RTE_STOP_SEC_VAR_NO_INIT_16) ||                                    \
    defined(RTE_STOP_SEC_VAR_NO_INIT_32)
#undef RTE_STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#undef RTE_STOP_SEC_VAR_NO_INIT_8
#undef RTE_STOP_SEC_VAR_NO_INIT_16
#undef RTE_STOP_SEC_VAR_NO_INIT_32
#define STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#include <MemMap.h>

#else
#error "Rte_MemMap.h: unknown or missing AUTOSAR RTE memory section macro"
#endif
