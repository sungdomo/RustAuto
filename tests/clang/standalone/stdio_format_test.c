#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int check_fmt(const char *expected, const char *fmt, ...) {
  char buf[128];
  memset(buf, 0x5A, sizeof(buf));
  va_list ap;
  va_start(ap, fmt);
  int ret = vsnprintf(buf, sizeof(buf), fmt, ap);
  va_end(ap);
  size_t elen = strlen(expected);
  if (ret != (int)elen)
    return 0;
  if (strcmp(buf, expected) != 0)
    return 0;
  return 1;
}

static int test_unsigned_decimal(void) {
  if (!check_fmt("0", "%u", 0u))
    return 10;
  if (!check_fmt("0", "%llu", 0ULL))
    return 11;
  if (!check_fmt("1", "%u", 1u))
    return 12;
  if (!check_fmt("9", "%u", 9u))
    return 13;
  if (!check_fmt("10", "%u", 10u))
    return 14;
  if (!check_fmt("4294967295", "%u", (unsigned int)UINT32_MAX))
    return 15;
  if (!check_fmt("4294967295", "%llu", (unsigned long long)UINT32_MAX))
    return 16;
  if (!check_fmt("4294967296", "%llu", (unsigned long long)UINT32_MAX + 1ULL))
    return 17;
  if (!check_fmt("18446744073709551615", "%llu", (unsigned long long)UINT64_MAX))
    return 18;
  return 0;
}

static int test_signed_decimal(void) {
  if (!check_fmt("0", "%d", 0))
    return 20;
  if (!check_fmt("0", "%i", 0))
    return 21;
  if (!check_fmt("-42", "%d", -42))
    return 22;
  if (!check_fmt("+42", "%+d", 42))
    return 23;
  if (!check_fmt(" 42", "% d", 42))
    return 24;
  if (!check_fmt("-2147483648", "%d", (int)INT32_MIN))
    return 25;
  if (!check_fmt("2147483647", "%d", (int)INT32_MAX))
    return 26;
  if (!check_fmt("-9223372036854775808", "%lld", (long long)INT64_MIN))
    return 27;
  if (!check_fmt("9223372036854775807", "%lld", (long long)INT64_MAX))
    return 28;
  return 0;
}

static int test_hex_and_pointer(void) {
  if (!check_fmt("0", "%x", 0u))
    return 30;
  if (!check_fmt("0", "%X", 0u))
    return 31;
  if (!check_fmt("f", "%x", 0xfu))
    return 32;
  if (!check_fmt("10", "%x", 0x10u))
    return 33;
  if (!check_fmt("deadbeef", "%x", 0xdeadbeefu))
    return 34;
  if (!check_fmt("DEADBEEF", "%X", 0xdeadbeefu))
    return 35;
  if (!check_fmt("ffffffff", "%x", (unsigned int)UINT32_MAX))
    return 36;
  if (!check_fmt("FFFFFFFF", "%X", (unsigned int)UINT32_MAX))
    return 37;
  if (!check_fmt("100000000", "%llx", (unsigned long long)UINT32_MAX + 1ULL))
    return 38;
  if (!check_fmt("100000000", "%llX", (unsigned long long)UINT32_MAX + 1ULL))
    return 39;
  if (!check_fmt("ffffffffffffffff", "%llx", (unsigned long long)UINT64_MAX))
    return 40;
  if (!check_fmt("FFFFFFFFFFFFFFFF", "%llX", (unsigned long long)UINT64_MAX))
    return 41;
  if (!check_fmt("123456789abcdef", "%llx", 0x0123456789abcdefULL))
    return 42;
  if (!check_fmt("123456789ABCDEF", "%llX", 0x0123456789abcdefULL))
    return 43;
  if (!check_fmt("0x1234abcd", "%p", (void *)(uintptr_t)0x1234abcdU))
    return 44;
  if (!check_fmt("0xdeadbeef", "%p", (void *)(uintptr_t)0xdeadbeefU))
    return 45;
#if defined(__TRICORE__) || defined(__RH850__) || defined(RUSTAUTO_STDIO_TEST)
  if (!check_fmt("0x0", "%p", (void *)0))
    return 46;
#endif
  return 0;
}

static int test_width_padding_precision(void) {
  if (!check_fmt("", "%.0d", 0))
    return 50;
  if (!check_fmt("", "%.0u", 0u))
    return 51;
  if (!check_fmt("", "%.0x", 0u))
    return 52;
  if (!check_fmt("    ", "%4.0u", 0u))
    return 53;
  if (!check_fmt("0000002a", "%08x", 0x2au))
    return 54;
  if (!check_fmt("0000002A", "%08X", 0x2au))
    return 55;
  if (!check_fmt("2a      ", "%-8x", 0x2au))
    return 56;
  if (!check_fmt("      2a", "%8x", 0x2au))
    return 57;
  if (!check_fmt("-0000042", "%08d", -42))
    return 58;
  if (!check_fmt("-42     ", "%-8d", -42))
    return 59;
  if (!check_fmt("000042", "%.6u", 42u))
    return 60;
  if (!check_fmt("  0042", "%6.4d", 42))
    return 61;
  if (!check_fmt("  0x2a", "%6p", (void *)(uintptr_t)0x2aU))
    return 62;
  return 0;
}

