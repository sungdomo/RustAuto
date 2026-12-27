#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#if defined(__TRICORE__)
#include "rustauto_tricore.h"
#elif defined(__RH850__)
#include "rustauto_rh850.h"
#endif

extern int main(int argc, char **argv);
extern void (*__init_array_start[])(void);
extern void (*__init_array_end[])(void);
extern void (*__fini_array_start[])(void);
extern void (*__fini_array_end[])(void);

extern void __cxa_finalize(void *dso) __attribute__((weak));
extern int __cxa_atexit(void (*func)(void *), void *arg, void *dso) __attribute__((weak));

#define RUSTAUTO_MAX_CORES 8u
static int g_errno[RUSTAUTO_MAX_CORES];

__attribute__((weak)) uint32_t _rustauto_core_id(void) {
#if defined(__TRICORE__)
  return __tricore_mfcr(TRICORE_CSFR_CORE_ID) & 0x7u;
#elif defined(__RH850__)
  return __rh850_stsr(0, 2) & 0x7u;
#else
  return 0u;
#endif
}

int *__errno_location(void) {
  return &g_errno[_rustauto_core_id() & (RUSTAUTO_MAX_CORES - 1u)];
}

static void call_atexit_thunk(void *fn) {
  ((void (*)(void))fn)();
}

int atexit(void (*func)(void)) {
  if (!func)
    return -1;
  if (__cxa_atexit)
    return __cxa_atexit(call_atexit_thunk, (void *)func, NULL);
  return 0;
}

void _Exit(int status) {
  (void)status;
#ifdef __TRICORE__
  __asm__ volatile("mov d2, %0\nj _halt" : : "d"(status) : "memory");
#elif defined(__RH850__)
  __asm__ volatile("mov %0, r10\njr _halt" : : "r"(status) : "memory");
#endif
  for (;;) {
  }
}

void exit(int status) {
  if (__cxa_finalize)
    __cxa_finalize(NULL);
  size_t fini_count = (size_t)(__fini_array_end - __fini_array_start);
  while (fini_count > 0) {
    --fini_count;
    if (__fini_array_start[fini_count])
      __fini_array_start[fini_count]();
  }
  _Exit(status);
}

__attribute__((weak)) void abort(void) { _Exit(134); }

static void assert_puts(const char *s) {
  if (!s)
    s = "(unknown)";
  size_t len = 0u;
  while (s[len] != '\0')
    ++len;
  if (len > 0u)
    _rustauto_write(s, len);
}

static void assert_put_int(int v) {
  char buf[16];
  size_t pos = sizeof(buf);
  unsigned int u;
  int neg = (v < 0);
  if (neg)
    u = (unsigned int)(-(v + 1)) + 1u;
  else
    u = (unsigned int)v;

  if (u == 0u) {
    buf[--pos] = '0';
  } else {
    while (u != 0u) {
      unsigned int q = u / 10u;
      unsigned int r = u - q * 10u;
      buf[--pos] = (char)('0' + (int)r);
      u = q;
    }
  }
  if (neg)
    buf[--pos] = '-';
  _rustauto_write(buf + pos, sizeof(buf) - pos);
}

void __assert_fail(const char *expr, const char *file, int line, const char *func) {
  assert_puts("Assertion failed: ");
  assert_puts(expr);
  assert_puts(", file ");
  assert_puts(file);
  assert_puts(", line ");
  assert_put_int(line);
  if (func && *func != '\0') {
    assert_puts(", function ");
    assert_puts(func);
  }
  assert_puts("\n");
  abort();
}

int __rustauto_crt_start(void) {
  size_t init_count = (size_t)(__init_array_end - __init_array_start);
  for (size_t i = 0; i < init_count; ++i) {
    if (__init_array_start[i])
      __init_array_start[i]();
  }

  int ret = main(0, NULL);

  if (__cxa_finalize)
    __cxa_finalize(NULL);
  size_t fini_count = (size_t)(__fini_array_end - __fini_array_start);
  while (fini_count > 0) {
    --fini_count;
    if (__fini_array_start[fini_count])
      __fini_array_start[fini_count]();
  }
  return ret;
}
