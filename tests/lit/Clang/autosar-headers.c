// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -std=c11 -ffreestanding -isystem %repo/runtime/c/include/autosar -Wall -Werror -O2 -S %s -o - | %FileCheck %s --check-prefixes=CHECK,TC,NOINIT-TASKING
// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc49x -std=c11 -ffreestanding -isystem %repo/runtime/c/include/autosar -DRUSTAUTO_MEMMAP_STYLE_HIGHTEC -Wall -Werror -O2 -S %s -o - | %FileCheck %s --check-prefixes=CHECK,TC,NOINIT-NAMED
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -std=c11 -ffreestanding -isystem %repo/runtime/c/include/autosar -Wall -Werror -O2 -S %s -o - | %FileCheck %s --check-prefixes=CHECK,RH,NOINIT-NAMED
// RUN: %clang --target=rh850-unknown-none-ccrh -mcpu=rh850g4mh -std=c11 -ffreestanding -isystem %repo/runtime/c/include/autosar -Wall -Werror -O2 -S %s -o - | %FileCheck %s --check-prefixes=CHECK,RH-CCRH,NOINIT-NAMED
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g3m -std=c11 -ffreestanding -isystem %repo/runtime/c/include/autosar -DRUSTAUTO_MEMMAP_STYLE_HIGHTEC -Wall -Werror -O2 -S %s -o - | %FileCheck %s --check-prefixes=CHECK,RH,NOINIT-NAMED
// RUN: %not %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -std=c11 -ffreestanding -isystem %repo/runtime/c/include/autosar -fsyntax-only -DTEST_MEMMAP_ERROR %s 2>&1 | %FileCheck %s --check-prefix=ERR-MEMMAP
// RUN: %not %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -std=c11 -ffreestanding -isystem %repo/runtime/c/include/autosar -fsyntax-only -DTEST_SWC_MEMMAP_ERROR %s 2>&1 | %FileCheck %s --check-prefix=ERR-SWC-MEMMAP
// RUN: %not %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -std=c11 -ffreestanding -isystem %repo/runtime/c/include/autosar -fsyntax-only -DTEST_BSW_MEMMAP_ERROR %s 2>&1 | %FileCheck %s --check-prefix=ERR-BSW-MEMMAP
// RUN: %not %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -std=c11 -ffreestanding -isystem %repo/runtime/c/include/autosar -fsyntax-only -DTEST_RTE_MEMMAP_ERROR %s 2>&1 | %FileCheck %s --check-prefix=ERR-RTE-MEMMAP
// RUN: %not %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -std=c11 -ffreestanding -fsyntax-only %s 2>&1 | %FileCheck %s --check-prefix=ERR-OPTIN

// ERR-OPTIN: fatal error: 'Std_Types.h' file not found

#include <Std_Types.h>
#include <Rte_Type.h>
#include <Det.h>
#include <Os.h>

#if defined(TEST_MEMMAP_ERROR)
// ERR-MEMMAP: error: "MemMap.h: unknown or missing AUTOSAR memory section macro"
#include <MemMap.h>
#elif defined(TEST_SWC_MEMMAP_ERROR)
// ERR-SWC-MEMMAP: error: "Swc_MemMap.h: unknown or missing AUTOSAR SW-C memory section macro"
#define SWC_START_SEC_BOGUS_UNKNOWN
#include <Swc_MemMap.h>
#elif defined(TEST_BSW_MEMMAP_ERROR)
// ERR-BSW-MEMMAP: error: "Bsw_MemMap.h: unknown or missing AUTOSAR BSW memory section macro"
#define BSW_START_SEC_BOGUS_UNKNOWN
#include <Bsw_MemMap.h>
#elif defined(TEST_RTE_MEMMAP_ERROR)
// ERR-RTE-MEMMAP: error: "Rte_MemMap.h: unknown or missing AUTOSAR RTE memory section macro"
#define RTE_START_SEC_BOGUS_UNKNOWN
#include <Rte_MemMap.h>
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

/* Verify FAST code/const/var, dedicated CALIB, per-core, and MPU-partition sections */
#define SWC_START_SEC_CODE_FAST
#include <Swc_MemMap.h>
FUNC(uint32, SWC_CODE) autosar_fast_runnable(uint32 v) { return v + 1U; }
#define SWC_STOP_SEC_CODE_FAST
#include <Swc_MemMap.h>

