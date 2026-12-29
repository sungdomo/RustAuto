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

static int cmp_i32_unaligned(const void *a, const void *b) {
  int32_t x = 0;
  int32_t y = 0;
  memcpy(&x, a, sizeof(x));
  memcpy(&y, b, sizeof(y));
  return (x > y) - (x < y);
}

static int cmp_pack5(const void *a, const void *b) {
  return memcmp(a, b, 5u);
}

typedef struct {
  int32_t key;
  uint32_t payload[15];
} Record64;

_Static_assert(sizeof(Record64) == 64u, "Record64 must be 64 bytes");

static int cmp_rec64(const void *a, const void *b) {
  int32_t x = ((const Record64 *)a)->key;
  int32_t y = ((const Record64 *)b)->key;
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

  /* Empty and single-element qsort */
  int32_t single[1] = {77};
  qsort(single, 0u, sizeof(int32_t), cmp_i32);
  qsort(single, 1u, sizeof(int32_t), cmp_i32);
  if (single[0] != 77)
    return 4;
  h = (h * 31u) ^ (uint32_t)single[0];

  /* Duplicates and all-equal qsort */
  int32_t dup[8] = {5, 1, 5, 3, 1, 5, 3, 1};
  qsort(dup, 8u, sizeof(int32_t), cmp_i32);
  for (size_t i = 0; i < 8u; ++i) {
    if (i > 0u && dup[i - 1u] > dup[i])
      return 5;
    h = (h * 31u) ^ (uint32_t)(dup[i] + 10);
  }
  int32_t eq[5] = {7, 7, 7, 7, 7};
  qsort(eq, 5u, sizeof(int32_t), cmp_i32);
  for (size_t i = 0; i < 5u; ++i) {
    if (eq[i] != 7)
      return 6;
    h = (h * 31u) ^ (uint32_t)eq[i];
  }

  /* Reverse-sorted qsort */
  int32_t rev[12];
  for (size_t i = 0; i < 12u; ++i)
    rev[i] = (int32_t)(12u - i);
  qsort(rev, 12u, sizeof(int32_t), cmp_i32);
  for (size_t i = 0; i < 12u; ++i) {
    if (rev[i] != (int32_t)(i + 1u))
      return 7;
    h = (h * 31u) ^ (uint32_t)rev[i];
  }

  /* Unaligned pointer (offset +1) and non-word-multiple (5-byte) qsort */
  uint8_t raw[1u + 6u * sizeof(int32_t)];
  const int32_t uvals[6] = {19, -4, 33, 0, -20, 7};
  for (size_t i = 0; i < 6u; ++i)
    memcpy(raw + 1u + i * sizeof(int32_t), &uvals[i], sizeof(int32_t));
  qsort(raw + 1u, 6u, sizeof(int32_t), cmp_i32_unaligned);
  int32_t prev_u = 0;
  for (size_t i = 0; i < 6u; ++i) {
    int32_t cur_u = 0;
    memcpy(&cur_u, raw + 1u + i * sizeof(int32_t), sizeof(int32_t));
    if (i > 0u && prev_u > cur_u)
      return 8;
    prev_u = cur_u;
    h = (h * 31u) ^ (uint32_t)(cur_u + 100);
  }
  uint8_t pack5[6][5] = {
      {5, 1, 2, 3, 4}, {1, 9, 8, 7, 6}, {4, 2, 3, 4, 5},
      {2, 6, 5, 4, 3}, {6, 0, 1, 2, 3}, {3, 4, 5, 6, 7},
  };
  qsort(pack5, 6u, 5u, cmp_pack5);
  for (size_t i = 0; i < 6u; ++i) {
    if (pack5[i][0] != (uint8_t)(i + 1u))
      return 9;
    h = hash_bytes(h, pack5[i], 5u);
  }

  /* 64-byte struct array qsort */
  Record64 recs[12];
  const int32_t rec_keys[12] = {9, -3, 42, 0, 17, -11, 5, 88, 1, 23, -1, 14};
  for (size_t i = 0; i < 12u; ++i) {
    recs[i].key = rec_keys[i];
    for (size_t j = 0; j < 15u; ++j)
      recs[i].payload[j] = (uint32_t)(rec_keys[i] * 17 + (int32_t)j);
  }
  qsort(recs, 12u, sizeof(Record64), cmp_rec64);
  for (size_t i = 0; i < 12u; ++i) {
    if (i > 0u && recs[i - 1u].key > recs[i].key)
      return 10;
    for (size_t j = 0; j < 15u; ++j) {
      if (recs[i].payload[j] != (uint32_t)(recs[i].key * 17 + (int32_t)j))
        return 11;
    }
    h = (h * 31u) ^ (uint32_t)(recs[i].key + 100);
  }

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
