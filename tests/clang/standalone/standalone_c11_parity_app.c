#include <fenv.h>
#include <math.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <wchar.h>

static uint32_t hash_u32(uint32_t h, uint32_t v) {
  return (h ^ v) * 16777619u;
}

static int call_vsscanf(const char *s, const char *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  int r = vsscanf(s, fmt, ap);
  va_end(ap);
  return r;
}

int main(void) {
  uint32_t h = 2166136261u;

  /* 1. Single-rounding fma / fmaf edge cases (cancellation + subnormals). */
  float ff1 = fmaf(1.0f + 0x1.0p-23f, 1.0f - 0x1.0p-23f, -1.0f);
  if (ff1 != -0x1.0p-46f)
    return 1;
  double fd1 = fma(1.0 + 0x1.0p-52, 1.0 - 0x1.0p-52, -1.0);
  if (fd1 != -0x1.0p-104)
    return 2;
  double fd2 = fma(0x1.0p1023, 2.0, -0x1.0p1023);
  if (fd2 != 0x1.0p1023)
    return 3;
  h = hash_u32(h, 0xF1A0u);

  /* 2. Expanded C11 math.h functions (double + float). */
  double ip = 0.0;
  double fp = modf(-3.75, &ip);
  float ipf = 0.0f;
  float fpf = modff(2.25f, &ipf);
  int msum = (int)(asin(0.5) * 1000.0) + (int)(asinf(0.5f) * 1000.0f)
           + (int)(acos(0.5) * 1000.0) + (int)(acosf(0.5f) * 1000.0f)
           + (int)(sinh(1.0) * 1000.0) + (int)(sinhf(1.0f) * 1000.0f)
           + (int)(cosh(1.0) * 1000.0) + (int)(coshf(1.0f) * 1000.0f)
           + (int)(tanh(0.5) * 1000.0) + (int)(tanhf(0.5f) * 1000.0f)
           + (int)(log10(1000.0) * 100.0) + (int)(log10f(100.0f) * 100.0f)
           + (int)(log2(32.0) * 100.0) + (int)(log2f(16.0f) * 100.0f)
           + (int)(exp2(6.0)) + (int)(exp2f(5.0f))
           + (int)(hypot(3.0, 4.0) * 10.0) + (int)(hypotf(5.0f, 12.0f) * 10.0f)
           + (int)(ip * 10.0 + fp * 100.0) + (int)(ipf * 10.0f + fpf * 100.0f);
  h = hash_u32(h, (uint32_t)msum);

  /* 3. strtoll, strtoull, strtod, strtof, rand, srand */
  char *end = NULL;
  long long sll = strtoll("-123456789012", &end, 10);
  unsigned long long ull = strtoull("0x123456789abc", &end, 0);
  double dv = strtod("  -42.5e1", &end);
  float fv = strtof("3.25", &end);
  h = hash_u32(h, (uint32_t)(sll & 0xFFFFFFFFLL));
  h = hash_u32(h, (uint32_t)(ull & 0xFFFFFFFFULL));
  h = hash_u32(h, (uint32_t)(int)dv + (uint32_t)(int)(fv * 100.0f));

  srand(77u);
  int r1 = rand();
  srand(77u);
  int r2 = rand();
  if (r1 != r2 || r1 < 0 || r1 > RAND_MAX)
    return 4;
  h = hash_u32(h, 0x5241u);

  /* 4. sscanf / vsscanf */
  char tag[16];
  int iv = 0;
  unsigned int xv = 0;
  double sv = 0.0;
  int n1 = sscanf("CAN -99 0x1f 12.5", "%15s %d %x %lf", tag, &iv, &xv, &sv);
  int v2 = 0;
  int n2 = call_vsscanf("skip 55", "%*s %d", &v2);
  if (n1 != 4 || n2 != 1 || strcmp(tag, "CAN") != 0 || iv != -99 || xv != 0x1fu || v2 != 55)
    return 5;
  h = hash_u32(h, (uint32_t)(iv + (int)xv + (int)(sv * 10.0) + v2));

  /* 5. <time.h>, <fenv.h>, <wchar.h> */
  struct timespec ts;
  if (timespec_get(&ts, TIME_UTC) != TIME_UTC)
    return 6;
  h = hash_u32(h, (uint32_t)(int)difftime((time_t)200, (time_t)125));
  struct tm t;
  memset(&t, 0, sizeof(t));
  t.tm_year = 126;
  t.tm_mon = 5;
  t.tm_mday = 10;
  t.tm_hour = 8;
  t.tm_min = 15;
  time_t ep = mktime(&t);
  struct tm *gm = gmtime(&ep);
  if (!gm || gm->tm_mon != 5 || gm->tm_mday != 10)
    return 6;
  h = hash_u32(h, (uint32_t)(gm->tm_year + gm->tm_mday));

  fenv_t env;
  if (fegetenv(&env) != 0 || fegetround() != FE_TONEAREST)
    return 6;
  feclearexcept(FE_ALL_EXCEPT);
  feraiseexcept(FE_INEXACT);
  if ((fetestexcept(FE_INEXACT) & FE_INEXACT) == 0)
    return 6;
  if (fesetround(FE_DOWNWARD) != 0 || fegetround() != FE_DOWNWARD)
    return 6;
  if (fesetround(FE_UPWARD) != 0 || fegetround() != FE_UPWARD)
    return 6;
  if (fesetround(FE_TOWARDZERO) != 0 || fegetround() != FE_TOWARDZERO)
    return 6;
#if defined(__RH850__) && defined(__RH850_FPU__)
  /* Verify hardware FPU rounding mode affects arithmetic results on RH850. */
  volatile float fe_a = 1.0f;
  volatile float fe_b = 3.0f;
  volatile float fe_neg_a = -1.0f;
  if (fesetround(FE_DOWNWARD) != 0 || fegetround() != FE_DOWNWARD)
    return 6;
  volatile float q_down = fe_a / fe_b;
  if (fesetround(FE_UPWARD) != 0 || fegetround() != FE_UPWARD)
    return 6;
  volatile float q_up = fe_a / fe_b;
  if (!(q_down < q_up))
    return 6;
  if (fesetround(FE_TOWARDZERO) != 0 || fegetround() != FE_TOWARDZERO)
    return 6;
  volatile float q_neg_tz = fe_neg_a / fe_b;
  if (fesetround(FE_DOWNWARD) != 0)
    return 6;
  volatile float q_neg_dn = fe_neg_a / fe_b;
  if (!(q_neg_dn < q_neg_tz))
    return 6;
  /* Verify real hardware FPU fault (division by zero) appears in fetestexcept. */
  feclearexcept(FE_ALL_EXCEPT);
  volatile float fe_zero = 0.0f;
  volatile float fe_inf = fe_a / fe_zero;
  (void)fe_inf;
  if ((fetestexcept(FE_DIVBYZERO) & FE_DIVBYZERO) == 0)
    return 6;
#endif
  if (fesetenv(&env) != 0)
    return 6;

  wchar_t wbuf[8];
  wmemset(wbuf, (wchar_t)'X', 4u);
  wbuf[4] = (wchar_t)0;
  h = hash_u32(h, (uint32_t)wcslen(wbuf) + (uint32_t)wbuf[0]);

  /* 6. <stdatomic.h> 32-bit and 64-bit C11 atomics */
  _Static_assert(sizeof(_Atomic uint64_t) == sizeof(uint64_t),
                 "_Atomic uint64_t size must match uint64_t");
  _Static_assert(_Alignof(_Atomic uint64_t) == 8u,
                 "_Atomic uint64_t must be 8-byte aligned for C++17 ABI parity");
  _Atomic uint32_t a32 = 10u;
  atomic_store(&a32, 20u);
  if (atomic_load(&a32) != 20u)
    return 6;
  if (atomic_exchange(&a32, 30u) != 20u || atomic_load(&a32) != 30u)
    return 6;
  uint32_t exp32 = 25u;
  if (atomic_compare_exchange_strong(&a32, &exp32, 40u) || exp32 != 30u)
    return 6;
  if (!atomic_compare_exchange_strong(&a32, &exp32, 40u) || atomic_load(&a32) != 40u)
    return 6;
  if (atomic_fetch_add(&a32, 5u) != 40u || atomic_fetch_sub(&a32, 3u) != 45u)
    return 6;
  if (atomic_fetch_or(&a32, 0x100u) != 42u || atomic_fetch_and(&a32, 0x10Fu) != (42u | 0x100u))
    return 6;
  if (atomic_fetch_xor(&a32, 0x05u) != ((42u | 0x100u) & 0x10Fu))
    return 6;
  h = hash_u32(h, atomic_load(&a32));

  _Atomic uint64_t a64;
  atomic_init(&a64, 0x00000000FFFFFFF0ULL);
  atomic_store_explicit(&a64, 0x00000000FFFFFFFEULL, memory_order_release);
  if (atomic_load_explicit(&a64, memory_order_acquire) != 0x00000000FFFFFFFEULL)
    return 6;
  if (atomic_fetch_add(&a64, 4ULL) != 0x00000000FFFFFFFEULL)
    return 6;
  if (atomic_load(&a64) != 0x0000000100000002ULL)
    return 6;
  if (atomic_fetch_sub(&a64, 3ULL) != 0x0000000100000002ULL)
    return 6;
  if (atomic_load(&a64) != 0x00000000FFFFFFFFULL)
    return 6;
  if (atomic_exchange(&a64, 0x123456789ABCDEF0ULL) != 0x00000000FFFFFFFFULL)
    return 6;
  uint64_t exp64 = 0ULL;
  if (atomic_compare_exchange_strong(&a64, &exp64, 1ULL) ||
      exp64 != 0x123456789ABCDEF0ULL)
    return 6;
  if (!atomic_compare_exchange_strong(&a64, &exp64, 0x0F0F0F0F0F0F0F0FULL))
    return 6;
  if (atomic_fetch_or(&a64, 0xF000000000000001ULL) != 0x0F0F0F0F0F0F0F0FULL)
    return 6;
  if (atomic_fetch_and(&a64, 0xFFFFFFFF0000FFFFULL) != 0xFF0F0F0F0F0F0F0FULL)
    return 6;
  if (atomic_fetch_xor(&a64, 0x0000000000000F0FULL) != 0xFF0F0F0F00000F0FULL)
    return 6;
  uint64_t fin64 = atomic_load(&a64);
  if (fin64 != 0xFF0F0F0F00000000ULL)
    return 6;
  h = hash_u32(h, (uint32_t)(fin64 >> 32) ^ (uint32_t)fin64);

  atomic_flag flag = ATOMIC_FLAG_INIT;
  if (atomic_flag_test_and_set(&flag) || !atomic_flag_test_and_set(&flag))
    return 6;
  atomic_flag_clear(&flag);
  if (atomic_flag_test_and_set_explicit(&flag, memory_order_acq_rel))
    return 6;
  atomic_thread_fence(memory_order_seq_cst);
  atomic_signal_fence(memory_order_acq_rel);
  h = hash_u32(h, 0xA701u);

  return (int)((h % 120u) + 7u);
}
