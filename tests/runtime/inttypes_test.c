#include <errno.h>
#include <inttypes.h>
#include <limits.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

__asm__(
    ".bss\n"
    ".balign 16\n"
    ".globl __HEAP_BEGIN\n"
    "__HEAP_BEGIN:\n"
    ".space 4096\n"
    ".globl __HEAP_END\n"
    "__HEAP_END:\n"
    ".previous\n");

static int fail(int code) { return code; }

int main(void) {
  char buf[128];

  /* Exact-width PRI* / SCN* round-trips (d, i, o, u, x, X) */
  {
    int8_t s8 = -42, r_s8 = 0;
    uint8_t u8 = 0xD5u, r_u8 = 0u, r_o8 = 0u, r_x8 = 0u;
    int16_t s16 = -12345, r_s16 = 0;
    uint16_t u16 = 0xBEEFu, r_u16 = 0u, r_o16 = 0u, r_x16 = 0u;
    int32_t s32 = -123456789, r_s32 = 0;
    uint32_t u32 = 0xCAFEBABEu, r_u32 = 0u, r_o32 = 0u, r_x32 = 0u;
    int64_t s64 = -9000000000000000001LL, r_s64 = 0;
    uint64_t u64 = 0xFEDCBA9876543210ULL, r_u64 = 0u, r_o64 = 0u, r_x64 = 0u;

    snprintf(buf, sizeof(buf),
             "%" PRId8 " %" PRIu8 " %" PRIo8 " %" PRIx8 " %" PRIX8,
             s8, u8, u8, u8, u8);
    if (sscanf(buf, "%" SCNd8 " %" SCNu8 " %" SCNo8 " %" SCNx8,
               &r_s8, &r_u8, &r_o8, &r_x8) != 4)
      return fail(1);
    if (r_s8 != s8 || r_u8 != u8 || r_o8 != u8 || r_x8 != u8)
      return fail(2);

    snprintf(buf, sizeof(buf),
             "%" PRId16 " %" PRIu16 " %" PRIo16 " %" PRIx16 " %" PRIX16,
             s16, u16, u16, u16, u16);
    if (sscanf(buf, "%" SCNd16 " %" SCNu16 " %" SCNo16 " %" SCNx16,
               &r_s16, &r_u16, &r_o16, &r_x16) != 4)
      return fail(3);
    if (r_s16 != s16 || r_u16 != u16 || r_o16 != u16 || r_x16 != u16)
      return fail(4);

    snprintf(buf, sizeof(buf),
             "%" PRId32 " %" PRIu32 " %" PRIo32 " %" PRIx32 " %" PRIX32,
             s32, u32, u32, u32, u32);
    if (sscanf(buf, "%" SCNd32 " %" SCNu32 " %" SCNo32 " %" SCNx32,
               &r_s32, &r_u32, &r_o32, &r_x32) != 4)
      return fail(5);
    if (r_s32 != s32 || r_u32 != u32 || r_o32 != u32 || r_x32 != u32)
      return fail(6);

    snprintf(buf, sizeof(buf),
             "%" PRId64 " %" PRIu64 " %" PRIo64 " %" PRIx64 " %" PRIX64,
             s64, u64, u64, u64, u64);
    if (sscanf(buf, "%" SCNd64 " %" SCNu64 " %" SCNo64 " %" SCNx64,
               &r_s64, &r_u64, &r_o64, &r_x64) != 4)
      return fail(7);
    if (r_s64 != s64 || r_u64 != u64 || r_o64 != u64 || r_x64 != u64)
      return fail(8);
  }

  /* LEAST*, FAST*, MAX, PTR round-trips */
  {
    int_least8_t l8 = -7, r_l8 = 0;
    uint_least16_t l16 = 0x1234u, r_l16 = 0u;
    int_least32_t l32 = -55555, r_l32 = 0;
    uint_least64_t l64 = 0x123456789ABCDEF0ULL, r_l64 = 0u;

    snprintf(buf, sizeof(buf),
             "%" PRIiLEAST8 " %" PRIoLEAST16 " %" PRIdLEAST32 " %" PRIxLEAST64,
             l8, l16, l32, l64);
    if (sscanf(buf,
               "%" SCNiLEAST8 " %" SCNoLEAST16 " %" SCNdLEAST32 " %" SCNxLEAST64,
               &r_l8, &r_l16, &r_l32, &r_l64) != 4)
      return fail(9);
    if (r_l8 != l8 || r_l16 != l16 || r_l32 != l32 || r_l64 != l64)
      return fail(10);

    int_fast8_t f8 = -99, r_f8 = 0;
    uint_fast16_t f16 = 0x4321u, r_f16 = 0u;
    int_fast32_t f32 = -987654, r_f32 = 0;
    uint_fast64_t f64 = 0x0FEDCBA987654321ULL, r_f64 = 0u;

    snprintf(buf, sizeof(buf),
             "%" PRIdFAST8 " %" PRIuFAST16 " %" PRIiFAST32 " %" PRIxFAST64,
             f8, f16, f32, f64);
    if (sscanf(buf,
               "%" SCNdFAST8 " %" SCNuFAST16 " %" SCNiFAST32 " %" SCNxFAST64,
               &r_f8, &r_f16, &r_f32, &r_f64) != 4)
      return fail(11);
    if (r_f8 != f8 || r_f16 != f16 || r_f32 != f32 || r_f64 != f64)
      return fail(12);

    intmax_t smax = -1234567890123456789LL, r_smax = 0;
    uintmax_t umax = 0xAAAABBBBCCCCDDDDULL, r_umax = 0u;
    intptr_t sptr = (intptr_t)-0x12345, r_sptr = 0;
    uintptr_t uptr = (uintptr_t)0xDEADBEEFu, r_uptr = 0u;

    snprintf(buf, sizeof(buf),
             "%" PRIdMAX " %" PRIxMAX " %" PRIdPTR " %" PRIxPTR,
             smax, umax, sptr, uptr);
    if (sscanf(buf,
               "%" SCNdMAX " %" SCNxMAX " %" SCNdPTR " %" SCNxPTR,
               &r_smax, &r_umax, &r_sptr, &r_uptr) != 4)
      return fail(13);
    if (r_smax != smax || r_umax != umax || r_sptr != sptr || r_uptr != uptr)
      return fail(14);
  }

  /* imaxabs and imaxdiv */
  if (imaxabs((intmax_t)-123456789012345LL) != (intmax_t)123456789012345LL)
    return fail(15);
  if (imaxabs((intmax_t)0) != 0 || imaxabs(INTMAX_MAX) != INTMAX_MAX)
    return fail(16);

  imaxdiv_t d1 = imaxdiv((intmax_t)-1000000000007LL, (intmax_t)1000LL);
  if (d1.quot != (intmax_t)-1000000000LL || d1.rem != (intmax_t)-7LL)
    return fail(17);
  imaxdiv_t d2 = imaxdiv((intmax_t)1000000000007LL, (intmax_t)-1000LL);
  if (d2.quot != (intmax_t)-1000000000LL || d2.rem != (intmax_t)7LL)
    return fail(18);

  /* strtoimax / strtoumax normal, boundary, overflow, and invalid base */
  char *end = NULL;
  errno = 0;
  if (strtoimax("  -9223372036854775808", &end, 10) != INTMAX_MIN ||
      errno != 0 || *end != '\0')
    return fail(19);
  errno = 0;
  if (strtoimax("9223372036854775807tail", &end, 10) != INTMAX_MAX ||
      errno != 0 || strcmp(end, "tail") != 0)
    return fail(20);
  errno = 0;
  if (strtoimax("9223372036854775808", &end, 10) != INTMAX_MAX ||
      errno != ERANGE || *end != '\0')
    return fail(21);
  errno = 0;
  if (strtoimax("-9223372036854775809", &end, 10) != INTMAX_MIN ||
      errno != ERANGE || *end != '\0')
    return fail(22);
  errno = 0;
  if (strtoimax("0x7f", &end, 0) != 127 || errno != 0 || *end != '\0')
    return fail(23);
  errno = 0;
  if (strtoimax("077", &end, 0) != 63 || errno != 0 || *end != '\0')
    return fail(24);
  errno = 0;
  if (strtoimax("123", &end, 1) != 0 || errno != EINVAL)
    return fail(25);

  errno = 0;
  if (strtoumax("0xFFFFFFFFFFFFFFFF", &end, 0) != UINTMAX_MAX ||
      errno != 0 || *end != '\0')
    return fail(26);
  errno = 0;
  if (strtoumax("18446744073709551616", &end, 10) != UINTMAX_MAX ||
      errno != ERANGE || *end != '\0')
    return fail(27);
  errno = 0;
  if (strtoumax("-1", &end, 10) != UINTMAX_MAX || errno != 0 || *end != '\0')
    return fail(28);
  errno = 0;
  if (strtoumax("zz", &end, 36) != (uintmax_t)(35u * 36u + 35u) ||
      errno != 0 || *end != '\0')
    return fail(29);
  errno = 0;
  if (strtoumax("123", &end, 37) != 0u || errno != EINVAL)
    return fail(30);

  return 0;
}