static int test_float_formatting(void) {
  /* Precision 0 */
  if (!check_fmt("0", "%.0f", 0.0))
    return 70;
  if (!check_fmt("3", "%.0f", 3.141592653589))
    return 71;
  if (!check_fmt("2", "%.0f", 1.5))
    return 72;
  if (!check_fmt("-2", "%.0f", -1.5))
    return 73;

  /* Precision 6 (default %f and explicit %.6f) */
  if (!check_fmt("0.000000", "%f", 0.0))
    return 74;
  if (!check_fmt("3.141593", "%f", 3.141592653589))
    return 75;
  if (!check_fmt("2.000000", "%.6f", 1.9999999))
    return 76;
  if (!check_fmt("-1.000000", "%.6f", -0.9999999))
    return 77;

  /* Precision 9 (upper boundary of 32-bit fractional fast path) */
  if (!check_fmt("0.000000000", "%.9f", 0.0))
    return 78;
  if (!check_fmt("3.141592654", "%.9f", 3.141592653589))
    return 79;
  if (!check_fmt("10.000000000", "%.9f", 9.9999999999))
    return 80;

  /* Precision 12 (64-bit fractional path) */
  if (!check_fmt("0.000000000000", "%.12f", 0.0))
    return 81;
  if (!check_fmt("3.141592653589", "%.12f", 3.141592653589))
    return 82;
  if (!check_fmt("1.000000000000", "%.12f", 0.9999999999999))
    return 83;

  /* Large integer part (> UINT32_MAX) and width/zero-padding */
  if (!check_fmt("4294967296.25", "%.2f", 4294967296.25))
    return 84;
  if (!check_fmt("-000003.50", "%010.2f", -3.5))
    return 85;
  return 0;
}

static int test_snprintf_truncation(void) {
  int (*volatile fn_snprintf)(char *, size_t, const char *, ...) = snprintf;
  int (*volatile fn_sprintf)(char *, const char *, ...) = sprintf;

  char small[6];
  int ret = fn_snprintf(small, sizeof(small), "%08x", 0x12345678u);
  if (ret != 8)
    return 90;
  if (strcmp(small, "12345") != 0)
    return 91;

  char out[32];
  int sret = fn_sprintf(out, "%s:%d:%04x:%u", "ECU", -42, 0x2au, 99u);
  if (sret != 15)
    return 92;
  if (strcmp(out, "ECU:-42:002a:99") != 0)
    return 93;
  return 0;
}

static int test_octal_alt_dynamic_and_lengths(void) {
  if (!check_fmt("0", "%o", 0u))
    return 100;
  if (!check_fmt("0", "%#o", 0u))
    return 101;
  if (!check_fmt("010", "%#o", 8u))
    return 102;
  if (!check_fmt("77", "%o", 63u))
    return 103;
  if (!check_fmt("0", "%#x", 0u))
    return 104;
  if (!check_fmt("0x2a", "%#x", 0x2au))
    return 105;
  if (!check_fmt("0X2A", "%#X", 0x2au))
    return 106;
  if (!check_fmt("3.", "%#.0f", 3.0))
    return 107;
  if (!check_fmt("   42", "%*d", 5, 42))
    return 108;
  if (!check_fmt("42   ", "%*d", -5, 42))
    return 109;
  if (!check_fmt("abc", "%.*s", 3, "abcdef"))
    return 110;
  if (!check_fmt("1.500000", "%.*f", -1, 1.5))
    return 111;
  if (!check_fmt("-1", "%hhd", 0x1FF))
    return 112;
  if (!check_fmt("255", "%hhu", 0x1FFu))
    return 113;
  if (!check_fmt("1", "%hd", 0x10001))
    return 114;
  if (!check_fmt("-1234567890123", "%jd", (intmax_t)-1234567890123LL))
    return 115;
  if (!check_fmt("-42", "%td", (ptrdiff_t)-42))
    return 116;
  return 0;
}

static int test_extended_float_specifiers(void) {
  if (!check_fmt("0.000000e+00", "%e", 0.0))
    return 120;
  if (!check_fmt("1.23E+03", "%.2E", 1234.5))
    return 121;
  if (!check_fmt("1.23e-04", "%.2e", 0.0001234))
    return 122;
  if (!check_fmt("123.456", "%g", 123.456))
    return 123;
  if (!check_fmt("1.23457e+06", "%g", 1234567.0))
    return 124;
  if (!check_fmt("1E-05", "%G", 0.00001))
    return 125;
  if (!check_fmt("0.00000", "%#g", 0.0))
    return 126;
  if (!check_fmt("0x0p+0", "%a", 0.0))
    return 127;
  if (!check_fmt("0x1.8p+0", "%a", 1.5))
    return 128;
  if (!check_fmt("0X1.48P+3", "%A", 10.25))
    return 129;
  if (!check_fmt("77|1.2e+01|0.25|0x1p+1|99", "%o|%.1e|%g|%a|%d", 63u, 12.0, 0.25, 2.0, 99))
    return 130;
  return 0;
}

int main(void) {
  int rc = 0;
  if ((rc = test_unsigned_decimal()) != 0)
    return rc;
  if ((rc = test_signed_decimal()) != 0)
    return rc;
  if ((rc = test_hex_and_pointer()) != 0)
    return rc;
  if ((rc = test_width_padding_precision()) != 0)
    return rc;
  if ((rc = test_float_formatting()) != 0)
    return rc;
  if ((rc = test_snprintf_truncation()) != 0)
    return rc;
  if ((rc = test_octal_alt_dynamic_and_lengths()) != 0)
    return rc;
  if ((rc = test_extended_float_specifiers()) != 0)
    return rc;
  return 0;
}
