#include <assert.h>
#include <float.h>
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

extern int ra_snprintf(char *buf, size_t size, const char *fmt, ...);

static void check_eq(const char *actual, int n, const char *expected) {
  if (n != (int)strlen(expected) || strcmp(actual, expected) != 0) {
    fprintf(stderr, "MISMATCH: got '%s' (n=%d), expected '%s'\n", actual, n, expected);
    assert(0);
  }
}

int main(void) {
  char buf[128];
  int n;

  /* Signed ptrdiff_t %zd / %zi must preserve negative values */
  ptrdiff_t neg = -42;
  n = ra_snprintf(buf, sizeof(buf), "%zd %zi", neg, neg);
  check_eq(buf, n, "-42 -42");

  /* Large finite double >= 2^64 must format without (unsigned long long) UB */
  double big = 1e25;
  n = ra_snprintf(buf, sizeof(buf), "%.0f", big);
  assert(n == 26 && buf[0] == '1');
  for (int i = 0; i < n; ++i)
    assert(buf[i] >= '0' && buf[i] <= '9');

  /* %o octal and # alternate form */
  n = ra_snprintf(buf, sizeof(buf), "%o %#o %#o %#.0o %#.3o %#05o",
                  0u, 0u, 8u, 0u, 8u, 8u);
  check_eq(buf, n, "0 0 010 0 010 00010");
  n = ra_snprintf(buf, sizeof(buf), "%llo", 0123456701234567ULL);
  check_eq(buf, n, "123456701234567");

  /* # alternate form for %x, %X, %f */
  n = ra_snprintf(buf, sizeof(buf), "%#x %#X %#x %#06x %#.0f",
                  0u, 0xabu, 0xabu, 0x2au, 3.0);
  check_eq(buf, n, "0 0XAB 0xab 0x002a 3.");

  /* * dynamic width and precision (positive, negative width -> left, negative prec -> omitted) */
  n = ra_snprintf(buf, sizeof(buf), "[%*d][%*d][%.*s][%*.*f][%.*d]",
                  5, 42, -5, 42, 3, "abcdef", 8, 2, 1.5, -3, 7);
  check_eq(buf, n, "[   42][42   ][abc][    1.50][7]");
  n = ra_snprintf(buf, sizeof(buf), "[%.*f]", -5, 1.5);
  check_eq(buf, n, "[1.500000]");

  /* h, hh, j, t length modifiers (including narrowing after promotion) */
  n = ra_snprintf(buf, sizeof(buf), "%hhd %hhu %hhx %hd %hu %hx",
                  0x1FF, 0x1FFu, 0x1234u, 0x10001, 0x10002u, 0x12345u);
  check_eq(buf, n, "-1 255 34 1 2 2345");
  n = ra_snprintf(buf, sizeof(buf), "%jd %ju %td %tu",
                  (intmax_t)-1234567890123LL, (uintmax_t)9876543210987ULL,
                  (ptrdiff_t)-77, (ptrdiff_t)77);
  check_eq(buf, n, "-1234567890123 9876543210987 -77 77");

  /* %e and %E */
  n = ra_snprintf(buf, sizeof(buf), "%e %E %.2e %#.0e", 0.0, -0.0, 1234.5, 9.9);
  check_eq(buf, n, "0.000000e+00 -0.000000E+00 1.23e+03 1.e+01");
  n = ra_snprintf(buf, sizeof(buf), "%.2e %.2E", 0.0001234, 1e105);
  check_eq(buf, n, "1.23e-04 1.00E+105");
  n = ra_snprintf(buf, sizeof(buf), "%e %E %e %E", (double)NAN, (double)NAN, (double)INFINITY, -(double)INFINITY);
  check_eq(buf, n, "nan NAN inf -INF");

  /* %g and %G */
  n = ra_snprintf(buf, sizeof(buf), "%g %#g %g %g %G", 0.0, 0.0, 123.456, 1234567.0, 0.00001);
  check_eq(buf, n, "0 0.00000 123.456 1.23457e+06 1E-05");
  n = ra_snprintf(buf, sizeof(buf), "%g %#g %.2g %.0g %#.0g", 0.0001, 123456.0, 99.9, 1.5, 1.5);
  check_eq(buf, n, "0.0001 123456. 1e+02 2 2.");
  n = ra_snprintf(buf, sizeof(buf), "%g %g %G", -0.0, (double)INFINITY, -(double)INFINITY);
  check_eq(buf, n, "-0 inf -INF");

  /* %a and %A (normal, zero, negative zero, subnormal, precision, rounding, alternate form) */
  n = ra_snprintf(buf, sizeof(buf), "%a %A %a %#a", 0.0, -0.0, 1.0, 1.0);
  check_eq(buf, n, "0x0p+0 -0X0P+0 0x1p+0 0x1.p+0");
  n = ra_snprintf(buf, sizeof(buf), "%a %A %.1a %.0a", 1.5, 10.25, 1.5, 1.5);
  check_eq(buf, n, "0x1.8p+0 0X1.48P+3 0x1.8p+0 0x1p+1");
  n = ra_snprintf(buf, sizeof(buf), "%a %a", DBL_TRUE_MIN, 0x0.8p-1022);
  check_eq(buf, n, "0x0.0000000000001p-1022 0x0.8p-1022");
  n = ra_snprintf(buf, sizeof(buf), "%010a %a %A", 1.0, (double)NAN, (double)INFINITY);
  check_eq(buf, n, "0x00001p+0 nan INF");

  /* Multi-argument va_list synchronization across all new specifiers */
  n = ra_snprintf(buf, sizeof(buf), "%o|%.1e|%g|%a|%d", 63u, 12.0, 0.25, 2.0, 99);
  check_eq(buf, n, "77|1.2e+01|0.25|0x1p+1|99");

  printf("stdio_fmt_edge_test: PASS\n");
  return 0;
}
