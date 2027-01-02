#include <errno.h>
#include <fenv.h>
#include <math.h>
#include <stdatomic.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include <time.h>
#include <wchar.h>

static int fail(int code) { return code; }

static int check_tm_eq(const struct tm *tm, int year, int mon, int mday,
                       int hour, int min, int sec, int wday, int yday) {
  return tm && tm->tm_year == year - 1900 && tm->tm_mon == mon &&
         tm->tm_mday == mday && tm->tm_hour == hour && tm->tm_min == min &&
         tm->tm_sec == sec && tm->tm_wday == wday && tm->tm_yday == yday &&
         tm->tm_isdst == 0;
}

static struct tm make_tm(int year, int mon, int mday, int hour, int min,
                         int sec) {
  struct tm t;
  t.tm_year = year - 1900;
  t.tm_mon = mon;
  t.tm_mday = mday;
  t.tm_hour = hour;
  t.tm_min = min;
  t.tm_sec = sec;
  t.tm_wday = -1;
  t.tm_yday = -1;
  t.tm_isdst = -1;
  return t;
}

int main(void) {
  /* <time.h> */
  clock_t c0 = clock();
  if (c0 != 0)
    return fail(1);
  struct timespec ts;
  if (timespec_get(&ts, TIME_UTC) != TIME_UTC || ts.tv_sec != 0 || ts.tv_nsec != 0)
    return fail(2);
  if (time(NULL) != 0)
    return fail(3);
  if (difftime((time_t)100, (time_t)40) != 60.0)
    return fail(4);

  struct tm t;
  t.tm_year = 2026 - 1900;
  t.tm_mon = 0;
  t.tm_mday = 15;
  t.tm_hour = 12;
  t.tm_min = 30;
  t.tm_sec = 45;
  t.tm_isdst = 0;
  time_t epoch = mktime(&t);
  struct tm *rt = gmtime(&epoch);
  if (!rt || rt->tm_year != 126 || rt->tm_mon != 0 || rt->tm_mday != 15 ||
      rt->tm_hour != 12 || rt->tm_min != 30 || rt->tm_sec != 45)
    return fail(5);

  /* Null pointer handling */
  if (gmtime(NULL) != NULL || mktime(NULL) != (time_t)-1)
    return fail(17);

  /* Unix epoch 1970-01-01 00:00:00 (Thursday) */
  t = make_tm(1970, 0, 1, 0, 0, 0);
  epoch = mktime(&t);
  if (epoch != (time_t)0 || !check_tm_eq(&t, 1970, 0, 1, 0, 0, 0, 4, 0))
    return fail(18);
  rt = gmtime(&epoch);
  if (!check_tm_eq(rt, 1970, 0, 1, 0, 0, 0, 4, 0))
    return fail(19);

  /* Leap days: 2000-02-29 (400-year leap), 2024-02-29, 2400-02-29 */
  t = make_tm(2000, 1, 29, 0, 0, 0);
  epoch = mktime(&t);
  if (epoch != (time_t)951782400LL ||
      !check_tm_eq(&t, 2000, 1, 29, 0, 0, 0, 2, 59))
    return fail(20);
  epoch += 86400LL;
  rt = gmtime(&epoch);
  if (!check_tm_eq(rt, 2000, 2, 1, 0, 0, 0, 3, 60))
    return fail(21);

  t = make_tm(2024, 1, 29, 23, 59, 59);
  epoch = mktime(&t);
  if (epoch != (time_t)1709251199LL ||
      !check_tm_eq(&t, 2024, 1, 29, 23, 59, 59, 4, 59))
    return fail(22);

  t = make_tm(2400, 1, 29, 12, 0, 0);
  epoch = mktime(&t);
  rt = gmtime(&epoch);
  if (!check_tm_eq(&t, 2400, 1, 29, 12, 0, 0, 2, 59) ||
      !check_tm_eq(rt, 2400, 1, 29, 12, 0, 0, 2, 59))
    return fail(23);

  /* Century non-leap boundaries: 1900 and 2100 (Feb 28 + 1 day == Mar 1) */
  t = make_tm(1900, 1, 28, 0, 0, 0);
  epoch = mktime(&t);
  if (epoch != (time_t)-2203977600LL ||
      !check_tm_eq(&t, 1900, 1, 28, 0, 0, 0, 3, 58))
    return fail(24);
  epoch += 86400LL;
  rt = gmtime(&epoch);
  if (!check_tm_eq(rt, 1900, 2, 1, 0, 0, 0, 4, 59))
    return fail(25);

  t = make_tm(2100, 1, 28, 0, 0, 0);
  epoch = mktime(&t);
  if (epoch != (time_t)4107456000LL ||
      !check_tm_eq(&t, 2100, 1, 28, 0, 0, 0, 0, 58))
    return fail(26);
  epoch += 86400LL;
  rt = gmtime(&epoch);
  if (!check_tm_eq(rt, 2100, 2, 1, 0, 0, 0, 1, 59))
    return fail(27);

  /* Negative pre-1970 timestamps */
  epoch = (time_t)-1LL;
  rt = gmtime(&epoch);
  if (!check_tm_eq(rt, 1969, 11, 31, 23, 59, 59, 3, 364))
    return fail(28);
  t = *rt;
  if (mktime(&t) != (time_t)-1LL)
    return fail(29);

  epoch = (time_t)-86400LL;
  rt = gmtime(&epoch);
  if (!check_tm_eq(rt, 1969, 11, 31, 0, 0, 0, 3, 364))
    return fail(30);

  t = make_tm(1968, 1, 29, 6, 7, 8);
  epoch = mktime(&t);
  rt = gmtime(&epoch);
  if (epoch != (time_t)-58038772LL ||
      !check_tm_eq(&t, 1968, 1, 29, 6, 7, 8, 4, 59) ||
      !check_tm_eq(rt, 1968, 1, 29, 6, 7, 8, 4, 59))
    return fail(31);

  /* Out-of-range tm_mon and denormalized fields */
  t = make_tm(2026, -1, 15, 0, 0, 0);
  epoch = mktime(&t);
  if (!check_tm_eq(&t, 2025, 11, 15, 0, 0, 0, 1, 348))
    return fail(32);

  t = make_tm(2026, -13, 1, 0, 0, 0);
  epoch = mktime(&t);
  if (!check_tm_eq(&t, 2024, 11, 1, 0, 0, 0, 0, 335))
    return fail(33);

  t = make_tm(2026, 25, 1, 0, 0, 0);
  epoch = mktime(&t);
  if (!check_tm_eq(&t, 2028, 1, 1, 0, 0, 0, 2, 31))
    return fail(34);

  t = make_tm(2026, 12000, 1, 0, 0, 0);
  epoch = mktime(&t);
  if (!check_tm_eq(&t, 3026, 0, 1, 0, 0, 0, 0, 0))
    return fail(35);

  t = make_tm(2026, -12000, 1, 0, 0, 0);
  epoch = mktime(&t);
  if (!check_tm_eq(&t, 1026, 0, 1, 0, 0, 0, 0, 0))
    return fail(36);

  t = make_tm(2024, 1, 30, 25, 61, 61);
  epoch = mktime(&t);
  if (!check_tm_eq(&t, 2024, 2, 2, 2, 2, 1, 6, 61))
    return fail(37);

  /* Far-future years: 10,000 and 1,000,000 */
  t = make_tm(10000, 5, 15, 10, 20, 30);
  epoch = mktime(&t);
  rt = gmtime(&epoch);
  if (!check_tm_eq(&t, 10000, 5, 15, 10, 20, 30, 4, 166) ||
      !check_tm_eq(rt, 10000, 5, 15, 10, 20, 30, 4, 166))
    return fail(38);

  t = make_tm(1000000, 1, 29, 0, 0, 0);
  epoch = mktime(&t);
  rt = gmtime(&epoch);
  if (!check_tm_eq(&t, 1000000, 1, 29, 0, 0, 0, 2, 59) ||
      !check_tm_eq(rt, 1000000, 1, 29, 0, 0, 0, 2, 59))
    return fail(39);

  t = make_tm(1000000, 11, 31, 23, 59, 59);
  epoch = mktime(&t);
  rt = gmtime(&epoch);
  if (!check_tm_eq(&t, 1000000, 11, 31, 23, 59, 59, 0, 365) ||
      !check_tm_eq(rt, 1000000, 11, 31, 23, 59, 59, 0, 365))
    return fail(40);

  /* <fenv.h> */
  if (fegetround() != FE_TONEAREST)
    return fail(6);
  if (fesetround(FE_DOWNWARD) != 0 || fegetround() != FE_DOWNWARD)
    return fail(17);
  if (fesetround(FE_UPWARD) != 0 || fegetround() != FE_UPWARD)
    return fail(18);
  if (fesetround(FE_TOWARDZERO) != 0 || fegetround() != FE_TOWARDZERO)
    return fail(7);
  if (fesetround(999) == 0 || fegetround() != FE_TOWARDZERO)
    return fail(8);
  feclearexcept((int)FE_ALL_EXCEPT);
  feraiseexcept((int)(FE_INVALID | FE_OVERFLOW));
  if (fetestexcept((int)FE_ALL_EXCEPT) != (int)(FE_INVALID | FE_OVERFLOW))
    return fail(9);
  fexcept_t saved_flags = 0u;
  if (fegetexceptflag(&saved_flags, (int)FE_ALL_EXCEPT) != 0 ||
      saved_flags != (fexcept_t)(FE_INVALID | FE_OVERFLOW))
    return fail(19);
  feclearexcept((int)FE_INVALID);
  if (fetestexcept((int)FE_ALL_EXCEPT) != (int)FE_OVERFLOW)
    return fail(20);
  feraiseexcept((int)(FE_DIVBYZERO | FE_UNDERFLOW | FE_INEXACT));
  if (fetestexcept((int)FE_ALL_EXCEPT) !=
      (int)(FE_DIVBYZERO | FE_OVERFLOW | FE_UNDERFLOW | FE_INEXACT))
    return fail(21);
  if (fesetexceptflag(&saved_flags, (int)FE_ALL_EXCEPT) != 0 ||
      fetestexcept((int)FE_ALL_EXCEPT) != (int)(FE_INVALID | FE_OVERFLOW))
    return fail(22);
  fenv_t saved;
  if (feholdexcept(&saved) != 0 || fetestexcept((int)FE_ALL_EXCEPT) != 0)
    return fail(10);
  if (fesetenv(FE_DFL_ENV) != 0 || fegetround() != FE_TONEAREST)
    return fail(11);
  if (feupdateenv(&saved) != 0 || fegetround() != FE_TOWARDZERO)
    return fail(12);
#if defined(__RH850__) && defined(__RH850_FPU__)
  {
    volatile float a = 1.0f;
    volatile float b = 3.0f;
    volatile float neg_a = -1.0f;
    if (fesetround(FE_DOWNWARD) != 0)
      return fail(23);
    volatile float q_down = a / b;
    if (fesetround(FE_UPWARD) != 0)
      return fail(24);
    volatile float q_up = a / b;
    if (!(q_down < q_up))
      return fail(25);
    if (fesetround(FE_TOWARDZERO) != 0)
      return fail(26);
    volatile float q_neg_tz = neg_a / b;
    if (fesetround(FE_DOWNWARD) != 0)
      return fail(27);
    volatile float q_neg_dn = neg_a / b;
    if (!(q_neg_dn < q_neg_tz))
      return fail(28);
    feclearexcept((int)FE_ALL_EXCEPT);
    volatile float zero = 0.0f;
    volatile float inf = a / zero;
    (void)inf;
    if ((fetestexcept((int)FE_DIVBYZERO) & (int)FE_DIVBYZERO) == 0)
      return fail(29);
  }
#endif
  if (fesetenv(FE_DFL_ENV) != 0)
    return fail(30);

  /* <wchar.h> */
  wchar_t wbuf[16];
  wmemset(wbuf, (wchar_t)'A', 4u);
  wbuf[4] = (wchar_t)0;
  if (wcslen(wbuf) != 4u)
    return fail(13);
  wchar_t wdst[16];
  wcscpy(wdst, wbuf);
  if (wcscmp(wdst, wbuf) != 0)
    return fail(14);
  wbuf[2] = (wchar_t)'Z';
  if (wcschr(wbuf, (wchar_t)'Z') != &wbuf[2])
    return fail(15);
  wmemmove(wbuf + 1, wbuf, 3u);
  if (wbuf[0] != (wchar_t)'A' || wbuf[3] != (wchar_t)'Z')
    return fail(16);

  /* Reentrant <time.h>: gmtime_r, localtime, localtime_r, strftime */
  {
    struct tm out_gm;
    struct tm out_lt;
    time_t sample = (time_t)1709251199LL; /* 2024-02-29 23:59:59 UTC (Thu, yday=59) */
    if (gmtime_r(NULL, &out_gm) != NULL || gmtime_r(&sample, NULL) != NULL)
      return fail(41);
    if (localtime_r(NULL, &out_lt) != NULL || localtime_r(&sample, NULL) != NULL)
      return fail(42);
    if (localtime(NULL) != NULL)
      return fail(43);
    if (gmtime_r(&sample, &out_gm) != &out_gm ||
        !check_tm_eq(&out_gm, 2024, 1, 29, 23, 59, 59, 4, 59))
      return fail(44);
    if (localtime_r(&sample, &out_lt) != &out_lt ||
        !check_tm_eq(&out_lt, 2024, 1, 29, 23, 59, 59, 4, 59))
      return fail(45);
    struct tm *ltp = localtime(&sample);
    if (!check_tm_eq(ltp, 2024, 1, 29, 23, 59, 59, 4, 59))
      return fail(46);

    char fbuf[96];
    size_t n = strftime(fbuf, sizeof(fbuf), "%Y-%m-%d %H:%M:%S %Z", &out_gm);
    if (n != 23u || strcmp(fbuf, "2024-02-29 23:59:59 UTC") != 0)
      return fail(47);
    n = strftime(fbuf, sizeof(fbuf), "%F %T %a %A %b %B %I:%M %p %j %w %u %%", &out_gm);
    if (n == 0u ||
        strcmp(fbuf, "2024-02-29 23:59:59 Thu Thursday Feb February 11:59 PM 060 4 4 %") != 0)
      return fail(48);
    /* Exact fit vs overflow returning 0 */
    if (strftime(fbuf, 11u, "%F", &out_gm) != 10u || strcmp(fbuf, "2024-02-29") != 0)
      return fail(49);
    if (strftime(fbuf, 10u, "%F", &out_gm) != 0u)
      return fail(50);
    if (strftime(fbuf, 0u, "%F", &out_gm) != 0u ||
        strftime(NULL, sizeof(fbuf), "%F", &out_gm) != 0u ||
        strftime(fbuf, sizeof(fbuf), NULL, &out_gm) != 0u ||
        strftime(fbuf, sizeof(fbuf), "%F", NULL) != 0u)
      return fail(51);
  }

  /* <string.h> utilities: strspn, strcspn, strpbrk, strtok_r, strerror */
  {
    if (strspn("aaabbbccc", "ab") != 6u || strspn("xyz", "ab") != 0u ||
        strspn("abc", "") != 0u)
      return fail(52);
    if (strcspn("hello,world", ",;") != 5u || strcspn("hello", "") != 5u ||
        strcspn(",start", ",;") != 0u)
      return fail(53);
    const char *hay = "ecu_can_01:ok";
    if (strpbrk(hay, ":;") != &hay[10] || strpbrk(hay, "XYZ") != NULL ||
        strpbrk(hay, "") != NULL)
      return fail(54);

    char tokbuf[32];
    strcpy(tokbuf, ",,alpha,;beta,,gamma,");
    char *save = NULL;
    char *tk1 = strtok_r(tokbuf, ",;", &save);
    char *tk2 = strtok_r(NULL, ",;", &save);
    char *tk3 = strtok_r(NULL, ",;", &save);
    char *tk4 = strtok_r(NULL, ",;", &save);
    if (!tk1 || strcmp(tk1, "alpha") != 0 ||
        !tk2 || strcmp(tk2, "beta") != 0 ||
        !tk3 || strcmp(tk3, "gamma") != 0 || tk4 != NULL)
      return fail(55);

    /* Empty delimiter string returns whole remaining string once. */
    strcpy(tokbuf, "whole_token");
    save = NULL;
    tk1 = strtok_r(tokbuf, "", &save);
    tk2 = strtok_r(NULL, "", &save);
    if (!tk1 || strcmp(tk1, "whole_token") != 0 || tk2 != NULL)
      return fail(56);

    /* strerror for valid errno codes and out-of-range values */
    const int codes[] = {0, EPERM, ENOENT, EIO, ENOMEM, EACCES, EFAULT,
                         EBUSY, EINVAL, EDOM, ERANGE, ENOSYS};
    for (size_t i = 0u; i < sizeof(codes) / sizeof(codes[0]); ++i) {
      const char *msg = strerror(codes[i]);
      if (!msg || msg[0] == '\0')
        return fail(57);
    }
    const char *unk1 = strerror(-99);
    const char *unk2 = strerror(9999);
    if (!unk1 || !unk2 || strcmp(unk1, unk2) != 0 || unk1[0] == '\0')
      return fail(58);

    /* strstr: empty, single-byte, periodic, non-periodic, long lazy-scan */
    const char *s_base = "abacabacabacabd";
    if (strstr(s_base, "") != s_base ||
        strstr(s_base, "d") != &s_base[14] ||
        strstr(s_base, "z") != NULL ||
        strstr(s_base, "abacabd") != &s_base[8] ||
        strstr(s_base, "abacabe") != NULL)
      return fail(61);

    const char *s_per = "abababababababc";
    if (strstr(s_per, "abababc") != &s_per[8] ||
        strstr(s_per, "abababd") != NULL)
      return fail(62);

    char long_hay[600];
    memset(long_hay, 'a', 598u);
    long_hay[598] = 'b';
    long_hay[599] = '\0';
    char rep_needle[18];
    memset(rep_needle, 'a', 16u);
    rep_needle[16] = 'b';
    rep_needle[17] = '\0';
    if (strstr(long_hay, rep_needle) != &long_hay[582] ||
        strstr(long_hay, "aaaaaaaaaaaaaaaaac") != NULL)
      return fail(63);
  }

  /* <math.h> fpclassify */
  {
    volatile double d_nan = (double)NAN;
    volatile double d_inf = (double)INFINITY;
    volatile double d_ninf = -(double)INFINITY;
    volatile double d_zero = 0.0;
    volatile double d_nzero = -0.0;
    volatile double d_sub = 0x1.0p-1074;
    volatile double d_norm = 1.5;
    if (fpclassify(d_nan) != FP_NAN || fpclassify(d_inf) != FP_INFINITE ||
        fpclassify(d_ninf) != FP_INFINITE || fpclassify(d_zero) != FP_ZERO ||
        fpclassify(d_nzero) != FP_ZERO || fpclassify(d_sub) != FP_SUBNORMAL ||
        fpclassify(d_norm) != FP_NORMAL)
      return fail(59);

    volatile float f_nan = NAN;
    volatile float f_inf = INFINITY;
    volatile float f_zero = -0.0f;
    volatile float f_sub = 0x1.0p-149f;
    volatile float f_norm = -2.25f;
    if (fpclassify(f_nan) != FP_NAN || fpclassify(f_inf) != FP_INFINITE ||
        fpclassify(f_zero) != FP_ZERO || fpclassify(f_sub) != FP_SUBNORMAL ||
        fpclassify(f_norm) != FP_NORMAL)
      return fail(60);
  }

  /* <stdatomic.h> */
  {
    _Static_assert(sizeof(atomic_uint) == sizeof(unsigned int),
                   "atomic_uint size mismatch");
    _Static_assert(sizeof(_Atomic uint64_t) == sizeof(uint64_t),
                   "_Atomic uint64_t size mismatch");
    _Static_assert(_Alignof(_Atomic uint64_t) == 8u,
                   "_Atomic uint64_t must be 8-byte aligned for C++17 ABI parity");

    atomic_uint a32 = ATOMIC_VAR_INIT(0u);
    atomic_init(&a32, 10u);
    if (atomic_load(&a32) != 10u)
      return fail(64);
    atomic_store_explicit(&a32, 20u, memory_order_release);
    if (atomic_exchange(&a32, 30u) != 20u || atomic_load(&a32) != 30u)
      return fail(65);
    unsigned int exp32 = 1u;
    if (atomic_compare_exchange_strong(&a32, &exp32, 40u) || exp32 != 30u)
      return fail(66);
    if (!atomic_compare_exchange_strong(&a32, &exp32, 40u) ||
        atomic_fetch_add(&a32, 5u) != 40u || atomic_fetch_sub(&a32, 3u) != 45u ||
        atomic_fetch_or(&a32, 0x100u) != 42u ||
        atomic_fetch_and(&a32, 0xFFu) != (42u | 0x100u) ||
        atomic_fetch_xor(&a32, 0x0Fu) != 42u ||
        atomic_load(&a32) != (42u ^ 0x0Fu))
      return fail(67);

    _Atomic uint64_t a64 = ATOMIC_VAR_INIT(0x00000000FFFFFFF0ULL);
    if (atomic_fetch_add(&a64, 0x20ULL) != 0x00000000FFFFFFF0ULL ||
        atomic_load(&a64) != 0x0000000100000010ULL)
      return fail(68);
    if (atomic_fetch_sub(&a64, 0x10ULL) != 0x0000000100000010ULL ||
        atomic_exchange(&a64, 0x1122334455667788ULL) != 0x0000000100000000ULL)
      return fail(69);
    uint64_t exp64 = 0ULL;
    if (atomic_compare_exchange_strong(&a64, &exp64, 9ULL) ||
        exp64 != 0x1122334455667788ULL ||
        !atomic_compare_exchange_strong(&a64, &exp64, 0xF0F0000000000F0FULL))
      return fail(70);
    if (atomic_fetch_or(&a64, 0x0000FFFF00000000ULL) != 0xF0F0000000000F0FULL ||
        atomic_fetch_and(&a64, 0x00FFFFFF0000FFFFULL) != 0xF0F0FFFF00000F0FULL ||
        atomic_fetch_xor(&a64, 0x00000000000000FFULL) != 0x00F0FFFF00000F0FULL ||
        atomic_load(&a64) != 0x00F0FFFF00000FF0ULL)
      return fail(71);

    atomic_flag fl = ATOMIC_FLAG_INIT;
    if (atomic_flag_test_and_set(&fl) || !atomic_flag_test_and_set(&fl))
      return fail(72);
    atomic_flag_clear(&fl);
    if (atomic_flag_test_and_set_explicit(&fl, memory_order_acq_rel))
      return fail(73);
    atomic_thread_fence(memory_order_seq_cst);
    atomic_signal_fence(memory_order_acq_rel);
  }

  return 0;
}
