#include <time.h>

__attribute__((weak)) clock_t _rustauto_clock(void) {
  return (clock_t)0;
}

__attribute__((weak)) int _rustauto_timespec_get(struct timespec *ts, int base) {
  if (base != TIME_UTC || !ts)
    return 0;
  ts->tv_sec = (time_t)0;
  ts->tv_nsec = 0L;
  return TIME_UTC;
}

clock_t clock(void) {
  return _rustauto_clock();
}

int timespec_get(struct timespec *ts, int base) {
  return _rustauto_timespec_get(ts, base);
}

time_t time(time_t *timer) {
  struct timespec ts;
  time_t t = (timespec_get(&ts, TIME_UTC) == TIME_UTC) ? ts.tv_sec : (time_t)-1;
  if (timer)
    *timer = t;
  return t;
}

double difftime(time_t time1, time_t time0) {
  return (double)time1 - (double)time0;
}

static void time_to_tm(int64_t t, struct tm *out) {
  int64_t days = t / 86400LL;
  int64_t rem = t % 86400LL;
  if (rem < 0) {
    rem += 86400LL;
    --days;
  }
  out->tm_hour = (int)(rem / 3600LL);
  rem %= 3600LL;
  out->tm_min = (int)(rem / 60LL);
  out->tm_sec = (int)(rem % 60LL);

  int wday = (int)((days + 4LL) % 7LL);
  if (wday < 0)
    wday += 7;
  out->tm_wday = wday;

  /* Convert days since 1970-01-01 to civil date via 400-year Gregorian eras
   * shifted to 0000-03-01 (719468 days before 1970-01-01). */
  int64_t z = days + 719468LL;
  int64_t era = (z >= 0 ? z : z - 146096LL) / 146097LL;
  uint32_t doe = (uint32_t)(z - era * 146097LL);
  uint32_t yoe = (doe - doe / 1460U + doe / 36524U - doe / 146096U) / 365U;
  int64_t y = (int64_t)yoe + era * 400LL;
  uint32_t doy = doe - (365U * yoe + yoe / 4U - yoe / 100U);
  uint32_t mp = (5U * doy + 2U) / 153U;
  uint32_t d = doy - (153U * mp + 2U) / 5U + 1U;
  uint32_t m = mp < 10U ? mp + 3U : mp - 9U;
  y += (m <= 2U) ? 1LL : 0LL;

  uint32_t is_leap = ((yoe % 4U == 0U && yoe % 100U != 0U) || yoe == 0U) ? 1U : 0U;
  out->tm_year = (int)(y - 1900LL);
  out->tm_mon = (int)m - 1;
  out->tm_mday = (int)d;
  out->tm_yday = (int)(doy >= 306U ? doy - 306U : doy + 59U + is_leap);
  out->tm_isdst = 0;
}

struct tm *gmtime(const time_t *timer) {
  static struct tm g_tm;
  if (!timer)
    return NULL;
  time_to_tm((int64_t)*timer, &g_tm);
  return &g_tm;
}

time_t mktime(struct tm *tm) {
  if (!tm)
    return (time_t)-1;
  int64_t year = (int64_t)tm->tm_year + 1900LL;
  int64_t mon = (int64_t)tm->tm_mon;
  int64_t q = mon / 12LL;
  int64_t r = mon % 12LL;
  if (r < 0) {
    r += 12LL;
    --q;
  }
  year += q;
  mon = r;

  int64_t y = year - (mon <= 1LL ? 1LL : 0LL);
  int64_t era = (y >= 0 ? y : y - 399LL) / 400LL;
  uint32_t yoe = (uint32_t)(y - era * 400LL);
  uint32_t mp = (uint32_t)(mon >= 2LL ? mon - 2LL : mon + 10LL);
  uint32_t doy = (153U * mp + 2U) / 5U;
  uint32_t doe = yoe * 365U + yoe / 4U - yoe / 100U + doy;
  int64_t days = era * 146097LL + (int64_t)doe - 719468LL;
  days += (int64_t)tm->tm_mday - 1LL;

  int64_t secs = days * 86400LL + (int64_t)tm->tm_hour * 3600LL +
                 (int64_t)tm->tm_min * 60LL + (int64_t)tm->tm_sec;
  time_to_tm(secs, tm);
  return (time_t)secs;
}