#define BSW_START_SEC_CODE_TC2
#include <Bsw_MemMap.h>
FUNC(uint32, BSW_CODE) autosar_tc2_runnable(uint32 v) { return v + 2U; }
#define BSW_STOP_SEC_CODE_TC2
#include <Bsw_MemMap.h>

#define RTE_START_SEC_CODE_ASIL_D
#include <Rte_MemMap.h>
FUNC(uint32, RTE_CODE) autosar_asild_runnable(uint32 v) { return v + 3U; }
#define RTE_STOP_SEC_CODE_ASIL_D
#include <Rte_MemMap.h>

#define SWC_START_SEC_CONST_FAST_32
#include <Swc_MemMap.h>
CONST(uint32, SWC_CONST) autosar_fast_const = 101U;
#define SWC_STOP_SEC_CONST_FAST_32
#include <Swc_MemMap.h>

#define BSW_START_SEC_CALIB_32
#include <Bsw_MemMap.h>
CONST(uint32, BSW_CONST) autosar_calib_param = 202U;
#define BSW_STOP_SEC_CALIB_32
#include <Bsw_MemMap.h>

#define RTE_START_SEC_VAR_FAST_INIT_32
#include <Rte_MemMap.h>
VAR(uint32, RTE_VAR_INIT) autosar_fast_init = 303U;
#define RTE_STOP_SEC_VAR_FAST_INIT_32
#include <Rte_MemMap.h>

#define SWC_START_SEC_VAR_FAST_CLEARED_32
#include <Swc_MemMap.h>
VAR(uint32, SWC_VAR_CLEARED) autosar_fast_bss = 0U;
#define SWC_STOP_SEC_VAR_FAST_CLEARED_32
#include <Swc_MemMap.h>

#define BSW_START_SEC_VAR_FAST_NO_INIT_32
#include <Bsw_MemMap.h>
VAR(uint32, BSW_VAR_NO_INIT) autosar_fast_noinit;
#define BSW_STOP_SEC_VAR_FAST_NO_INIT_32
#include <Bsw_MemMap.h>

#define SWC_START_SEC_VAR_INIT_TC1_32
#include <Swc_MemMap.h>
VAR(uint32, SWC_VAR_INIT) autosar_tc1_data = 11U;
#define SWC_STOP_SEC_VAR_INIT_TC1_32
#include <Swc_MemMap.h>

#define BSW_START_SEC_VAR_CLEARED_TC3_32
#include <Bsw_MemMap.h>
VAR(uint32, BSW_VAR_CLEARED) autosar_tc3_bss = 0U;
#define BSW_STOP_SEC_VAR_CLEARED_TC3_32
#include <Bsw_MemMap.h>

#define RTE_START_SEC_VAR_NO_INIT_TC4_32
#include <Rte_MemMap.h>
VAR(uint32, RTE_VAR_NO_INIT) autosar_tc4_noinit;
#define RTE_STOP_SEC_VAR_NO_INIT_TC4_32
#include <Rte_MemMap.h>

#define SWC_START_SEC_VAR_INIT_PE1_32
#include <Swc_MemMap.h>
VAR(uint32, SWC_VAR_INIT) autosar_pe1_data = 21U;
#define SWC_STOP_SEC_VAR_INIT_PE1_32
#include <Swc_MemMap.h>

#define BSW_START_SEC_VAR_CLEARED_PE2_32
#include <Bsw_MemMap.h>
VAR(uint32, BSW_VAR_CLEARED) autosar_pe2_bss = 0U;
#define BSW_STOP_SEC_VAR_CLEARED_PE2_32
#include <Bsw_MemMap.h>

#define SWC_START_SEC_CONST_QM_32
#include <Swc_MemMap.h>
CONST(uint32, SWC_CONST) autosar_qm_const = 31U;
#define SWC_STOP_SEC_CONST_QM_32
#include <Swc_MemMap.h>

#define BSW_START_SEC_VAR_INIT_ASIL_A_32
#include <Bsw_MemMap.h>
VAR(uint32, BSW_VAR_INIT) autosar_asila_data = 41U;
#define BSW_STOP_SEC_VAR_INIT_ASIL_A_32
#include <Bsw_MemMap.h>

#define RTE_START_SEC_VAR_CLEARED_ASIL_B_32
#include <Rte_MemMap.h>
VAR(uint32, RTE_VAR_CLEARED) autosar_asilb_bss = 0U;
#define RTE_STOP_SEC_VAR_CLEARED_ASIL_B_32
#include <Rte_MemMap.h>

