// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -std=c11 -ffreestanding -isystem %repo/runtime/c/include/autosar -Wall -Werror -O2 -S %s -o - | %FileCheck %s --check-prefixes=CHECK,TC,NOINIT-TASKING
// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc49x -std=c11 -ffreestanding -isystem %repo/runtime/c/include/autosar -DRUSTAUTO_MEMMAP_STYLE_HIGHTEC -Wall -Werror -O2 -S %s -o - | %FileCheck %s --check-prefixes=CHECK,TC,NOINIT-NAMED
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -std=c11 -ffreestanding -isystem %repo/runtime/c/include/autosar -Wall -Werror -O2 -S %s -o - | %FileCheck %s --check-prefixes=CHECK,RH,NOINIT-NAMED
// RUN: %clang --target=rh850-unknown-none-ccrh -mcpu=rh850g4mh -std=c11 -ffreestanding -isystem %repo/runtime/c/include/autosar -Wall -Werror -O2 -S %s -o - | %FileCheck %s --check-prefixes=CHECK,RH-CCRH,NOINIT-NAMED
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g3m -std=c11 -ffreestanding -isystem %repo/runtime/c/include/autosar -DRUSTAUTO_MEMMAP_STYLE_HIGHTEC -Wall -Werror -O2 -S %s -o - | %FileCheck %s --check-prefixes=CHECK,RH,NOINIT-NAMED
// RUN: %not %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -std=c11 -ffreestanding -isystem %repo/runtime/c/include/autosar -fsyntax-only -DTEST_MEMMAP_ERROR %s 2>&1 | %FileCheck %s --check-prefix=ERR-MEMMAP
// RUN: %not %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -std=c11 -ffreestanding -fsyntax-only %s 2>&1 | %FileCheck %s --check-prefix=ERR-OPTIN

// ERR-OPTIN: fatal error: 'Std_Types.h' file not found

#include <Std_Types.h>
#include <Rte_Type.h>
#include <Det.h>
#include <Os.h>

#if defined(TEST_MEMMAP_ERROR)
// ERR-MEMMAP: error: "MemMap.h: unknown or missing AUTOSAR memory section macro"
#include <MemMap.h>
#else

/* Verify target identification macros */
#if defined(__TRICORE__)
#if !defined(_RUSTAUTO_C_COMPILER_) || !defined(_RUSTAUTO_C_TRICORE_)
#error "Expected _RUSTAUTO_C_COMPILER_ and _RUSTAUTO_C_TRICORE_ on TriCore"
#endif
#elif defined(__RH850__)
#if !defined(_RUSTAUTO_C_COMPILER_) || !defined(_RUSTAUTO_C_RH850_)
#error "Expected _RUSTAUTO_C_COMPILER_ and _RUSTAUTO_C_RH850_ on RH850"
#endif
#if defined(__RH850_ABI_CCRH__) && !defined(_RUSTAUTO_RH850_ABI_CCRH_)
#error "Expected _RUSTAUTO_RH850_ABI_CCRH_ under CC-RH ABI"
#endif
#endif

/* Verify AUTOSAR Classic 4.x 32-bit little-endian platform model */
_Static_assert(CPU_TYPE == CPU_TYPE_32, "CPU_TYPE must be 32-bit");
_Static_assert(CPU_BIT_ORDER == LSB_FIRST, "CPU_BIT_ORDER must be LSB_FIRST");
_Static_assert(CPU_BYTE_ORDER == LOW_BYTE_FIRST, "CPU_BYTE_ORDER must be LOW_BYTE_FIRST");
_Static_assert(sizeof(boolean) == 1, "boolean must be 1 byte");
_Static_assert(sizeof(sint8) == 1 && sizeof(uint8) == 1, "8-bit integer size");
_Static_assert(sizeof(sint16) == 2 && sizeof(uint16) == 2, "16-bit integer size");
_Static_assert(sizeof(sint32) == 4 && sizeof(uint32) == 4, "32-bit integer size");
_Static_assert(sizeof(sint64) == 8 && sizeof(uint64) == 8, "64-bit integer size");
_Static_assert(sizeof(float32) == 4, "float32 must be 4 bytes");
_Static_assert(sizeof(float64) == 8, "float64 must be 8 bytes");
_Static_assert(sizeof(Std_ReturnType) == 1, "Std_ReturnType must be uint8");
_Static_assert(sizeof(VoidPtr) == 4 && sizeof(ConstVoidPtr) == 4, "32-bit pointers");
_Static_assert(RTE_E_OK == E_OK, "RTE_E_OK must equal E_OK");
_Static_assert(sizeof(TaskType) == 2 && sizeof(TickType) == 4, "OS types");

