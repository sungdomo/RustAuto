#include <Std_Types.h>
#include <Rte_Type.h>
#include <Det.h>
#include <Os.h>

_Static_assert(CPU_TYPE == CPU_TYPE_32, "CPU_TYPE must be CPU_TYPE_32");
_Static_assert(CPU_BIT_ORDER == LSB_FIRST, "CPU_BIT_ORDER must be LSB_FIRST");
_Static_assert(CPU_BYTE_ORDER == LOW_BYTE_FIRST, "CPU_BYTE_ORDER must be LOW_BYTE_FIRST");
_Static_assert(sizeof(boolean) == 1, "boolean size");
_Static_assert(sizeof(sint8) == 1 && sizeof(uint8) == 1, "8-bit int size");
_Static_assert(sizeof(sint16) == 2 && sizeof(uint16) == 2, "16-bit int size");
_Static_assert(sizeof(sint32) == 4 && sizeof(uint32) == 4, "32-bit int size");
_Static_assert(sizeof(sint64) == 8 && sizeof(uint64) == 8, "64-bit int size");
_Static_assert(sizeof(float32) == 4, "float32 size");
_Static_assert(sizeof(float64) == 8, "float64 size");
_Static_assert(sizeof(Std_ReturnType) == 1, "Std_ReturnType size");
_Static_assert(sizeof(Std_VersionInfoType) == 8, "Std_VersionInfoType size");
_Static_assert(RTE_E_OK == E_OK, "RTE_E_OK == E_OK");
_Static_assert(sizeof(TaskType) == 2 && sizeof(TickType) == 4, "OS types");

#define BSW_START_SEC_CONST_32
#include <Bsw_MemMap.h>
STATIC CONST(uint32, BSW_CONST) k_autosar_offset = 10U;
#define BSW_STOP_SEC_CONST_32
#include <Bsw_MemMap.h>

#define RTE_START_SEC_VAR_INIT_32
#include <Rte_MemMap.h>
STATIC VAR(uint32, RTE_VAR_INIT) g_autosar_acc = 5U;
#define RTE_STOP_SEC_VAR_INIT_32
#include <Rte_MemMap.h>

#define SWC_START_SEC_VAR_CLEARED_32
#include <Swc_MemMap.h>
STATIC VAR(uint32, SWC_VAR_CLEARED) g_autosar_zero = 0U;
#define SWC_STOP_SEC_VAR_CLEARED_32
#include <Swc_MemMap.h>

#define BSW_START_SEC_VAR_NO_INIT_UNSPECIFIED
#include <MemMap.h>
STATIC VAR(uint32, BSW_VAR_NO_INIT) g_autosar_noinit;
#define BSW_STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#include <MemMap.h>

typedef P2FUNC(Std_ReturnType, BSW_CODE, AutosarOpFn)(
    P2VAR(uint32, AUTOMATIC, APPL_DATA) value,
    P2CONST(uint32, AUTOMATIC, APPL_CONST) delta);

LOCAL_INLINE FUNC(uint32, BSW_CODE) add_u32(uint32 a, uint32 b) {
  return a + b;
}

#define BSW_START_SEC_CODE
#include <MemMap.h>
STATIC FUNC(Std_ReturnType, BSW_CODE) apply_delta(
    P2VAR(uint32, AUTOMATIC, APPL_DATA) value,
    P2CONST(uint32, AUTOMATIC, APPL_CONST) delta) {
  if ((value == NULL_PTR) || (delta == NULL_PTR)) {
    return E_NOT_OK;
  }
  *value = add_u32(*value, *delta);
  return E_OK;
}

STATIC FUNC(Std_ReturnType, BSW_CODE) run_check(
    CONSTP2VAR(uint32, AUTOMATIC, APPL_DATA) out,
    CONSTP2CONST(uint32, AUTOMATIC, APPL_CONST) extra) {
  AutosarOpFn op = apply_delta;
  if ((out == NULL_PTR) || (extra == NULL_PTR)) {
    return E_NOT_OK;
  }
  g_autosar_noinit = 3U;
  *out = g_autosar_acc + g_autosar_zero + g_autosar_noinit + *extra;
  return op(out, &k_autosar_offset);
}
#define BSW_STOP_SEC_CODE
#include <MemMap.h>

int main(void) {
  VAR(uint32, AUTOMATIC) out = 0U;
  CONST(uint32, AUTOMATIC) extra = 4U;

  if (run_check(NULL_PTR, &extra) != E_NOT_OK) {
    return 1;
  }
  if (run_check(&out, &extra) != E_OK) {
    return 2;
  }
  /* 5 + 0 + 3 + 4 + 10 == 22 */
  if (out != 22U) {
    return 3;
  }
  if ((STD_ON != 1U) || (STD_OFF != 0U) || (STD_HIGH != 1U) || (STD_LOW != 0U) ||
      (STD_ACTIVE != 1U) || (STD_IDLE != 0U) || (TRUE != 1U) || (FALSE != 0U)) {
    return 4;
  }
  return 0;
}
