#include <errno.h>
#include <time.h>

#define RUSTAUTO_TIME_MAX_CORES 8u

static struct tm g_tm_slots[RUSTAUTO_TIME_MAX_CORES];

static struct tm *cur_tm(void) {
  return &g_tm_slots[_rustauto_core_id() & (RUSTAUTO_TIME_MAX_CORES - 1u)];
}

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

struct tm *gmtime_r(const time_t *timer, struct tm *result) {
  if (!timer || !result)
    return NULL;
  time_to_tm((int64_t)*timer, result);
  return result;
}

struct tm *gmtime(const time_t *timer) {
  return gmtime_r(timer, cur_tm());
}

struct tm *localtime_r(const time_t *timer, struct tm *result) {
  /* Bare-metal runtime operates in UTC. */
  return gmtime_r(timer, result);
}

struct tm *localtime(const time_t *timer) {
  return localtime_r(timer, cur_tm());
}

static int strftime_putc(char *s, size_t maxsize, size_t *pos, char c) {
  if (*pos + 1u >= maxsize)
    return 0;
  s[(*pos)++] = c;
  return 1;
}

static int strftime_puts(char *s, size_t maxsize, size_t *pos, const char *str) {
  while (*str != '\0') {
    if (!strftime_putc(s, maxsize, pos, *str++))
      return 0;
  }
  return 1;
}

static int strftime_put_int(char *s, size_t maxsize, size_t *pos, int64_t val,
                            int min_width, char pad) {
  char digits[24];
  size_t len = 0u;
  int neg = 0;
  uint64_t u;
  if (val < 0) {
    neg = 1;
    u = (uint64_t)(-(val + 1LL)) + 1ULL;
  } else {
    u = (uint64_t)val;
  }
  do {
    digits[len++] = (char)('0' + (int)(u % 10ULL));
    u /= 10ULL;
  } while (u != 0ULL && len < sizeof(digits));

  int pad_count = min_width - (int)len - (neg ? 1 : 0);
  if (neg && pad == '0') {
    if (!strftime_putc(s, maxsize, pos, '-'))
      return 0;
  }
  while (pad_count > 0) {
    if (!strftime_putc(s, maxsize, pos, pad))
      return 0;
    --pad_count;
  }
  if (neg && pad != '0') {
    if (!strftime_putc(s, maxsize, pos, '-'))
      return 0;
  }
  while (len > 0u) {
    if (!strftime_putc(s, maxsize, pos, digits[--len]))
      return 0;
  }
  return 1;
}