/* Verify MemMap.h and <Mip>_MemMap.h section placement for const, data, bss, noinit, and code */
#define BSW_START_SEC_CONST_32
#include <Bsw_MemMap.h>
CONST(uint32, BSW_CONST) autosar_calib_gain = 42U;
#define BSW_STOP_SEC_CONST_32
#include <Bsw_MemMap.h>

#define RTE_START_SEC_VAR_INIT_32
#include <Rte_MemMap.h>
VAR(uint32, RTE_VAR_INIT) autosar_state_init = 7U;
#define RTE_STOP_SEC_VAR_INIT_32
#include <Rte_MemMap.h>

#define SWC_START_SEC_VAR_CLEARED_32
#include <Swc_MemMap.h>
VAR(uint32, SWC_VAR_CLEARED) autosar_state_bss = 0U;
#define SWC_STOP_SEC_VAR_CLEARED_32
#include <Swc_MemMap.h>

#define BSW_START_SEC_VAR_NO_INIT_UNSPECIFIED
#include <MemMap.h>
VAR(uint32, BSW_VAR_NO_INIT) autosar_state_noinit;
#define BSW_STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#include <MemMap.h>

typedef P2FUNC(Std_ReturnType, BSW_CODE, AutosarStepFn)(
    P2VAR(uint32, AUTOMATIC, APPL_DATA) acc,
    P2CONST(uint32, AUTOMATIC, APPL_CONST) gain);

LOCAL_INLINE FUNC(uint32, BSW_CODE) autosar_scale_helper(uint32 v, uint32 g) {
  return v + g;
}

#define BSW_START_SEC_CODE
#include <MemMap.h>
STATIC FUNC(Std_ReturnType, BSW_CODE) autosar_step_impl(
    P2VAR(uint32, AUTOMATIC, APPL_DATA) acc,
    P2CONST(uint32, AUTOMATIC, APPL_CONST) gain) {
  if ((acc == NULL_PTR) || (gain == NULL_PTR)) {
    return E_NOT_OK;
  }
  *acc = autosar_scale_helper(*acc, *gain);
  return E_OK;
}

FUNC(Std_ReturnType, BSW_CODE) autosar_runnable(
    CONSTP2VAR(uint32, AUTOMATIC, APPL_DATA) out_val,
    CONSTP2CONST(uint32, AUTOMATIC, APPL_CONST) extra) {
  AutosarStepFn fn = autosar_step_impl;
  if ((out_val == NULL_PTR) || (extra == NULL_PTR)) {
    return E_NOT_OK;
  }
  *out_val = autosar_state_init + autosar_state_bss + *extra;
  return fn(out_val, &autosar_calib_gain);
}
#define BSW_STOP_SEC_CODE
#include <MemMap.h>

// CHECK: .section .text.autosar_code,"ax",@progbits
// TC: autosar_runnable:
// RH: autosar_runnable:
// RH-CCRH: _autosar_runnable:
// CHECK: .section .rodata.autosar_const,"a",@progbits
// TC: autosar_calib_gain:
// RH: autosar_calib_gain:
// RH-CCRH: _autosar_calib_gain:
// CHECK: .section .data.autosar_data,"aw",@progbits
// TC: autosar_state_init:
// RH: autosar_state_init:
// RH-CCRH: _autosar_state_init:
// CHECK: .section .bss.autosar_bss,"aw",@nobits
// TC: autosar_state_bss:
// RH: autosar_state_bss:
// RH-CCRH: _autosar_state_bss:
// NOINIT-TASKING: .section .noinit,"aw",@nobits
// NOINIT-NAMED: .section .noinit.autosar_noinit,"aw",@nobits
// TC: autosar_state_noinit:
// RH: autosar_state_noinit:
// RH-CCRH: _autosar_state_noinit:

#endif
