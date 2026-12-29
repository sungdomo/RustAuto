#ifndef PLATFORM_TYPES_H
#define PLATFORM_TYPES_H

/*
 * RustAuto AUTOSAR Classic 4.x Platform_Types.h (SWS_PlatformTypes, opt-in).
 *
 * Matches the 32-bit little-endian ILP32 data model for Infineon TriCore
 * (EABI) and Renesas RH850 (EABI and CC-RH ABI) without relying on hosted
 * standard library headers.
 */

#define PLATFORM_VENDOR_ID 0x0000U
#define PLATFORM_MODULE_ID 199U
#define PLATFORM_AR_RELEASE_MAJOR_VERSION 4U
#define PLATFORM_AR_RELEASE_MINOR_VERSION 4U
#define PLATFORM_AR_RELEASE_REVISION_VERSION 0U
#define PLATFORM_SW_MAJOR_VERSION 1U
#define PLATFORM_SW_MINOR_VERSION 0U
#define PLATFORM_SW_PATCH_VERSION 0U

/* Architecture width constants */
#define CPU_TYPE_8 8U
#define CPU_TYPE_16 16U
#define CPU_TYPE_32 32U
#define CPU_TYPE_64 64U

/* Bit order constants */
#define MSB_FIRST 0U
#define LSB_FIRST 1U

/* Byte order constants */
#define HIGH_BYTE_FIRST 0U
#define LOW_BYTE_FIRST 1U

/* Target platform characteristics: TriCore & RH850 are 32-bit little-endian */
#define CPU_TYPE CPU_TYPE_32
#define CPU_BIT_ORDER LSB_FIRST
#define CPU_BYTE_ORDER LOW_BYTE_FIRST

/* Boolean literal constants */
#ifndef TRUE
#define TRUE 1U
#endif

#ifndef FALSE
#define FALSE 0U
#endif

/* Standard AUTOSAR fixed-width integer and floating-point types */
typedef unsigned char boolean;

typedef signed char sint8;
typedef unsigned char uint8;
typedef signed short sint16;
typedef unsigned short uint16;
typedef signed int sint32;
typedef unsigned int uint32;
typedef signed long long sint64;
typedef unsigned long long uint64;

/* Minimum-width fast integer types */
typedef signed int sint8_least;
typedef unsigned int uint8_least;
typedef signed int sint16_least;
typedef unsigned int uint16_least;
typedef signed int sint32_least;
typedef unsigned int uint32_least;

/* IEEE-754 single and double precision floating-point types */
typedef float float32;
typedef double float64;

/* Generic pointer types */
typedef void *VoidPtr;
typedef const void *ConstVoidPtr;

#endif /* PLATFORM_TYPES_H */
