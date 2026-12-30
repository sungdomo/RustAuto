#ifndef _RUSTAUTO_TIME_H
#define _RUSTAUTO_TIME_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef int64_t clock_t;
typedef int64_t time_t;

#define CLOCKS_PER_SEC ((clock_t)1000000LL)
#define TIME_UTC 1

struct timespec {
  time_t tv_sec;
  long tv_nsec;
};

struct tm {
  int tm_sec;
  int tm_min;
  int tm_hour;
  int tm_mday;
  int tm_mon;
  int tm_year;
  int tm_wday;
  int tm_yday;
  int tm_isdst;
};

/* Weak overridable bare-metal platform hooks. */
clock_t _rustauto_clock(void);
int _rustauto_timespec_get(struct timespec *ts, int base);

clock_t clock(void);
time_t time(time_t *timer);
double difftime(time_t time1, time_t time0);
int timespec_get(struct timespec *ts, int base);
time_t mktime(struct tm *tm);
struct tm *gmtime(const time_t *timer);
struct tm *gmtime_r(const time_t *timer, struct tm *result);
struct tm *localtime(const time_t *timer);
struct tm *localtime_r(const time_t *timer, struct tm *result);
size_t strftime(char *s, size_t maxsize, const char *format, const struct tm *tm);

#ifdef __cplusplus
}
#endif

#endif
