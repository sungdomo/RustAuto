#include <stddef.h>
#include <stdint.h>
#include <string.h>

/* Use volatile function pointers so the compiler cannot constant-fold or
 * replace calls with inline builtins even when compiled without -fno-builtin. */
static void *(*volatile fn_memcpy)(void *, const void *, size_t) = memcpy;
static void *(*volatile fn_memmove)(void *, const void *, size_t) = memmove;
static void *(*volatile fn_memset)(void *, int, size_t) = memset;
static int (*volatile fn_memcmp)(const void *, const void *, size_t) = memcmp;
static void *(*volatile fn_memchr)(const void *, int, size_t) = memchr;
static size_t (*volatile fn_strlen)(const char *) = strlen;

enum {
  GUARD = 16,
  MAX_N = 280,
  BUF_SZ = MAX_N + 2 * GUARD + 16
};

static uint8_t g_buf_a[BUF_SZ];
static uint8_t g_buf_b[BUF_SZ];
static uint8_t g_ref[BUF_SZ];

static void fill_pattern(uint8_t *p, size_t n, uint8_t seed) {
  for (size_t i = 0; i < n; ++i)
    p[i] = (uint8_t)((seed + i * 37u) & 0xffu);
}

static int check_bytes(const uint8_t *got, const uint8_t *exp, size_t n) {
  for (size_t i = 0; i < n; ++i) {
    if (got[i] != exp[i])
      return 0;
  }
  return 1;
}

static int test_memcpy(void) {
  static const size_t sizes[] = {
      0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 15, 16, 17, 23, 31, 32, 33, 257};
  const size_t nsizes = sizeof(sizes) / sizeof(sizes[0]);

  for (size_t doff = 0; doff < 4; ++doff) {
    for (size_t soff = 0; soff < 4; ++soff) {
      for (size_t si = 0; si < nsizes; ++si) {
        size_t n = sizes[si];
        fill_pattern(g_buf_a, BUF_SZ, 0xa5u);
        fill_pattern(g_buf_b, BUF_SZ, 0x3cu);
        /* Include high-bit and zero bytes explicitly. */
        for (size_t i = 0; i < n; ++i)
          g_buf_b[GUARD + soff + i] = (uint8_t)((0x80u + i * 29u) & 0xffu);
        if (n > 2)
          g_buf_b[GUARD + soff + 1] = 0x00u;

        for (size_t i = 0; i < BUF_SZ; ++i)
          g_ref[i] = g_buf_a[i];
        for (size_t i = 0; i < n; ++i)
          g_ref[GUARD + doff + i] = g_buf_b[GUARD + soff + i];

        void *ret = fn_memcpy(g_buf_a + GUARD + doff, g_buf_b + GUARD + soff, n);
        if (ret != g_buf_a + GUARD + doff)
          return 10;
        if (!check_bytes(g_buf_a, g_ref, BUF_SZ))
          return 11;
      }
    }
  }
  return 0;
}

