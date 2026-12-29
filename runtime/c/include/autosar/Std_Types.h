#ifndef STD_TYPES_H
#define STD_TYPES_H

/*
 * RustAuto AUTOSAR Classic 4.x Std_Types.h (SWS_StandardTypes, opt-in).
 */

#include <Compiler.h>
#include <Platform_Types.h>

#define STD_VENDOR_ID 0x0000U
#define STD_MODULE_ID 197U
#define STD_AR_RELEASE_MAJOR_VERSION 4U
#define STD_AR_RELEASE_MINOR_VERSION 4U
#define STD_AR_RELEASE_REVISION_VERSION 0U
#define STD_SW_MAJOR_VERSION 1U
#define STD_SW_MINOR_VERSION 0U
#define STD_SW_PATCH_VERSION 0U

/* Standard API return type */
typedef uint8 Std_ReturnType;

/* Standard module version information structure */
typedef struct {
  uint16 vendorID;
  uint16 moduleID;
  uint8 sw_major_version;
  uint8 sw_minor_version;
  uint8 sw_patch_version;
} Std_VersionInfoType;

/* OSEK / AUTOSAR OS StatusType guard */
#ifndef STATUSTYPEDEFINED
#define STATUSTYPEDEFINED
#define E_OK ((Std_ReturnType)0x00U)
typedef unsigned char StatusType;
#endif

#define E_NOT_OK ((Std_ReturnType)0x01U)

/* Physical and logical state constants */
#define STD_HIGH 0x01U
#define STD_LOW 0x00U

#define STD_ACTIVE 0x01U
#define STD_IDLE 0x00U

#define STD_ON 0x01U
#define STD_OFF 0x00U

#endif /* STD_TYPES_H */
