#include <assert.h>
#include <errno.h>
#include <limits.h>
#include <math.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

__asm__(
    ".bss\n"
    ".balign 16\n"
    ".globl __HEAP_BEGIN\n"
    "__HEAP_BEGIN:\n"
    ".space 1024\n"
    ".globl __HEAP_END\n"
    "__HEAP_END:\n"
    ".previous\n");

extern long long ra_strtoll(const char *nptr, char **endptr, int base);
extern unsigned long long ra_strtoull(const char *nptr, char **endptr, int base);
extern double ra_strtod(const char *nptr, char **endptr);
extern float ra_strtof(const char *nptr, char **endptr);
extern int ra_rand(void);
extern void ra_srand(unsigned int seed);
extern int ra_sscanf(const char *str, const char *fmt, ...);
extern int ra_vsscanf(const char *str, const char *fmt, va_list ap);

static int call_vsscanf(const char *str, const char *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  int r = ra_vsscanf(str, fmt, ap);
  va_end(ap);
  return r;
}

int main(void) {
  char *end = NULL;

  /* strtoll / strtoull */
  errno = 0;
  assert(ra_strtoll("  -9223372036854775808", &end, 10) == LLONG_MIN && errno == 0 && *end == '\0');
  errno = 0;
  assert(ra_strtoll("9223372036854775807", &end, 10) == LLONG_MAX && errno == 0 && *end == '\0');
  errno = 0;
  assert(ra_strtoll("9223372036854775808", &end, 10) == LLONG_MAX && errno == ERANGE);
  errno = 0;
  assert(ra_strtoull("0xFFFFFFFFFFFFFFFF", &end, 0) == ULLONG_MAX && errno == 0 && *end == '\0');
  errno = 0;
  assert(ra_strtoull("18446744073709551616", &end, 10) == ULLONG_MAX && errno == ERANGE);

  /* strtod / strtof differential against host */
  const char *floats[] = {
      "0.0", "-0.0", "3.141592653589793", "-1234.5678e-3", "6.022e23",
      "0x1.8p+1", "0x1.0p-10", "  +42.25xyz", "1.5e+", "inf", "-INFINITY",
  };
  for (size_t i = 0; i < sizeof(floats) / sizeof(floats[0]); ++i) {
    char *e_got = NULL, *e_ref = NULL;
    double got = ra_strtod(floats[i], &e_got);
    double ref = strtod(floats[i], &e_ref);
    assert(e_got == e_ref);
    if (isinf(ref)) {
      assert(isinf(got) && signbit(got) == signbit(ref));
    } else if (ref == 0.0) {
      assert(got == 0.0 && signbit(got) == signbit(ref));
    } else {
      assert(fabs(got - ref) <= 1e-13 * fabs(ref));
    }
  }
  assert(isnan(ra_strtod("NaN(abc)", &end)) && *end == '\0');
  errno = 0;
  assert(isinf(ra_strtod("1e400", &end)) && errno == ERANGE);
  errno = 0;
  assert(ra_strtod("1e-400", &end) == 0.0 && errno == ERANGE);
  errno = 0;
  assert(fabsf(ra_strtof("-2.5e2", &end) - (-250.0f)) < 1e-4f && errno == 0);
  errno = 0;
  assert(isinf(ra_strtof("1e50", &end)) && errno == ERANGE);

  /* rand / srand determinism and range */
  ra_srand(12345u);
  int r1 = ra_rand();
  int r2 = ra_rand();
  assert(r1 >= 0 && r1 <= 0x7FFFFFFF);
  assert(r2 >= 0 && r2 <= 0x7FFFFFFF);
  assert(r1 != r2);
  ra_srand(12345u);
  assert(ra_rand() == r1 && ra_rand() == r2);

  /* sscanf / vsscanf */
  int a = 0;
  unsigned int b = 0;
  long long c = 0;
  double d = 0.0;
  float f = 0.0f;
  char word[32];
  char scan[32];
  int consumed = 0;
  int n = ra_sscanf("ECU -42 0x2a 9876543210123 3.25 -1.5e2 abc123",
                    "%15s %d %x %lld %lf %f %[a-z]%n",
                    word, &a, &b, &c, &d, &f, scan, &consumed);
  assert(n == 7);
  assert(strcmp(word, "ECU") == 0);
  assert(a == -42 && b == 0x2au && c == 9876543210123LL);
  assert(fabs(d - 3.25) < 1e-12 && fabsf(f - (-150.0f)) < 1e-4f);
  assert(strcmp(scan, "abc") == 0);
  assert(consumed == 42);

  /* Suppression, %c, %% and EOF */
  char ch = 0;
  int v = 0;
  assert(call_vsscanf("skip %Z 77", "%*s %%%c %d", &ch, &v) == 2);
  assert(ch == 'Z' && v == 77);
  assert(ra_sscanf("", "%d", &v) == EOF);
  assert(ra_sscanf("abc", "%d", &v) == 0);

  /* Shared decimal float parser: strtod exponent bounds & ERANGE */
  errno = 0;
  assert(fabs(ra_strtod("1e308", &end) - 1e308) <= 1e-13 * 1e308 && *end == '\0' && errno == 0);
  errno = 0;
  assert(isinf(ra_strtod("1e309", &end)) && !signbit(ra_strtod("1e309", &end)) && *end == '\0' && errno == ERANGE);
  errno = 0;
  double neg_ovf = ra_strtod("-1e351", &end);
  assert(isinf(neg_ovf) && signbit(neg_ovf) && *end == '\0' && errno == ERANGE);
  errno = 0;
  double pos_udf = ra_strtod("1e-325", &end);
  assert(pos_udf == 0.0 && !signbit(pos_udf) && *end == '\0' && errno == ERANGE);
  errno = 0;
  double neg_udf = ra_strtod("-1e-351", &end);
  assert(neg_udf == 0.0 && signbit(neg_udf) && *end == '\0' && errno == ERANGE);
  errno = 0;
  double zero_huge_exp = ra_strtod("-0.0e500", &end);
  assert(zero_huge_exp == 0.0 && signbit(zero_huge_exp) && *end == '\0' && errno == 0);
  errno = 0;
  double zero_tiny_exp = ra_strtod("0.0e-500", &end);
  assert(zero_tiny_exp == 0.0 && !signbit(zero_tiny_exp) && *end == '\0' && errno == 0);
  errno = 0;
  assert(ra_strtod("--1.5", &end) == 0.0 && end[0] == '-' && end[1] == '-' && errno == 0);

  /* Shared decimal float parser: sscanf/vsscanf field-width truncation */
  double d1 = 0.0;
  char tail[32];
  assert(ra_sscanf("-5", "%1lf", &d1) == 0);
  assert(ra_sscanf("1.25e3", "%4lf%31s", &d1, tail) == 2);
  assert(fabs(d1 - 1.25) < 1e-12 && strcmp(tail, "e3") == 0);
  assert(ra_sscanf("1.25e3", "%5lf%31s", &d1, tail) == 2);
  assert(fabs(d1 - 1.25) < 1e-12 && strcmp(tail, "e3") == 0);
  assert(ra_sscanf("1.25e+3", "%6lf%31s", &d1, tail) == 2);
  assert(fabs(d1 - 1.25) < 1e-12 && strcmp(tail, "e+3") == 0);
  assert(call_vsscanf("-12.5e2rest", "%7lf%31s", &d1, tail) == 2);
  assert(fabs(d1 - (-1250.0)) < 1e-9 && strcmp(tail, "rest") == 0);

  /* vsscanf exponent bounds leave errno untouched and keep no inf/nan/hex float */
  errno = 0;
  d1 = 0.0;
  assert(ra_sscanf("1e400", "%lf", &d1) == 1 && isinf(d1) && !signbit(d1) && errno == 0);
  errno = 0;
  d1 = 1.0;
  assert(ra_sscanf("-1e-400", "%lf", &d1) == 1 && d1 == 0.0 && signbit(d1) && errno == 0);
  assert(ra_sscanf("inf", "%lf", &d1) == 0);
  assert(ra_sscanf("nan", "%lf", &d1) == 0);
  assert(ra_sscanf("0x1.8p+1", "%lf%31s", &d1, tail) == 2);
  assert(d1 == 0.0 && strcmp(tail, "x1.8p+1") == 0);

  printf("stdlib_expanded_test: PASS\n");
  return 0;
}