static int test_memmove(void) {
  static const size_t sizes[] = {
      0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 12, 15, 16, 17, 31, 32, 35, 257};
  const size_t nsizes = sizeof(sizes) / sizeof(sizes[0]);

  /* 1. Non-overlapping in both directions (d < s and d >= s + n) */
  for (size_t doff = 0; doff < 4; ++doff) {
    for (size_t soff = 0; soff < 4; ++soff) {
      for (size_t si = 0; si < nsizes; ++si) {
        size_t n = sizes[si];
        /* Forward non-overlapping: dst at start, src after dst + n */
        size_t base_d = GUARD + doff;
        size_t base_s = GUARD + 300 + soff;
        if (base_s + n + GUARD <= BUF_SZ) {
          fill_pattern(g_buf_a, BUF_SZ, 0x11u);
          for (size_t i = 0; i < BUF_SZ; ++i)
            g_ref[i] = g_buf_a[i];
          for (size_t i = 0; i < n; ++i)
            g_ref[base_d + i] = g_buf_a[base_s + i];
          void *ret = fn_memmove(g_buf_a + base_d, g_buf_a + base_s, n);
          if (ret != g_buf_a + base_d || !check_bytes(g_buf_a, g_ref, BUF_SZ))
            return 20;
        }
        /* Backward non-overlapping: dst >= src + n */
        size_t s2 = GUARD + soff;
        size_t d2 = s2 + n + doff;
        if (d2 + n + GUARD <= BUF_SZ) {
          fill_pattern(g_buf_a, BUF_SZ, 0x22u);
          for (size_t i = 0; i < BUF_SZ; ++i)
            g_ref[i] = g_buf_a[i];
          for (size_t i = 0; i < n; ++i)
            g_ref[d2 + i] = g_buf_a[s2 + i];
          void *ret = fn_memmove(g_buf_a + d2, g_buf_a + s2, n);
          if (ret != g_buf_a + d2 || !check_bytes(g_buf_a, g_ref, BUF_SZ))
            return 21;
        }
      }
    }
  }

  /* 2. Same pointer (d == s) */
  for (size_t off = 0; off < 4; ++off) {
    for (size_t si = 0; si < nsizes; ++si) {
      size_t n = sizes[si];
      fill_pattern(g_buf_a, BUF_SZ, 0x33u);
      for (size_t i = 0; i < BUF_SZ; ++i)
        g_ref[i] = g_buf_a[i];
      void *ret = fn_memmove(g_buf_a + GUARD + off, g_buf_a + GUARD + off, n);
      if (ret != g_buf_a + GUARD + off || !check_bytes(g_buf_a, g_ref, BUF_SZ))
        return 22;
    }
  }

  /* 3. Overlapping forward (d < s < d + n) and backward (s < d < s + n) */
  static const size_t shifts[] = {1, 2, 3, 4, 5, 7, 8, 12, 15};
  const size_t nshifts = sizeof(shifts) / sizeof(shifts[0]);
  for (size_t off = 0; off < 4; ++off) {
    for (size_t sh = 0; sh < nshifts; ++sh) {
      size_t delta = shifts[sh];
      for (size_t n = 0; n <= 40; ++n) {
        /* Forward overlap: dst = base, src = base + delta */
        fill_pattern(g_buf_a, BUF_SZ, 0x44u);
        for (size_t i = 0; i < BUF_SZ; ++i)
          g_ref[i] = g_buf_a[i];
        for (size_t i = 0; i < n; ++i)
          g_ref[GUARD + off + i] = g_buf_a[GUARD + off + delta + i];
        void *ret =
            fn_memmove(g_buf_a + GUARD + off, g_buf_a + GUARD + off + delta, n);
        if (ret != g_buf_a + GUARD + off || !check_bytes(g_buf_a, g_ref, BUF_SZ))
          return 23;

        /* Backward overlap: src = base, dst = base + delta */
        fill_pattern(g_buf_a, BUF_SZ, 0x55u);
        for (size_t i = 0; i < BUF_SZ; ++i)
          g_ref[i] = g_buf_a[i];
        for (size_t i = 0; i < n; ++i)
          g_ref[GUARD + off + delta + i] = g_buf_a[GUARD + off + i];
        ret =
            fn_memmove(g_buf_a + GUARD + off + delta, g_buf_a + GUARD + off, n);
        if (ret != g_buf_a + GUARD + off + delta ||
            !check_bytes(g_buf_a, g_ref, BUF_SZ))
          return 24;
      }
    }
  }

  return 0;
}

