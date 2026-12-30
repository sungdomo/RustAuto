#include <assert.h>
#include <float.h>
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

extern int ra_snprintf(char *buf, size_t size, const char *fmt, ...);
extern int ra_printf(const char *fmt, ...);

static char g_stream_buf[2048];
static size_t g_stream_len = 0u;
static size_t g_stream_chunks[32];
static size_t g_stream_chunk_count = 0u;

static void stream_reset(void) {
  g_stream_len = 0u;
  g_stream_chunk_count = 0u;
  g_stream_buf[0] = '\0';
}

size_t _rustauto_write(const char *buf, size_t len) {
  if (g_stream_chunk_count < sizeof(g_stream_chunks) / sizeof(g_stream_chunks[0]))
    g_stream_chunks[g_stream_chunk_count++] = len;
  if (buf && len > 0u && g_stream_len + 1u < sizeof(g_stream_buf)) {
    size_t avail = sizeof(g_stream_buf) - 1u - g_stream_len;
    size_t copy = (len < avail) ? len : avail;
    memcpy(g_stream_buf + g_stream_len, buf, copy);
    g_stream_len += copy;
    g_stream_buf[g_stream_len] = '\0';
  }
  return len;
}

static void check_eq(const char *actual, int n, const char *expected) {
  if (n != (int)strlen(expected) || strcmp(actual, expected) != 0) {
    fprintf(stderr, "MISMATCH: got '%s' (n=%d), expected '%s'\n", actual, n, expected);
    assert(0);
  }
}

static void test_bulk_and_truncation(void) {
  static char lit4k[4097];
  static char str4k[4097];
  static char out[4200];
  memset(lit4k, 'L', 4096);
  lit4k[4096] = '\0';
  memset(str4k, 'S', 4096);
  str4k[4096] = '\0';

  /* Multi-kilobyte literal formatting */
  int n = ra_snprintf(out, sizeof(out), "%s", "");
  assert(n == 0 && out[0] == '\0');
  n = ra_snprintf(out, sizeof(out), lit4k);
  assert(n == 4096 && out[4096] == '\0');
  assert(memcmp(out, lit4k, 4096) == 0);

  /* Multi-kilobyte %s formatting */
  memset(out, 0, sizeof(out));
  n = ra_snprintf(out, sizeof(out), "[%s]", str4k);
  assert(n == 4098 && out[0] == '[' && out[4097] == ']' && out[4098] == '\0');
  assert(memcmp(out + 1, str4k, 4096) == 0);

  /* %.*s must use strnlen and not read past precision on non-NUL-terminated buffer */
  char non_nul[4] = {'A', 'B', 'C', 'D'};
  n = ra_snprintf(out, sizeof(out), "[%.4s][%.*s][%.0s]", non_nul, 2, non_nul, non_nul);
  check_eq(out, n, "[ABCD][AB][]");

  /* snprintf(NULL, 0, ...) size probing */
  assert(ra_snprintf(NULL, 0, lit4k) == 4096);
  assert(ra_snprintf(NULL, 0, "[%s]", str4k) == 4098);
  assert(ra_snprintf(NULL, 0, "%4096s", "") == 4096);
  assert(ra_snprintf(NULL, 0, "%.6f", 1e300) == 308);

  /* Truncation boundaries with canary verification */
  char tbuf[16];
  memset(tbuf, 0x5A, sizeof(tbuf));
  n = ra_snprintf(tbuf, 1u, "hello %s", "world");
  assert(n == 11 && tbuf[0] == '\0' && (unsigned char)tbuf[1] == 0x5A);

  memset(tbuf, 0x5A, sizeof(tbuf));
  n = ra_snprintf(tbuf, 6u, "hello %s", "world");
  assert(n == 11 && strcmp(tbuf, "hello") == 0 && (unsigned char)tbuf[6] == 0x5A);

  memset(tbuf, 0x5A, sizeof(tbuf));
  n = ra_snprintf(tbuf, 11u, "hello %s", "world");
  assert(n == 11 && strcmp(tbuf, "hello worl") == 0 && (unsigned char)tbuf[11] == 0x5A);

  memset(tbuf, 0x5A, sizeof(tbuf));
  n = ra_snprintf(tbuf, 12u, "hello %s", "world");
  assert(n == 11 && strcmp(tbuf, "hello world") == 0 && (unsigned char)tbuf[12] == 0x5A);

  /* Truncation mid-padding */
  memset(tbuf, 0x5A, sizeof(tbuf));
  n = ra_snprintf(tbuf, 5u, "%10s", "x");
  assert(n == 10 && strcmp(tbuf, "    ") == 0 && (unsigned char)tbuf[5] == 0x5A);

  /* Large padding (right-aligned, left-aligned, zero-padded) */
  n = ra_snprintf(out, sizeof(out), "%4096s", "END");
  assert(n == 4096 && out[4096] == '\0');
  for (int i = 0; i < 4093; ++i)
    assert(out[i] == ' ');
  assert(memcmp(out + 4093, "END", 3) == 0);

  n = ra_snprintf(out, sizeof(out), "%-4096s", "BEG");
  assert(n == 4096 && out[4096] == '\0');
  assert(memcmp(out, "BEG", 3) == 0);
  for (int i = 3; i < 4096; ++i)
    assert(out[i] == ' ');

  n = ra_snprintf(out, sizeof(out), "%04096d", 42);
  assert(n == 4096 && out[4096] == '\0');
  for (int i = 0; i < 4094; ++i)
    assert(out[i] == '0');
  assert(memcmp(out + 4094, "42", 2) == 0);

  /* Trailing '%' and incomplete specifier edge cases */
  n = ra_snprintf(out, sizeof(out), "abc%");
  check_eq(out, n, "abc");
  n = ra_snprintf(out, sizeof(out), "%");
  check_eq(out, n, "");
  n = ra_snprintf(out, sizeof(out), "abc%10");
  check_eq(out, n, "abc");
  n = ra_snprintf(out, sizeof(out), "a%%b%%c");
  check_eq(out, n, "a%b%c");
}

