#include <stdarg.h>
#include <stdint.h>
#include "IfxCpu_IntrinsicsRustAuto.h"

/* Simulated AURIX SFR register union matching Infineon iLLD layout. */
typedef union {
  uint32_t U;
  struct {
    uint32_t mode : 3;
    uint32_t en : 1;
    uint32_t prio : 8;
    uint32_t status : 4;
    uint32_t reserved : 16;
  } B;
} IfxTest_CtrlReg;

typedef struct {
  uint32_t a;
  uint32_t b;
} TaskingPair;

typedef struct {
  const int32_t *p;
  int32_t n;
} TaskingMixedPI;

typedef struct {
  uint32_t w[4];
} TaskingBig;

typedef uint32_t (*TaskingFnPtr)(uint32_t x, uint32_t y);

__a0 volatile uint32_t g_illd_a0_var = 0x11223344u;
__a1 const uint32_t g_illd_a1_const = 0x55667788u;
__a8 volatile uint32_t g_illd_a8_var = 0x99AABBCCu;
__a9 volatile uint32_t g_illd_a9_var = 0xDDEEFF00u;

volatile uint32_t g_sfr_mock = 0x00001001u;
volatile uint32_t g_swap_word = 0x00000010u;

static uint32_t cb_add_mul(uint32_t x, uint32_t y) { return x * 3u + y; }

uint32_t illd_test_intrinsics(uint32_t core_id) {
  uint32_t ok = 0u;

  /* 1. __disable_and_save / __restore + __mfcr(CORE_ID) */
  uint32_t istate = __disable_and_save();
  uint32_t cid = __mfcr(0xFE1Cu);
  __restore(istate);
  if (cid == core_id)
    ok |= (1u << 0);

  /* 2. __ldmst & __imaskldmst on simulated SFR register */
  g_sfr_mock = 0x00001001u;
  __ldmst(&g_sfr_mock, 0x000000F0u, 0x000000A0u);
  if (g_sfr_mock == 0x000010A1u)
    ok |= (1u << 1);

  __imaskldmst(&g_sfr_mock, 0x5u, 8, 4);
  if (g_sfr_mock == 0x000015A1u)
    ok |= (1u << 2);

  /* 3. __swap & __cmpAndSwap & __swapmskw */
  g_swap_word = 0x00000010u;
  uint32_t old = __swap(&g_swap_word, 0x00000025u);
  uint32_t cas = __cmpAndSwap(&g_swap_word, 0x00000099u, 0x00000025u);
  uint32_t msk = __swapmskw(&g_swap_word, 0x00000006u, 0x0000000Fu);
  if (old == 0x10u && cas == 0x25u && msk == 0x99u && g_swap_word == 0x96u)
    ok |= (1u << 3);

  /* 4. __extru, __extr, __ins, __insn */
  uint32_t ex_u = __extru(0xABCD1234u, 8, 8);
  int32_t ex_s = __extr((int32_t)0x000000F0u, 4, 4);
  uint32_t ins_v = __ins(0x00000000u, 3, 0x00000080u, 7);
  uint32_t insn_v = __insn(0x00000008u, 3, 0x00000080u, 7);
  if (ex_u == 0x12u && ex_s == -1 && ins_v == 0x8u && insn_v == 0x0u)
    ok |= (1u << 4);

  /* 5. __satb, __satbu, __sath, __sathu, __min, __max, __clz */
  if (__satb(300) == 127 && __satb(-300) == -128 && __satbu(300u) == 255u &&
      __sath(70000) == 32767 && __sathu(70000u) == 65535u &&
      __min(-3, 5) == -3 && __max(-3, 5) == 5 && __clz(0x00010000) == 15u)
    ok |= (1u << 5);

  /* 6. __crc32 deterministic check (verify non-trivial output == self-consistent) */
  uint32_t c1 = __crc32(0xFFFFFFFFu, 0x12345678u);
  uint32_t c2 = __crc32(0xFFFFFFFFu, 0x12345678u);
  uint32_t c3 = __crc32(0xFFFFFFFFu, 0x12345679u);
  if (c1 != 0xFFFFFFFFu && c1 == c2 && c1 != c3)
    ok |= (1u << 6);

  /* 7. A0/A1/A8/A9 SDA variables */
  if (g_illd_a0_var == 0x11223344u && g_illd_a1_const == 0x55667788u &&
      g_illd_a8_var == 0x99AABBCCu && g_illd_a9_var == 0xDDEEFF00u)
    ok |= (1u << 7);

  /* 8. iLLD bitfield union */
  IfxTest_CtrlReg reg;
  reg.U = 0u;
  reg.B.mode = 5u;
  reg.B.en = 1u;
  reg.B.prio = 0x3Cu;
  reg.B.status = 0xAu;
  if (reg.U == 0x0000A3CDu)
    ok |= (1u << 8);

  return ok;
}

uint32_t illd_eabi_fnptr(TaskingFnPtr fn, uint32_t x, uint32_t y) {
  return fn(x, y);
}

TaskingPair illd_eabi_pair(uint32_t a, uint32_t b) {
  TaskingPair p = {a + 5u, b + 9u};
  return p;
}

int32_t illd_eabi_mixed(TaskingMixedPI m) { return m.p ? (*m.p + m.n) : m.n; }

TaskingBig illd_eabi_big(uint32_t seed) {
  TaskingBig b = {{seed, seed + 1u, seed + 2u, seed + 3u}};
  return b;
}

uint32_t illd_eabi_varargs(uint32_t n, ...) {
  va_list ap;
  va_start(ap, n);
  uint32_t s = 0u;
  for (uint32_t i = 0u; i < n; ++i)
    s += va_arg(ap, uint32_t);
  va_end(ap);
  return s;
}

uint32_t illd_run_all(void) {
  uint32_t ok = illd_test_intrinsics(__mfcr(0xFE1Cu));
  int32_t x = 14;
  TaskingPair p = illd_eabi_pair(10u, 20u);
  TaskingMixedPI m = {&x, 6};
  TaskingBig b = illd_eabi_big(10u);
  if (illd_eabi_fnptr(cb_add_mul, 4u, 7u) == 19u && p.a == 15u && p.b == 29u &&
      illd_eabi_mixed(m) == 20 && (b.w[0] + b.w[1] + b.w[2] + b.w[3]) == 46u &&
      illd_eabi_varargs(4u, 10u, 20u, 30u, 40u) == 100u)
    ok |= (1u << 9);
  return ok;
}