static int test_memset(void) {
  static const size_t sizes[] = {
      0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 15, 16, 17, 31, 32, 33, 257};
  static const int vals[] = {0x00, 0x01, 0x5a, 0x7f, 0x80, 0xfe, 0xff, -1, 0x1234};
  const size_t nsizes = sizeof(sizes) / sizeof(sizes[0]);
  const size_t nvals = sizeof(vals) / sizeof(vals[0]);

  for (size_t off = 0; off < 4; ++off) {
    for (size_t vi = 0; vi < nvals; ++vi) {
      int v = vals[vi];
      uint8_t bv = (uint8_t)v;
      for (size_t si = 0; si < nsizes; ++si) {
        size_t n = sizes[si];
        fill_pattern(g_buf_a, BUF_SZ, 0x77u);
        for (size_t i = 0; i < BUF_SZ; ++i)
          g_ref[i] = g_buf_a[i];
        for (size_t i = 0; i < n; ++i)
          g_ref[GUARD + off + i] = bv;

        void *ret = fn_memset(g_buf_a + GUARD + off, v, n);
        if (ret != g_buf_a + GUARD + off)
          return 30;
        if (!check_bytes(g_buf_a, g_ref, BUF_SZ))
          return 31;
      }
    }
  }
  return 0;
}

static int test_memcmp(void) {
  static const size_t sizes[] = {0, 1, 2, 3, 4, 5, 7, 8, 9, 15, 16, 17, 33, 257};
  const size_t nsizes = sizeof(sizes) / sizeof(sizes[0]);

  for (size_t aoff = 0; aoff < 4; ++aoff) {
    for (size_t boff = 0; boff < 4; ++boff) {
      /* Equal buffers, with difference strictly past n */
      for (size_t si = 0; si < nsizes; ++si) {
        size_t n = sizes[si];
        fill_pattern(g_buf_a, BUF_SZ, 0x88u);
        fill_pattern(g_buf_b, BUF_SZ, 0x99u);
        for (size_t i = 0; i < n; ++i) {
          uint8_t b = (uint8_t)((0x80u + i * 13u) & 0xffu);
          g_buf_a[GUARD + aoff + i] = b;
          g_buf_b[GUARD + boff + i] = b;
        }
        g_buf_a[GUARD + aoff + n] = 0x00u;
        g_buf_b[GUARD + boff + n] = 0xffu;
        if (fn_memcmp(g_buf_a + GUARD + aoff, g_buf_b + GUARD + boff, n) != 0)
          return 40;
      }

      /* Mismatch at every byte position, including high-bit unsigned ordering */
      for (size_t n = 1; n <= 20; ++n) {
        for (size_t pos = 0; pos < n; ++pos) {
          for (size_t i = 0; i < n; ++i) {
            g_buf_a[GUARD + aoff + i] = 0x55u;
            g_buf_b[GUARD + boff + i] = 0x55u;
          }
          /* 0x7f < 0x80 as unsigned char */
          g_buf_a[GUARD + aoff + pos] = 0x7fu;
          g_buf_b[GUARD + boff + pos] = 0x80u;
          if (fn_memcmp(g_buf_a + GUARD + aoff, g_buf_b + GUARD + boff, n) >= 0)
            return 41;

          /* 0x80 > 0x7f as unsigned char */
          g_buf_a[GUARD + aoff + pos] = 0x80u;
          g_buf_b[GUARD + boff + pos] = 0x7fu;
          if (fn_memcmp(g_buf_a + GUARD + aoff, g_buf_b + GUARD + boff, n) <= 0)
            return 42;

          /* 0x00 < 0xff */
          g_buf_a[GUARD + aoff + pos] = 0x00u;
          g_buf_b[GUARD + boff + pos] = 0xffu;
          if (fn_memcmp(g_buf_a + GUARD + aoff, g_buf_b + GUARD + boff, n) >= 0)
            return 43;

          /* 0xff > 0x00 */
          g_buf_a[GUARD + aoff + pos] = 0xffu;
          g_buf_b[GUARD + boff + pos] = 0x00u;
          if (fn_memcmp(g_buf_a + GUARD + aoff, g_buf_b + GUARD + boff, n) <= 0)
            return 44;
        }
      }
    }
  }
  return 0;
}

