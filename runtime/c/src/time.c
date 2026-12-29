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

static int is_leap_year(int year) {
  return (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
}

static int days_in_month(int year, int month) {
  static const int kDays[12] = {31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31};
  if (month == 1 && is_leap_year(year))
    return 29;
  return kDays[month];
}

struct tm *gmtime(const time_t *timer) {
  static struct tm g_tm;
  if (!timer)
    return NULL;
  int64_t t = (int64_t)*timer;
  int64_t days = t / 86400LL;
  int64_t rem = t % 86400LL;
  if (rem < 0) {
    rem += 86400LL;
    --days;
  }
  g_tm.tm_hour = (int)(rem / 3600LL);
  rem %= 3600LL;
  g_tm.tm_min = (int)(rem / 60LL);
  g_tm.tm_sec = (int)(rem % 60LL);

  int wday = (int)((days + 4LL) % 7LL);
  if (wday < 0)
    wday += 7;
  g_tm.tm_wday = wday;

  int year = 1970;
  if (days >= 0) {
    for (;;) {
      int ydays = is_leap_year(year) ? 366 : 365;
      if (days < ydays)
        break;
      days -= ydays;
      ++year;
    }
  } else {
    for (;;) {
      --year;
      int ydays = is_leap_year(year) ? 366 : 365;
      days += ydays;
      if (days >= 0)
        break;
    }
  }
  g_tm.tm_year = year - 1900;
  g_tm.tm_yday = (int)days;

  int mon = 0;
  while (mon < 11) {
    int md = days_in_month(year, mon);
    if (days < md)
      break;
    days -= md;
    ++mon;
  }
  g_tm.tm_mon = mon;
  g_tm.tm_mday = (int)days + 1;
  g_tm.tm_isdst = 0;
  return &g_tm;
}

time_t mktime(struct tm *tm) {
  if (!tm)
    return (time_t)-1;
  int year = tm->tm_year + 1900;
  int mon = tm->tm_mon;
  while (mon < 0) {
    mon += 12;
    --year;
  }
  while (mon >= 12) {
    mon -= 12;
    ++year;
  }
  int64_t days = 0;
  if (year >= 1970) {
    for (int y = 1970; y < year; ++y)
      days += is_leap_year(y) ? 366 : 365;
  } else {
    for (int y = year; y < 1970; ++y)
      days -= is_leap_year(y) ? 366 : 365;
  }
  for (int m = 0; m < mon; ++m)
    days += days_in_month(year, m);
  days += (int64_t)(tm->tm_mday - 1);
  int64_t secs = days * 86400LL + (int64_t)tm->tm_hour * 3600LL +
                 (int64_t)tm->tm_min * 60LL + (int64_t)tm->tm_sec;
  struct tm *norm = gmtime(&secs);
  if (norm)
    *tm = *norm;
  return (time_t)secs;
}