size_t strftime(char *s, size_t maxsize, const char *format,
                const struct tm *tm) {
  static const char *const wday_abbr[7] = {
      "Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"};
  static const char *const wday_full[7] = {
      "Sunday",   "Monday", "Tuesday", "Wednesday",
      "Thursday", "Friday", "Saturday"};
  static const char *const mon_abbr[12] = {
      "Jan", "Feb", "Mar", "Apr", "May", "Jun",
      "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"};
  static const char *const mon_full[12] = {
      "January", "February", "March",     "April",   "May",      "June",
      "July",    "August",   "September", "October", "November", "December"};

  if (!s || !format || !tm || maxsize == 0u)
    return 0u;

  size_t pos = 0u;
  for (const char *f = format; *f != '\0'; ++f) {
    if (*f != '%') {
      if (!strftime_putc(s, maxsize, &pos, *f))
        return 0u;
      continue;
    }
    ++f;
    if (*f == 'E' || *f == 'O')
      ++f;
    if (*f == '\0') {
      if (!strftime_putc(s, maxsize, &pos, '%'))
        return 0u;
      break;
    }

    int64_t full_year = (int64_t)tm->tm_year + 1900LL;
    int hour12 = tm->tm_hour % 12;
    if (hour12 == 0)
      hour12 = 12;
    int ok = 1;

    switch (*f) {
    case '%':
      ok = strftime_putc(s, maxsize, &pos, '%');
      break;
    case 'n':
      ok = strftime_putc(s, maxsize, &pos, '\n');
      break;
    case 't':
      ok = strftime_putc(s, maxsize, &pos, '\t');
      break;
    case 'Y':
      ok = strftime_put_int(s, maxsize, &pos, full_year, 4, '0');
      break;
    case 'y': {
      int64_t yy = full_year % 100LL;
      if (yy < 0)
        yy += 100LL;
      ok = strftime_put_int(s, maxsize, &pos, yy, 2, '0');
      break;
    }
    case 'C': {
      int64_t cc = full_year / 100LL;
      if (full_year < 0 && (full_year % 100LL) != 0LL)
        --cc;
      ok = strftime_put_int(s, maxsize, &pos, cc, 2, '0');
      break;
    }
    case 'm':
      ok = strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_mon + 1LL, 2, '0');
      break;
    case 'd':
      ok = strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_mday, 2, '0');
      break;
    case 'e':
      ok = strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_mday, 2, ' ');
      break;
    case 'H':
      ok = strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_hour, 2, '0');
      break;
    case 'I':
      ok = strftime_put_int(s, maxsize, &pos, (int64_t)hour12, 2, '0');
      break;
    case 'M':
      ok = strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_min, 2, '0');
      break;
    case 'S':
      ok = strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_sec, 2, '0');
      break;
    case 'j':
      ok = strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_yday + 1LL, 3, '0');
      break;
    case 'w':
      ok = strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_wday, 1, '0');
      break;
    case 'u': {
      int iso_wday = (tm->tm_wday == 0) ? 7 : tm->tm_wday;
      ok = strftime_put_int(s, maxsize, &pos, (int64_t)iso_wday, 1, '0');
      break;
    }
    case 'a':
      ok = strftime_puts(
          s, maxsize, &pos,
          (tm->tm_wday >= 0 && tm->tm_wday < 7) ? wday_abbr[tm->tm_wday] : "?");
      break;
    case 'A':
      ok = strftime_puts(
          s, maxsize, &pos,
          (tm->tm_wday >= 0 && tm->tm_wday < 7) ? wday_full[tm->tm_wday] : "?");
      break;
    case 'b':
    case 'h':
      ok = strftime_puts(
          s, maxsize, &pos,
          (tm->tm_mon >= 0 && tm->tm_mon < 12) ? mon_abbr[tm->tm_mon] : "?");
      break;
    case 'B':
      ok = strftime_puts(
          s, maxsize, &pos,
          (tm->tm_mon >= 0 && tm->tm_mon < 12) ? mon_full[tm->tm_mon] : "?");
      break;
    case 'p':
      ok = strftime_puts(s, maxsize, &pos, (tm->tm_hour < 12) ? "AM" : "PM");
      break;
    case 'F':
      ok = strftime_put_int(s, maxsize, &pos, full_year, 4, '0') &&
           strftime_putc(s, maxsize, &pos, '-') &&
           strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_mon + 1LL, 2, '0') &&
           strftime_putc(s, maxsize, &pos, '-') &&
           strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_mday, 2, '0');
      break;
    case 'T':
    case 'X':
      ok = strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_hour, 2, '0') &&
           strftime_putc(s, maxsize, &pos, ':') &&
           strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_min, 2, '0') &&
           strftime_putc(s, maxsize, &pos, ':') &&
           strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_sec, 2, '0');
      break;
    case 'R':
      ok = strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_hour, 2, '0') &&
           strftime_putc(s, maxsize, &pos, ':') &&
           strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_min, 2, '0');
      break;
    case 'D':
    case 'x': {
      int64_t yy = full_year % 100LL;
      if (yy < 0)
        yy += 100LL;
      ok = strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_mon + 1LL, 2, '0') &&
           strftime_putc(s, maxsize, &pos, '/') &&
           strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_mday, 2, '0') &&
           strftime_putc(s, maxsize, &pos, '/') &&
           strftime_put_int(s, maxsize, &pos, yy, 2, '0');
      break;
    }
    case 'r':
      ok = strftime_put_int(s, maxsize, &pos, (int64_t)hour12, 2, '0') &&
           strftime_putc(s, maxsize, &pos, ':') &&
           strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_min, 2, '0') &&
           strftime_putc(s, maxsize, &pos, ':') &&
           strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_sec, 2, '0') &&
           strftime_putc(s, maxsize, &pos, ' ') &&
           strftime_puts(s, maxsize, &pos, (tm->tm_hour < 12) ? "AM" : "PM");
      break;
    case 'c':
      ok = strftime_puts(
               s, maxsize, &pos,
               (tm->tm_wday >= 0 && tm->tm_wday < 7) ? wday_abbr[tm->tm_wday] : "?") &&
           strftime_putc(s, maxsize, &pos, ' ') &&
           strftime_puts(
               s, maxsize, &pos,
               (tm->tm_mon >= 0 && tm->tm_mon < 12) ? mon_abbr[tm->tm_mon] : "?") &&
           strftime_putc(s, maxsize, &pos, ' ') &&
           strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_mday, 2, ' ') &&
           strftime_putc(s, maxsize, &pos, ' ') &&
           strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_hour, 2, '0') &&
           strftime_putc(s, maxsize, &pos, ':') &&
           strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_min, 2, '0') &&
           strftime_putc(s, maxsize, &pos, ':') &&
           strftime_put_int(s, maxsize, &pos, (int64_t)tm->tm_sec, 2, '0') &&
           strftime_putc(s, maxsize, &pos, ' ') &&
           strftime_put_int(s, maxsize, &pos, full_year, 4, '0');
      break;
    case 'Z':
      ok = strftime_puts(s, maxsize, &pos, "UTC");
      break;
    case 'z':
      ok = strftime_puts(s, maxsize, &pos, "+0000");
      break;
    default:
      ok = strftime_putc(s, maxsize, &pos, '%') &&
           strftime_putc(s, maxsize, &pos, *f);
      break;
    }

    if (!ok)
      return 0u;
  }

  s[pos] = '\0';
  return pos;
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
