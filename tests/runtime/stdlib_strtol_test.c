#include <assert.h>
#include <errno.h>
#include <limits.h>
#include <stdio.h>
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

extern unsigned long ra_strtoul(const char *nptr, char **endptr, int base);
extern long ra_strtol(const char *nptr, char **endptr, int base);
extern int ra_atoi(const char *nptr);
extern long ra_atol(const char *nptr);

int main(void) {
  char *end = NULL;

  /* Invalid base checks (base == 1 and base > 36) */
  errno = 0;
  assert(ra_strtoul("123", &end, 1) == 0UL);
  assert(errno == EINVAL && strcmp(end, "123") == 0);

  errno = 0;
  assert(ra_strtol("123", &end, 37) == 0L);
  assert(errno == EINVAL && strcmp(end, "123") == 0);

  /* "0x" without hex digits must stop at 'x', not rewind to nptr */
  errno = 0;
  assert(ra_strtoul("0x", &end, 0) == 0UL);
  assert(strcmp(end, "x") == 0);

  errno = 0;
  assert(ra_strtol("0Xzz", &end, 16) == 0L);
  assert(strcmp(end, "Xzz") == 0);

  /* Valid hex */
  assert(ra_strtoul("0x2a", &end, 0) == 42UL && *end == '\0');

  /* Exact LONG_MIN without signed overflow UB */
  char buf[64];
  snprintf(buf, sizeof(buf), "%ld", LONG_MIN);
  errno = 0;
  assert(ra_strtol(buf, &end, 10) == LONG_MIN);
  assert(errno == 0 && *end == '\0');

  /* Exact LONG_MAX */
  snprintf(buf, sizeof(buf), "  +%ld", LONG_MAX);
  errno = 0;
  assert(ra_strtol(buf, &end, 10) == LONG_MAX);
  assert(errno == 0 && *end == '\0');

  /* LONG_MAX + 1 overflow with trailing non-digits */
  snprintf(buf, sizeof(buf), "%luxyz", (unsigned long)LONG_MAX + 1UL);
  errno = 0;
  assert(ra_strtol(buf, &end, 10) == LONG_MAX);
  assert(errno == ERANGE && strcmp(end, "xyz") == 0);

  /* LONG_MIN - 1 underflow with trailing non-digits */
  snprintf(buf, sizeof(buf), "-%lutail", (unsigned long)LONG_MAX + 2UL);
  errno = 0;
  assert(ra_strtol(buf, &end, 10) == LONG_MIN);
  assert(errno == ERANGE && strcmp(end, "tail") == 0);

  /* Exact ULONG_MAX */
  snprintf(buf, sizeof(buf), "%lu", ULONG_MAX);
  errno = 0;
  assert(ra_strtoul(buf, &end, 10) == ULONG_MAX);
  assert(errno == 0 && *end == '\0');

  /* ULONG_MAX + 1 decimal overflow (2^(4k)-1 always ends in '5') */
  size_t len = strlen(buf);
  assert(len > 0 && buf[len - 1] == '5');
  buf[len - 1] = '6';
  strcat(buf, "end");
  errno = 0;
  assert(ra_strtoul(buf, &end, 10) == ULONG_MAX);
  assert(errno == ERANGE && strcmp(end, "end") == 0);

  /* ULONG_MAX + 1 hexadecimal overflow */
  snprintf(buf, sizeof(buf), "0x1%0*xrest", (int)(sizeof(unsigned long) * 2), 0u);
  errno = 0;
  assert(ra_strtoul(buf, &end, 0) == ULONG_MAX);
  assert(errno == ERANGE && strcmp(end, "rest") == 0);

  /* Negative unsigned wrap */
  errno = 0;
  assert(ra_strtoul("-1", &end, 10) == ULONG_MAX);
  assert(errno == 0 && *end == '\0');

  errno = 0;
  assert(ra_strtoul("-0", &end, 10) == 0UL);
  assert(errno == 0 && *end == '\0');

  errno = 0;
  assert(ra_strtoul("-42", &end, 10) == (0UL - 42UL));
  assert(errno == 0 && *end == '\0');

  snprintf(buf, sizeof(buf), "-%lu", ULONG_MAX);
  errno = 0;
  assert(ra_strtoul(buf, &end, 10) == 1UL);
  assert(errno == 0 && *end == '\0');

  /* Negative unsigned overflow: -(ULONG_MAX + 1) */
  len = strlen(buf);
  assert(len > 1 && buf[len - 1] == '5');
  buf[len - 1] = '6';
  strcat(buf, "neg");
  errno = 0;
  assert(ra_strtoul(buf, &end, 10) == ULONG_MAX);
  assert(errno == ERANGE && strcmp(end, "neg") == 0);

  /* endptr advancement past many overflowed digits */
  errno = 0;
  assert(ra_strtol("999999999999999999999999999999abc", &end, 10) == LONG_MAX);
  assert(errno == ERANGE && strcmp(end, "abc") == 0);

  errno = 0;
  assert(ra_strtol("-999999999999999999999999999999abc", &end, 10) == LONG_MIN);
  assert(errno == ERANGE && strcmp(end, "abc") == 0);

  errno = 0;
  assert(ra_strtoul("999999999999999999999999999999abc", &end, 10) == ULONG_MAX);
  assert(errno == ERANGE && strcmp(end, "abc") == 0);

  /* No-digit inputs preserve nptr and leave errno untouched */
  const char *no_digits = "   -";
  errno = 0;
  assert(ra_strtol(no_digits, &end, 10) == 0L);
  assert(errno == 0 && end == no_digits);

  errno = 0;
  assert(ra_strtoul(no_digits, &end, 10) == 0UL);
  assert(errno == 0 && end == no_digits);

  /* Negative invalid base */
  errno = 0;
  assert(ra_strtol("123", &end, -1) == 0L);
  assert(errno == EINVAL && strcmp(end, "123") == 0);

  /* Base 8 (auto-detected and explicit, stopping at '8', overflow) */
  errno = 0;
  assert(ra_strtol("077", &end, 0) == 63L && errno == 0 && *end == '\0');
  errno = 0;
  assert(ra_strtol("-077", &end, 0) == -63L && errno == 0 && *end == '\0');
  errno = 0;
  assert(ra_strtoul("07558", &end, 0) == 0755UL && errno == 0 && strcmp(end, "8") == 0);
  errno = 0;
  assert(ra_strtoul("755", &end, 8) == 0755UL && errno == 0 && *end == '\0');

  snprintf(buf, sizeof(buf), "%lo", ULONG_MAX);
  errno = 0;
  assert(ra_strtoul(buf, &end, 8) == ULONG_MAX && errno == 0 && *end == '\0');

  snprintf(buf, sizeof(buf), "0%lo0xyz", ULONG_MAX);
  errno = 0;
  assert(ra_strtoul(buf, &end, 0) == ULONG_MAX && errno == ERANGE && strcmp(end, "xyz") == 0);

  snprintf(buf, sizeof(buf), "-%lo0tail", (unsigned long)LONG_MAX);
  errno = 0;
  assert(ra_strtol(buf, &end, 8) == LONG_MIN && errno == ERANGE && strcmp(end, "tail") == 0);

  /* Base 16 (with/without prefix, mixed case, -0x without hex digits, exact bounds) */
  errno = 0;
  assert(ra_strtol("-0x", &end, 0) == 0L && errno == 0 && strcmp(end, "x") == 0);
  errno = 0;
  assert(ra_strtoul("DeadBeef", &end, 16) == 0xdeadbeefUL && errno == 0 && *end == '\0');
  errno = 0;
  assert(ra_strtol("-0x1aF", &end, 16) == -0x1afL && errno == 0 && *end == '\0');

  snprintf(buf, sizeof(buf), "%lx", (unsigned long)LONG_MAX);
  errno = 0;
  assert(ra_strtol(buf, &end, 16) == LONG_MAX && errno == 0 && *end == '\0');

  snprintf(buf, sizeof(buf), "-0x%lx", (unsigned long)LONG_MAX + 1UL);
  errno = 0;
  assert(ra_strtol(buf, &end, 0) == LONG_MIN && errno == 0 && *end == '\0');

  snprintf(buf, sizeof(buf), "-0x%lx", (unsigned long)LONG_MAX + 2UL);
  errno = 0;
  assert(ra_strtol(buf, &end, 0) == LONG_MIN && errno == ERANGE && *end == '\0');

  /* General bases (base 2, base 7, base 36, plus overflow with trailing digits) */
  errno = 0;
  assert(ra_strtoul("1011012", &end, 2) == 45UL && errno == 0 && strcmp(end, "2") == 0);
  errno = 0;
  assert(ra_strtol("-101101", &end, 2) == -45L && errno == 0 && *end == '\0');
  errno = 0;
  assert(ra_strtoul("11111111111111111111111111111111111111111111111111111111111111111xyz",
                    &end, 2) == ULONG_MAX);
  assert(errno == ERANGE && strcmp(end, "xyz") == 0);

  errno = 0;
  assert(ra_strtol("  +123456", &end, 7) == 22875L && errno == 0 && *end == '\0');
  errno = 0;
  assert(ra_strtoul("zZ", &end, 36) == (35UL * 36UL + 35UL) && errno == 0 && *end == '\0');
  errno = 0;
  assert(ra_strtol("-10", &end, 36) == -36L && errno == 0 && *end == '\0');
  errno = 0;
  assert(ra_strtoul("zzzzzzzzzzzzzzzzzzzzzz!", &end, 36) == ULONG_MAX);
  assert(errno == ERANGE && strcmp(end, "!") == 0);

  /* atoi / atol and NULL endptr */
  assert(ra_atoi("  -12345abc") == -12345);
  assert(ra_atoi("+42") == 42);
  assert(ra_atol("  987654321") == 987654321L);
  assert(ra_strtol("0x10", NULL, 0) == 16L);
  assert(ra_strtoul("077", NULL, 0) == 63UL);

  printf("stdlib_strtol_test: PASS\n");
  return 0;
}