static int test_memchr(void) {
  static const int targets[] = {0x00, 0x01, 0x7f, 0x80, 0xfe, 0xff, 0x100, -1};
  const size_t ntargets = sizeof(targets) / sizeof(targets[0]);

  for (size_t off = 0; off < 4; ++off) {
    uint8_t *base = g_buf_a + GUARD + off;
    for (size_t ti = 0; ti < ntargets; ++ti) {
      int tc = targets[ti];
      uint8_t tb = (uint8_t)tc;
      uint8_t fill = (uint8_t)(tb ^ 0x01u);

      /* Zero length must return NULL even if base[0] == target */
      base[0] = tb;
      if (fn_memchr(base, tc, 0) != NULL)
        return 50;

      for (size_t n = 1; n <= 24; ++n) {
        /* Absent in [0, n), present right at n -> must return NULL */
        for (size_t i = 0; i < n; ++i)
          base[i] = fill;
        base[n] = tb;
        if (fn_memchr(base, tc, n) != NULL)
          return 51;

        /* Present at each position pos (with duplicate later) -> must return base + pos */
        for (size_t pos = 0; pos < n; ++pos) {
          for (size_t i = 0; i < n; ++i)
            base[i] = fill;
          base[pos] = tb;
          if (pos + 2 < n)
            base[pos + 2] = tb;
          void *found = fn_memchr(base, tc, n);
          if (found != base + pos)
            return 52;
        }
      }
    }

    /* SWAR borrow edge cases: high-bit and adjacent values */
    for (size_t i = 0; i < 32; ++i)
      base[i] = (uint8_t)(0x80u + (i & 0x7fu));
    if (fn_memchr(base, 0x00, 32) != NULL)
      return 53;
    if (fn_memchr(base, 0x01, 32) != NULL)
      return 54;
    base[29] = 0x00u;
    base[30] = 0x01u;
    if (fn_memchr(base, 0x00, 32) != base + 29)
      return 55;
    if (fn_memchr(base, 0x01, 32) != base + 30)
      return 56;
  }
  return 0;
}

static int test_strlen(void) {
  static const size_t lengths[] = {
      0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 15, 16, 17, 31, 32, 33, 257};
  const size_t nlengths = sizeof(lengths) / sizeof(lengths[0]);

  for (size_t off = 0; off < 4; ++off) {
    char *s = (char *)(g_buf_a + GUARD + off);

    for (size_t li = 0; li < nlengths; ++li) {
      size_t len = lengths[li];
      /* Fill buffer with non-zero bytes including high-bit bytes (0x80..0xff)
       * and 0x01/0x02/0x7f to stress SWAR zero detection. */
      for (size_t i = 0; i < len; ++i) {
        uint8_t v = (uint8_t)(0x80u + (i % 127u));
        if ((i & 3u) == 0u)
          v = 0x01u;
        else if ((i & 3u) == 1u)
          v = 0x80u;
        else if ((i & 3u) == 2u)
          v = 0x7fu;
        else
          v = 0xffu;
        s[i] = (char)v;
      }
      s[len] = '\0';
      /* Put non-zero sentinel bytes after the NUL terminator. */
      s[len + 1] = (char)0x01;
      s[len + 2] = (char)0x80;
      s[len + 3] = (char)0xff;

      if (fn_strlen(s) != len)
        return 60;
    }

    /* NUL placement near buffer end across all 4 word lanes */
    for (size_t tail = 0; tail < 4; ++tail) {
      size_t pos = BUF_SZ - GUARD - 8 - tail;
      for (size_t i = 0; i < pos; ++i)
        s[i] = (char)((i & 1u) ? 0xfeu : 0x01u);
      s[pos] = '\0';
      if (fn_strlen(s) != pos)
        return 61;
    }
  }
  return 0;
}

int main(void) {
  int rc = 0;
  if ((rc = test_memcpy()) != 0)
    return rc;
  if ((rc = test_memmove()) != 0)
    return rc;
  if ((rc = test_memset()) != 0)
    return rc;
  if ((rc = test_memcmp()) != 0)
    return rc;
  if ((rc = test_memchr()) != 0)
    return rc;
  if ((rc = test_strlen()) != 0)
    return rc;
  return 0;
}
