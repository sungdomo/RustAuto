#ifndef COMPILER_H
#define COMPILER_H

/*
 * RustAuto AUTOSAR Classic 4.x Compiler.h (SWS_CompilerAbstraction, opt-in).
 *
 * Targets:
 *   - Infineon AURIX TriCore (__TRICORE__, __TC162__, __TC18__)
 *   - Renesas RH850 (__RH850__, __RH850G3M__, __RH850G3KH__, __RH850G4MH__,
 *                    __RH850_ABI_CCRH__)
 */

#include <Compiler_Cfg.h>

#define COMPILER_VENDOR_ID 0x0000U
#define COMPILER_MODULE_ID 198U
#define COMPILER_AR_RELEASE_MAJOR_VERSION 4U
#define COMPILER_AR_RELEASE_MINOR_VERSION 4U
#define COMPILER_AR_RELEASE_REVISION_VERSION 0U
#define COMPILER_SW_MAJOR_VERSION 1U
#define COMPILER_SW_MINOR_VERSION 0U
#define COMPILER_SW_PATCH_VERSION 0U

/* RustAuto compiler and target identification */
#ifndef _RUSTAUTO_C_COMPILER_
#define _RUSTAUTO_C_COMPILER_
#endif

#if defined(__TRICORE__)
#ifndef _RUSTAUTO_C_TRICORE_
#define _RUSTAUTO_C_TRICORE_
#endif
#if defined(__TC18__)
#define _RUSTAUTO_TRICORE_CORE_ 0x180U
#elif defined(__TC162__)
#define _RUSTAUTO_TRICORE_CORE_ 0x162U
#endif
#elif defined(__RH850__)
#ifndef _RUSTAUTO_C_RH850_
#define _RUSTAUTO_C_RH850_
#endif
#if defined(__RH850_ABI_CCRH__)
#ifndef _RUSTAUTO_RH850_ABI_CCRH_
#define _RUSTAUTO_RH850_ABI_CCRH_
#endif
#endif
#if defined(__RH850G4MH__)
#define _RUSTAUTO_RH850_CORE_ 4U
#elif defined(__RH850G3KH__)
#define _RUSTAUTO_RH850_CORE_ 31U
#elif defined(__RH850G3M__)
#define _RUSTAUTO_RH850_CORE_ 3U
#endif
#endif

/* AUTOSAR Classic 4.x storage class and keyword abstractions */
#ifndef AUTOMATIC
#define AUTOMATIC
#endif

#ifndef TYPEDEF
#define TYPEDEF
#endif

#ifndef NULL_PTR
#ifdef __cplusplus
#define NULL_PTR nullptr
#else
#define NULL_PTR ((void *)0)
#endif
#endif

#ifndef INLINE
#define INLINE inline
#endif

#ifndef LOCAL_INLINE
#define LOCAL_INLINE static inline
#endif

#ifndef STATIC
#define STATIC static
#endif

/* AUTOSAR Classic 4.x function, pointer, constant, and variable macros */
#define FUNC(rettype, memclass) rettype

#define FUNC_P2CONST(rettype, ptrclass, memclass) const rettype *

#define FUNC_P2VAR(rettype, ptrclass, memclass) rettype *

#define P2VAR(ptrtype, memclass, ptrclass) ptrtype *

#define P2CONST(ptrtype, memclass, ptrclass) const ptrtype *

#define CONSTP2VAR(ptrtype, memclass, ptrclass) ptrtype *const

#define CONSTP2CONST(ptrtype, memclass, ptrclass) const ptrtype *const

#define P2FUNC(rettype, ptrclass, fctname) rettype(*fctname)

#define CONSTP2FUNC(rettype, ptrclass, fctname) rettype(*const fctname)

#define CONST(consttype, memclass) const consttype

#define VAR(vartype, memclass) vartype

#endif /* COMPILER_H */