static void test_streaming_chunks(void) {
  char s200[201];
  memset(s200, 'X', 200);
  s200[200] = '\0';

  /* Exact 127 bytes -> 1 flush of 127 */
  stream_reset();
  int n = ra_printf("%127s", "A");
  assert(n == 127 && g_stream_len == 127u && g_stream_chunk_count == 1u);
  assert(g_stream_chunks[0] == 127u);
  assert(g_stream_buf[0] == ' ' && g_stream_buf[126] == 'A');

  /* Exact 128 bytes -> 1 flush of 128 (no empty trailing flush) */
  stream_reset();
  n = ra_printf("%128s", "B");
  assert(n == 128 && g_stream_len == 128u && g_stream_chunk_count == 1u);
  assert(g_stream_chunks[0] == 128u);
  assert(g_stream_buf[127] == 'B');

  /* Exact 129 bytes -> 128 + 1 */
  stream_reset();
  n = ra_printf("%129s", "C");
  assert(n == 129 && g_stream_len == 129u && g_stream_chunk_count == 2u);
  assert(g_stream_chunks[0] == 128u && g_stream_chunks[1] == 1u);
  assert(g_stream_buf[128] == 'C');

  /* Multi-chunk mix of literal, %s, and padding: 5 + 200 + 100 = 305 -> 128 + 128 + 49 */
  stream_reset();
  n = ra_printf("HEAD:%s%100s", s200, "");
  assert(n == 305 && g_stream_len == 305u && g_stream_chunk_count == 3u);
  assert(g_stream_chunks[0] == 128u && g_stream_chunks[1] == 128u && g_stream_chunks[2] == 49u);
  assert(memcmp(g_stream_buf, "HEAD:", 5) == 0);
  assert(memcmp(g_stream_buf + 5, s200, 200) == 0);
  for (size_t i = 205u; i < 305u; ++i)
    assert(g_stream_buf[i] == ' ');

  /* Large %f through streaming chunks: 1e300 with %.2f = 301 + 1 + 2 = 304 -> 128 + 128 + 48 */
  stream_reset();
  n = ra_printf("%.2f", 1e300);
  assert(n == 304 && g_stream_len == 304u && g_stream_chunk_count == 3u);
  assert(g_stream_chunks[0] == 128u && g_stream_chunks[1] == 128u && g_stream_chunks[2] == 48u);
  assert(g_stream_buf[0] == '1' && g_stream_buf[301] == '.' &&
         g_stream_buf[302] == '0' && g_stream_buf[303] == '0');
}

