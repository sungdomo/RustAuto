#include <assert.h>
#include <stdint.h>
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

extern void ra_qsort(void *base, size_t nmemb, size_t size,
                     int (*compar)(const void *, const void *));

static uint64_t g_cmps = 0;

static int cmp_i32(const void *a, const void *b) {
  ++g_cmps;
  int32_t x = *(const int32_t *)a;
  int32_t y = *(const int32_t *)b;
  return (x > y) - (x < y);
}

static int cmp_i32_unaligned(const void *a, const void *b) {
  ++g_cmps;
  int32_t x = 0;
  int32_t y = 0;
  memcpy(&x, a, sizeof(x));
  memcpy(&y, b, sizeof(y));
  return (x > y) - (x < y);
}

static int cmp_first_byte(const void *a, const void *b) {
  ++g_cmps;
  uint8_t x = *(const uint8_t *)a;
  uint8_t y = *(const uint8_t *)b;
  return (x > y) - (x < y);
}

typedef struct {
  int32_t key;
  uint32_t payload[15];
} Record64;

_Static_assert(sizeof(Record64) == 64u, "Record64 must be 64 bytes");

static int cmp_rec64(const void *a, const void *b) {
  ++g_cmps;
  int32_t x = ((const Record64 *)a)->key;
  int32_t y = ((const Record64 *)b)->key;
  return (x > y) - (x < y);
}

static uint32_t xorshift32(uint32_t *s) {
  uint32_t x = *s;
  x ^= x << 13;
  x ^= x >> 17;
  x ^= x << 5;
  *s = x;
  return x;
}

int main(void) {
  /* 1. Degenerate inputs: NULL base, nmemb < 2, size == 0 */
  g_cmps = 0;
  ra_qsort(NULL, 10u, sizeof(int32_t), cmp_i32);
  assert(g_cmps == 0);

  int32_t one = 99;
  ra_qsort(&one, 0u, sizeof(int32_t), cmp_i32);
  ra_qsort(&one, 1u, sizeof(int32_t), cmp_i32);
  ra_qsort(&one, 4u, 0u, cmp_i32);
  assert(one == 99 && g_cmps == 0);

  /* 2. Small, odd, even, duplicate, all-equal, sorted, reverse-sorted */
  static const size_t lengths[] = {2, 3, 4, 5, 7, 8, 15, 16, 31, 64, 129};
  for (size_t li = 0; li < sizeof(lengths) / sizeof(lengths[0]); ++li) {
    size_t n = lengths[li];
    int32_t buf[129];

    /* Reverse-sorted */
    for (size_t i = 0; i < n; ++i)
      buf[i] = (int32_t)(n - i);
    ra_qsort(buf, n, sizeof(int32_t), cmp_i32);
    for (size_t i = 0; i < n; ++i)
      assert(buf[i] == (int32_t)(i + 1u));

    /* All-equal */
    for (size_t i = 0; i < n; ++i)
      buf[i] = 42;
    ra_qsort(buf, n, sizeof(int32_t), cmp_i32);
    for (size_t i = 0; i < n; ++i)
      assert(buf[i] == 42);

    /* Duplicates + pseudo-random */
    uint32_t seed = 0x13579BDFu + (uint32_t)n;
    for (size_t i = 0; i < n; ++i)
      buf[i] = (int32_t)(xorshift32(&seed) % 9u) - 4;
    ra_qsort(buf, n, sizeof(int32_t), cmp_i32);
    for (size_t i = 1; i < n; ++i)
      assert(buf[i - 1u] <= buf[i]);
  }

  /* 3. Unaligned base pointers (offsets 1, 2, 3) with 4-byte elements */
  for (size_t off = 1u; off <= 3u; ++off) {
    uint8_t raw[3u + 16u * sizeof(int32_t)];
    memset(raw, 0xA5, sizeof(raw));
    for (size_t i = 0; i < 16u; ++i) {
      int32_t v = (int32_t)(16u - i) * 3 - 20;
      memcpy(raw + off + i * sizeof(int32_t), &v, sizeof(v));
    }
    ra_qsort(raw + off, 16u, sizeof(int32_t), cmp_i32_unaligned);
    int32_t prev = 0;
    for (size_t i = 0; i < 16u; ++i) {
      int32_t cur = 0;
      memcpy(&cur, raw + off + i * sizeof(int32_t), sizeof(cur));
      if (i > 0u)
        assert(prev <= cur);
      prev = cur;
    }
    /* Guard bytes untouched */
    for (size_t i = 0; i < off; ++i)
      assert(raw[i] == 0xA5u);
  }

  /* 4. Non-word-multiple element sizes (1, 2, 3, 5, 7, 13, 63, 65) */
  static const size_t elem_sizes[] = {1, 2, 3, 5, 7, 13, 63, 65};
  for (size_t si = 0; si < sizeof(elem_sizes) / sizeof(elem_sizes[0]); ++si) {
    size_t esz = elem_sizes[si];
    uint8_t buf[17u * 65u];
    for (size_t i = 0; i < 17u; ++i) {
      uint8_t key = (uint8_t)((17u - i) * 11u);
      buf[i * esz] = key;
      for (size_t j = 1u; j < esz; ++j)
        buf[i * esz + j] = (uint8_t)(key ^ (uint8_t)j);
    }
    ra_qsort(buf, 17u, esz, cmp_first_byte);
    for (size_t i = 0; i < 17u; ++i) {
      uint8_t key = buf[i * esz];
      if (i > 0u)
        assert(buf[(i - 1u) * esz] <= key);
      for (size_t j = 1u; j < esz; ++j)
        assert(buf[i * esz + j] == (uint8_t)(key ^ (uint8_t)j));
    }
  }

  /* 5. 64-byte aligned struct array + Floyd comparison count sanity bound */
  static Record64 recs[1024];
  uint32_t seed = 0xCAFEBABEu;
  for (size_t i = 0; i < 1024u; ++i) {
    int32_t k = (int32_t)xorshift32(&seed);
    recs[i].key = k;
    for (size_t j = 0; j < 15u; ++j)
      recs[i].payload[j] = (uint32_t)k ^ (uint32_t)(j * 31u + 7u);
  }
  g_cmps = 0;
  ra_qsort(recs, 1024u, sizeof(Record64), cmp_rec64);
  for (size_t i = 0; i < 1024u; ++i) {
    if (i > 0u)
      assert(recs[i - 1u].key <= recs[i].key);
    for (size_t j = 0; j < 15u; ++j)
      assert(recs[i].payload[j] == ((uint32_t)recs[i].key ^ (uint32_t)(j * 31u + 7u)));
  }
  /* Floyd bottom-up heapsort uses ~n log2 n (~10240) cmps vs ~2 n log2 n (~20480) */
  assert(g_cmps < 14000u);

  printf("stdlib_qsort_test: PASS (1024 Rec64 cmps=%llu)\n",
         (unsigned long long)g_cmps);
  return 0;
}