#define START_SEC_VAR_NO_INIT_ASIL_C_32
#include <MemMap.h>
VAR(uint32, SWC_VAR_NO_INIT) autosar_asilc_noinit;
#define STOP_SEC_VAR_NO_INIT_ASIL_C_32
#include <MemMap.h>

// CHECK: .section .text.autosar_code,"ax",@progbits
// TC: autosar_runnable:
// RH: autosar_runnable:
// RH-CCRH: _autosar_runnable:
// CHECK: .section .text_fast.autosar_code_fast,"ax",@progbits
// TC: autosar_fast_runnable:
// RH: autosar_fast_runnable:
// RH-CCRH: _autosar_fast_runnable:
// CHECK: .section .pspr_code_tc2,"ax",@progbits
// TC: autosar_tc2_runnable:
// RH: autosar_tc2_runnable:
// RH-CCRH: _autosar_tc2_runnable:
// CHECK: .section .autosar_code_asil_d,"ax",@progbits
// TC: autosar_asild_runnable:
// RH: autosar_asild_runnable:
// RH-CCRH: _autosar_asild_runnable:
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
// CHECK: .section .srodata.autosar_const_fast,"a",@progbits
// TC: autosar_fast_const:
// RH: autosar_fast_const:
// RH-CCRH: _autosar_fast_const:
// CHECK: .section .cal_overlay,"a",@progbits
// TC: autosar_calib_param:
// RH: autosar_calib_param:
// RH-CCRH: _autosar_calib_param:
// CHECK: .section .sdata.autosar_var_fast,"aw",@progbits
// TC: autosar_fast_init:
// RH: autosar_fast_init:
// RH-CCRH: _autosar_fast_init:
// CHECK: .section .sbss.autosar_var_fast,"aw",@nobits
// TC: autosar_fast_bss:
// RH: autosar_fast_bss:
// RH-CCRH: _autosar_fast_bss:
// CHECK: .section .data_tc1,"aw",@progbits
// TC: autosar_tc1_data:
// RH: autosar_tc1_data:
// RH-CCRH: _autosar_tc1_data:
// CHECK: .section .bss_tc3,"aw",@nobits
// TC: autosar_tc3_bss:
// RH: autosar_tc3_bss:
// RH-CCRH: _autosar_tc3_bss:
// CHECK: .section .data_pe1,"aw",@progbits
// TC: autosar_pe1_data:
// RH: autosar_pe1_data:
// RH-CCRH: _autosar_pe1_data:
// CHECK: .section .bss_pe2,"aw",@nobits
// TC: autosar_pe2_bss:
// RH: autosar_pe2_bss:
// RH-CCRH: _autosar_pe2_bss:
// CHECK: .section .autosar_const_qm,"a",@progbits
// TC: autosar_qm_const:
// RH: autosar_qm_const:
// RH-CCRH: _autosar_qm_const:
// CHECK: .section .autosar_data_asil_a,"aw",@progbits
// TC: autosar_asila_data:
// RH: autosar_asila_data:
// RH-CCRH: _autosar_asila_data:
// CHECK: .section .autosar_bss_asil_b,"aw",@nobits
// TC: autosar_asilb_bss:
// RH: autosar_asilb_bss:
// RH-CCRH: _autosar_asilb_bss:
// NOINIT-TASKING: .section .noinit,"aw",@nobits
// NOINIT-NAMED: .section .noinit.autosar_noinit,"aw",@nobits
// TC: autosar_state_noinit:
// RH: autosar_state_noinit:
// RH-CCRH: _autosar_state_noinit:
// CHECK: .section .noinit.autosar_var_fast,"aw",@nobits
// TC: autosar_fast_noinit:
// RH: autosar_fast_noinit:
// RH-CCRH: _autosar_fast_noinit:
// CHECK: .section .noinit_tc4,"aw",@nobits
// TC: autosar_tc4_noinit:
// RH: autosar_tc4_noinit:
// RH-CCRH: _autosar_tc4_noinit:
// CHECK: .section .autosar_noinit_asil_c,"aw",@nobits
// TC: autosar_asilc_noinit:
// RH: autosar_asilc_noinit:
// RH-CCRH: _autosar_asilc_noinit:

#endif
