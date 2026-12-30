#ifndef RTE_TYPE_H
#define RTE_TYPE_H

/*
 * RustAuto AUTOSAR Classic 4.x Rte_Type.h (SWS_Rte, opt-in).
 *
 * Provides standard RTE status codes and base instance handle types for
 * SW-C/RTE integration without pulling in hosted standard headers.
 */

#include <Std_Types.h>

#define RTE_VENDOR_ID 0x0000U
#define RTE_MODULE_ID 2U
#define RTE_AR_RELEASE_MAJOR_VERSION 4U
#define RTE_AR_RELEASE_MINOR_VERSION 4U
#define RTE_AR_RELEASE_REVISION_VERSION 0U
#define RTE_SW_MAJOR_VERSION 1U
#define RTE_SW_MINOR_VERSION 0U
#define RTE_SW_PATCH_VERSION 0U

/* Standard AUTOSAR RTE return status codes */
#ifndef RTE_E_OK
#define RTE_E_OK ((Std_ReturnType)0x00U)
#endif

#ifndef RTE_E_INVALID
#define RTE_E_INVALID ((Std_ReturnType)0x01U)
#endif

#ifndef RTE_E_LOST_DATA
#define RTE_E_LOST_DATA ((Std_ReturnType)0x40U)
#endif

#ifndef RTE_E_MAX_AGE_EXCEEDED
#define RTE_E_MAX_AGE_EXCEEDED ((Std_ReturnType)0x40U)
#endif

#ifndef RTE_E_TIMEOUT
#define RTE_E_TIMEOUT ((Std_ReturnType)0x81U)
#endif

#ifndef RTE_E_LIMIT
#define RTE_E_LIMIT ((Std_ReturnType)0x82U)
#endif

#ifndef RTE_E_NO_DATA
#define RTE_E_NO_DATA ((Std_ReturnType)0x83U)
#endif

#ifndef RTE_E_TRANSMIT_ACK
#define RTE_E_TRANSMIT_ACK ((Std_ReturnType)0x84U)
#endif

#ifndef RTE_E_NEVER_RECEIVED
#define RTE_E_NEVER_RECEIVED ((Std_ReturnType)0x85U)
#endif

#ifndef RTE_E_UNCONNECTED
#define RTE_E_UNCONNECTED ((Std_ReturnType)0x86U)
#endif

/* Generic RTE component instance handle */
typedef P2CONST(void, TYPEDEF, RTE_CONST) Rte_Instance;

#endif /* RTE_TYPE_H */
