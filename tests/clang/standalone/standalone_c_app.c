#include <ctype.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef __TRICORE__
#include <rustauto_tricore.h>
#elif defined(__RH850__)
#include <rustauto_rh850.h>
#endif

static int cmp_i32(const void *a, const void *b) {
  int32_t x = *(const int32_t *)a;
  int32_t y = *(const int32_t *)b;
  return (x > y) - (x < y);
}

static uint32_t hash_bytes(uint32_t h, const void *data, size_t n) {
  const uint8_t *p = (const uint8_t *)data;
  for (size_t i = 0; i < n; ++i)
    h = (h ^ p[i]) * 16777619u;
  return h;
}

int main(void) {
  uint32_t h = 2166136261u;

#ifdef __TRICORE__
  __tricore_nop();
  __tricore_isync();
#elif defined(__RH850__)
  __rh850_nop();
  __rh850_synci();
#endif

  /* string.h: memcpy, memmove (overlap), memset, strcmp, strlen */
  char buf[64];
  memset(buf, 0, sizeof(buf));
  const char *src = "RustAuto-C11";
  memcpy(buf, src, strlen(src) + 1u);
  memmove(buf + 4, buf, 8u);
  h = hash_bytes(h, buf, 12u);
  h = (h * 31u) + (uint32_t)(strcmp(buf + 4, "RustAuto") == 0 ? 11u : 3u);
  h = (h * 31u) + (uint32_t)strlen(src);

  /* stdio.h + ctype.h + strtol */
  char fmtbuf[64];
  int n = snprintf(fmtbuf, sizeof(fmtbuf), "%s:%d:%04x:%u", "ECU", -42, 0x2Au, 99u);
  h = (h * 31u) + (uint32_t)n;
  h = hash_bytes(h, fmtbuf, (size_t)n);
  h = (h * 31u) + (uint32_t)(toupper('a') + tolower('Z') + (isdigit('7') != 0) + (isalpha('q') != 0));
  char *end = NULL;
  long parsed = strtol("  -1234xyz", &end, 10);
  h = (h * 31u) + (uint32_t)parsed + (uint32_t)(end ? *end : 0);

  /* stdlib.h: malloc, calloc, realloc, free, qsort */
  int32_t *arr = (int32_t *)malloc(4u * sizeof(int32_t));
  if (!arr)
    return 1;
  arr[0] = 42;
  arr[1] = -7;
  arr[2] = 19;
  arr[3] = 3;
  arr = (int32_t *)realloc(arr, 6u * sizeof(int32_t));
  if (!arr)
    return 2;
  arr[4] = 100;
  arr[5] = -55;
  qsort(arr, 6u, sizeof(int32_t), cmp_i32);
  for (int i = 0; i < 6; ++i)
    h = (h * 37u) ^ (uint32_t)(arr[i] + 1000);
  free(arr);

  uint32_t *z = (uint32_t *)calloc(4u, sizeof(uint32_t));
  if (!z)
    return 3;
  h ^= z[0] + z[1] + z[2] + z[3];
  free(z);

  /* math.h + compiler-rt 64-bit div/mod + soft-fp */
  float sf = sqrtf(144.0f) + fabsf(-3.5f) + floorf(2.9f);
  int si = (int)(sinf(0.5f) * 1000.0f);
  int64_t big = 9876543210123LL;
  int64_t q = big / 12345LL;
  int64_t r = big % 12345LL;
  h = (h * 31u) + (uint32_t)(int)sf + (uint32_t)si;
  h ^= (uint32_t)(q ^ r);

  /* Return 7-bit exit status so POSIX host exit code == bare-metal d2/r10 */
  return (int)((h % 120u) + 7u);
}