static void test_large_float(void) {
  char fbuf[512];
  int n;

  /* 1e25 with default, zero, and alternate precision */
  n = ra_snprintf(fbuf, sizeof(fbuf), "%.0f", 1e25);
  assert(n == 26 && fbuf[0] == '1');
  for (int i = 1; i < 26; ++i)
    assert(fbuf[i] == '0');

  n = ra_snprintf(fbuf, sizeof(fbuf), "%#.0f", 1e25);
  assert(n == 27 && fbuf[0] == '1' && fbuf[26] == '.');

  n = ra_snprintf(fbuf, sizeof(fbuf), "%+35.2f", 1e25);
  assert(n == 35);
  assert(memcmp(fbuf, "     +1", 7) == 0);
  assert(memcmp(fbuf + 32, ".00", 3) == 0);

  n = ra_snprintf(fbuf, sizeof(fbuf), "%035.2f", -1e25);
  assert(n == 35);
  assert(memcmp(fbuf, "-000001", 7) == 0);
  assert(memcmp(fbuf + 32, ".00", 3) == 0);

  n = ra_snprintf(fbuf, sizeof(fbuf), "%-35.2f", 1e25);
  assert(n == 35);
  assert(fbuf[0] == '1' && memcmp(fbuf + 26, ".00      ", 9) == 0);

  /* 1e100 */
  n = ra_snprintf(fbuf, sizeof(fbuf), "%.6f", 1e100);
  assert(n == 108 && fbuf[0] == '1' && fbuf[101] == '.');
  for (int i = 1; i < 101; ++i)
    assert(fbuf[i] == '0');
  for (int i = 102; i < 108; ++i)
    assert(fbuf[i] == '0');

  /* 1e300 */
  n = ra_snprintf(fbuf, sizeof(fbuf), "%.0f", 1e300);
  assert(n == 301 && fbuf[0] == '1');
  for (int i = 1; i < 301; ++i)
    assert(fbuf[i] == '0');

  /* 9.999999999999999e307 is nextafter(1e308, 0.0): 308 integer digits */
  n = ra_snprintf(fbuf, sizeof(fbuf), "%.0f", 9.999999999999999e307);
  assert(n == 308 && memcmp(fbuf, "999999999999999", 15) == 0);
  for (int i = 0; i < 308; ++i)
    assert(fbuf[i] >= '0' && fbuf[i] <= '9');

  /* 1e308: 309 integer digits ('1' followed by 308 zeros) */
  n = ra_snprintf(fbuf, sizeof(fbuf), "%.0f", 1e308);
  assert(n == 309 && fbuf[0] == '1');
  for (int i = 1; i < 309; ++i)
    assert(fbuf[i] == '0');

  /* DBL_MAX (1.7976931348623157e308 -> 309 integer digits + ".000000") */
  n = ra_snprintf(fbuf, sizeof(fbuf), "%f", DBL_MAX);
  assert(n == 316 && memcmp(fbuf, "1797693134862316", 16) == 0);
  assert(fbuf[309] == '.' && memcmp(fbuf + 310, "000000", 6) == 0);

  /* Boundary 2^64 (18446744073709551616.0) */
  n = ra_snprintf(fbuf, sizeof(fbuf), "%.0f", 18446744073709551616.0);
  assert(n == 20 && memcmp(fbuf, "1844674407370955", 16) == 0);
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

  test_bulk_and_truncation();
  test_streaming_chunks();
  test_large_float();

  printf("stdio_fmt_edge_test: PASS\n");
  return 0;
}
