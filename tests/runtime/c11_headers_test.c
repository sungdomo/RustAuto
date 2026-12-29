#include <fenv.h>
#include <stddef.h>
#include <stdint.h>
#include <time.h>
#include <wchar.h>

static int fail(int code) { return code; }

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

  /* <fenv.h> */
  if (fegetround() != FE_TONEAREST)
    return fail(6);
  if (fesetround(FE_TOWARDZERO) != 0 || fegetround() != FE_TOWARDZERO)
    return fail(7);
  if (fesetround(999) == 0)
    return fail(8);
  feclearexcept((int)FE_ALL_EXCEPT);
  feraiseexcept((int)(FE_INVALID | FE_OVERFLOW));
  if (fetestexcept((int)FE_ALL_EXCEPT) != (int)(FE_INVALID | FE_OVERFLOW))
    return fail(9);
  fenv_t saved;
  if (feholdexcept(&saved) != 0 || fetestexcept((int)FE_ALL_EXCEPT) != 0)
    return fail(10);
  if (fesetenv(FE_DFL_ENV) != 0 || fegetround() != FE_TONEAREST)
    return fail(11);
  if (feupdateenv(&saved) != 0 || fegetround() != FE_TOWARDZERO)
    return fail(12);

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

  return 0;
}
