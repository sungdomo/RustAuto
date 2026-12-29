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
static size_t (*volatile fn_strnlen)(const char *, size_t) = strnlen;
static int (*volatile fn_strcmp)(const char *, const char *) = strcmp;
static int (*volatile fn_strncmp)(const char *, const char *, size_t) = strncmp;
static char *(*volatile fn_strcpy)(char *, const char *) = strcpy;
static char *(*volatile fn_strncpy)(char *, const char *, size_t) = strncpy;
static char *(*volatile fn_strcat)(char *, const char *) = strcat;
static char *(*volatile fn_strncat)(char *, const char *, size_t) = strncat;
static char *(*volatile fn_strchr)(const char *, int) = strchr;
static char *(*volatile fn_strrchr)(const char *, int) = strrchr;
static char *(*volatile fn_strstr)(const char *, const char *) = strstr;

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

static int test_strnlen(void) {
  static const size_t lengths[] = {0, 1, 2, 3, 4, 5, 7, 8, 9, 15, 16, 17, 33, 129};
  const size_t nlengths = sizeof(lengths) / sizeof(lengths[0]);

  for (size_t off = 0; off < 4; ++off) {
    char *s = (char *)(g_buf_a + GUARD + off);
    for (size_t li = 0; li < nlengths; ++li) {
      size_t len = lengths[li];
      for (size_t i = 0; i < len; ++i)
        s[i] = (char)((i & 1u) ? 0x80u + (i % 127u) : 0x01u + (i % 126u));
      s[len] = '\0';
      s[len + 1] = (char)0x7f;

      if (fn_strnlen(s, 0) != 0)
        return 70;
      if (fn_strnlen(s, len) != len)
        return 71;
      if (fn_strnlen(s, len + 1) != len)
        return 72;
      if (fn_strnlen(s, len + 16) != len)
        return 73;
      if (len > 0 && fn_strnlen(s, len - 1) != len - 1)
        return 74;
      if (len > 5 && fn_strnlen(s, 5) != 5)
        return 75;
    }
  }
  return 0;
}

static int test_strcmp_strncmp(void) {
  static const size_t lengths[] = {0, 1, 2, 3, 4, 5, 7, 8, 9, 15, 16, 17, 33};
  const size_t nlengths = sizeof(lengths) / sizeof(lengths[0]);

  for (size_t aoff = 0; aoff < 4; ++aoff) {
    for (size_t boff = 0; boff < 4; ++boff) {
      char *sa = (char *)(g_buf_a + GUARD + aoff);
      char *sb = (char *)(g_buf_b + GUARD + boff);

      for (size_t li = 0; li < nlengths; ++li) {
        size_t len = lengths[li];
        for (size_t i = 0; i < len; ++i) {
          uint8_t v = (uint8_t)((i & 1u) ? (0x80u + (i % 127u)) : (0x01u + (i % 126u)));
          sa[i] = (char)v;
          sb[i] = (char)v;
        }
        sa[len] = '\0';
        sb[len] = '\0';
        /* Differing sentinel bytes strictly after NUL must be ignored. */
        sa[len + 1] = (char)0x01;
        sb[len + 1] = (char)0xff;

        if (fn_strcmp(sa, sb) != 0)
          return 80;
        if (fn_strncmp(sa, sb, 0) != 0)
          return 81;
        if (fn_strncmp(sa, sb, len) != 0)
          return 82;
        if (fn_strncmp(sa, sb, len + 8) != 0)
          return 83;
      }

      /* Mismatch at every position including high-bit unsigned ordering and NUL vs non-NUL */
      for (size_t len = 1; len <= 17; ++len) {
        for (size_t pos = 0; pos < len; ++pos) {
          for (size_t i = 0; i < len; ++i) {
            sa[i] = 'm';
            sb[i] = 'm';
          }
          sa[len] = '\0';
          sb[len] = '\0';

          sa[pos] = (char)0x7f;
          sb[pos] = (char)0x80;
          if (fn_strcmp(sa, sb) >= 0)
            return 84;
          if (fn_strncmp(sa, sb, pos) != 0)
            return 85;
          if (fn_strncmp(sa, sb, pos + 1) >= 0)
            return 86;
          if (fn_strncmp(sa, sb, len + 4) >= 0)
            return 87;

          sa[pos] = (char)0x80;
          sb[pos] = (char)0x7f;
          if (fn_strcmp(sa, sb) <= 0)
            return 88;
          if (fn_strncmp(sa, sb, pos + 1) <= 0)
            return 89;

          /* Prefix vs longer string (NUL < non-NUL) */
          sa[pos] = '\0';
          sb[pos] = (char)0x01;
          if (fn_strcmp(sa, sb) >= 0)
            return 90;
          if (fn_strncmp(sa, sb, pos) != 0)
            return 91;
          if (fn_strncmp(sa, sb, pos + 1) >= 0)
            return 92;
          if (fn_strcmp(sb, sa) <= 0)
            return 93;
        }
      }
    }
  }
  return 0;
}

static int test_strcpy_strncpy(void) {
  static const size_t lengths[] = {0, 1, 2, 3, 4, 5, 7, 8, 9, 15, 16, 17, 33, 129};
  const size_t nlengths = sizeof(lengths) / sizeof(lengths[0]);

  for (size_t doff = 0; doff < 4; ++doff) {
    for (size_t soff = 0; soff < 4; ++soff) {
      for (size_t li = 0; li < nlengths; ++li) {
        size_t len = lengths[li];
        fill_pattern(g_buf_a, BUF_SZ, 0xa5u);
        fill_pattern(g_buf_b, BUF_SZ, 0x3cu);
        char *dst = (char *)(g_buf_a + GUARD + doff);
        char *src = (char *)(g_buf_b + GUARD + soff);

        for (size_t i = 0; i < len; ++i)
          src[i] = (char)((i & 1u) ? (0x80u + (i % 127u)) : (0x01u + (i % 126u)));
        src[len] = '\0';

        for (size_t i = 0; i < BUF_SZ; ++i)
          g_ref[i] = g_buf_a[i];
        for (size_t i = 0; i <= len; ++i)
          g_ref[GUARD + doff + i] = (uint8_t)src[i];

        if (fn_strcpy(dst, src) != dst)
          return 100;
        if (!check_bytes(g_buf_a, g_ref, BUF_SZ))
          return 101;

        /* strncpy: n == 0, n < len, n == len, n > len (zero-padded tail) */
        size_t ncases[4] = {0, len > 0 ? len - 1 : 0, len, len + 11};
        for (size_t ci = 0; ci < 4; ++ci) {
          size_t n = ncases[ci];
          fill_pattern(g_buf_a, BUF_SZ, 0x5au);
          for (size_t i = 0; i < BUF_SZ; ++i)
            g_ref[i] = g_buf_a[i];
          size_t copy_n = len < n ? len : n;
          for (size_t i = 0; i < copy_n; ++i)
            g_ref[GUARD + doff + i] = (uint8_t)src[i];
          for (size_t i = copy_n; i < n; ++i)
            g_ref[GUARD + doff + i] = 0x00u;

          if (fn_strncpy(dst, src, n) != dst)
            return 102;
          if (!check_bytes(g_buf_a, g_ref, BUF_SZ))
            return 103;
        }
      }
    }
  }
  return 0;
}

static int test_strcat_strncat(void) {
  static const size_t dst_lens[] = {0, 1, 3, 4, 7, 16};
  static const size_t src_lens[] = {0, 1, 2, 3, 4, 5, 9, 17};
  const size_t ndst = sizeof(dst_lens) / sizeof(dst_lens[0]);
  const size_t nsrc = sizeof(src_lens) / sizeof(src_lens[0]);

  for (size_t doff = 0; doff < 4; ++doff) {
    for (size_t soff = 0; soff < 4; ++soff) {
      for (size_t di = 0; di < ndst; ++di) {
        for (size_t si = 0; si < nsrc; ++si) {
          size_t dlen = dst_lens[di];
          size_t slen = src_lens[si];
          fill_pattern(g_buf_a, BUF_SZ, 0xc3u);
          fill_pattern(g_buf_b, BUF_SZ, 0x69u);
          char *dst = (char *)(g_buf_a + GUARD + doff);
          char *src = (char *)(g_buf_b + GUARD + soff);

          for (size_t i = 0; i < dlen; ++i)
            dst[i] = (char)('A' + (i % 26u));
          dst[dlen] = '\0';
          for (size_t i = 0; i < slen; ++i)
            src[i] = (char)(0x80u + (i % 64u));
          src[slen] = '\0';

          for (size_t i = 0; i < BUF_SZ; ++i)
            g_ref[i] = g_buf_a[i];
          for (size_t i = 0; i <= slen; ++i)
            g_ref[GUARD + doff + dlen + i] = (uint8_t)src[i];

          if (fn_strcat(dst, src) != dst)
            return 110;
          if (!check_bytes(g_buf_a, g_ref, BUF_SZ))
            return 111;

          /* strncat with n == 0, n < slen, n == slen, n > slen */
          size_t ncases[4] = {0, slen > 0 ? slen - 1 : 0, slen, slen + 7};
          for (size_t ci = 0; ci < 4; ++ci) {
            size_t n = ncases[ci];
            fill_pattern(g_buf_a, BUF_SZ, 0x3cu);
            for (size_t i = 0; i < dlen; ++i)
              dst[i] = (char)('a' + (i % 26u));
            dst[dlen] = '\0';

            for (size_t i = 0; i < BUF_SZ; ++i)
              g_ref[i] = g_buf_a[i];
            size_t app = slen < n ? slen : n;
            for (size_t i = 0; i < app; ++i)
              g_ref[GUARD + doff + dlen + i] = (uint8_t)src[i];
            g_ref[GUARD + doff + dlen + app] = 0x00u;

            if (fn_strncat(dst, src, n) != dst)
              return 112;
            if (!check_bytes(g_buf_a, g_ref, BUF_SZ))
              return 113;
          }
        }
      }
    }
  }
  return 0;
}

static int test_strchr_strrchr(void) {
  static const int targets[] = {0x00, 0x01, 0x41, 0x7f, 0x80, 0xfe, 0xff, 0x100, -1};
  const size_t ntargets = sizeof(targets) / sizeof(targets[0]);

  for (size_t off = 0; off < 4; ++off) {
    char *s = (char *)(g_buf_a + GUARD + off);
    for (size_t ti = 0; ti < ntargets; ++ti) {
      int tc = targets[ti];
      uint8_t tb = (uint8_t)tc;
      uint8_t fill = (tb == 0x55u) ? 0x56u : 0x55u;

      for (size_t len = 0; len <= 24; ++len) {
        for (size_t i = 0; i < len; ++i)
          s[i] = (char)fill;
        s[len] = '\0';
        /* Target byte right after NUL must NOT be matched when tb != 0. */
        s[len + 1] = (char)tb;
        s[len + 2] = (char)tb;

        if (tb == 0u) {
          if (fn_strchr(s, tc) != s + len)
            return 120;
          if (fn_strrchr(s, tc) != s + len)
            return 121;
        } else {
          if (fn_strchr(s, tc) != NULL)
            return 122;
          if (fn_strrchr(s, tc) != NULL)
            return 123;

          for (size_t pos = 0; pos < len; ++pos) {
            for (size_t i = 0; i < len; ++i)
              s[i] = (char)fill;
            s[pos] = (char)tb;
            s[len] = '\0';
            if (fn_strchr(s, tc) != s + pos)
              return 124;
            if (fn_strrchr(s, tc) != s + pos)
              return 125;

            /* Multiple occurrences: strchr returns first, strrchr returns last. */
            if (pos + 1 < len) {
              s[len - 1] = (char)tb;
              if (fn_strchr(s, tc) != s + pos)
                return 126;
              if (fn_strrchr(s, tc) != s + len - 1)
                return 127;
            }
          }
        }
      }
    }
  }
  return 0;
}

static int test_strstr(void) {
  for (size_t hoff = 0; hoff < 4; ++hoff) {
    char *h = (char *)(g_buf_a + GUARD + hoff);
    char *n = (char *)(g_buf_b + GUARD + (hoff ^ 1u));

    /* Empty needle returns haystack */
    h[0] = 'a';
    h[1] = '\0';
    n[0] = '\0';
    if (fn_strstr(h, n) != h)
      return 130;
    h[0] = '\0';
    if (fn_strstr(h, n) != h)
      return 131;

    /* Single-character needle */
    for (size_t i = 0; i < 20; ++i)
      h[i] = (char)('a' + (i % 10u));
    h[20] = '\0';
    n[0] = 'j';
    n[1] = '\0';
    if (fn_strstr(h, n) != h + 9)
      return 132;
    n[0] = 'z';
    if (fn_strstr(h, n) != NULL)
      return 133;

    /* Needle longer than haystack */
    h[0] = 'a';
    h[1] = 'b';
    h[2] = '\0';
    n[0] = 'a';
    n[1] = 'b';
    n[2] = 'c';
    n[3] = '\0';
    if (fn_strstr(h, n) != NULL)
      return 134;

    /* High-bit bytes in haystack and needle */
    for (size_t i = 0; i < 32; ++i)
      h[i] = (char)(0x80u + (i % 16u));
    h[32] = '\0';
    n[0] = (char)0x8au;
    n[1] = (char)0x8bu;
    n[2] = (char)0x8cu;
    n[3] = '\0';
    if (fn_strstr(h, n) != h + 10)
      return 135;

    /* Repeating-prefix needle: "aaa...aab" in "aaa...aaab" (periodic & non-periodic) */
    for (size_t i = 0; i < 200; ++i)
      h[i] = 'a';
    h[200] = 'b';
    h[201] = '\0';
    for (size_t i = 0; i < 31; ++i)
      n[i] = 'a';
    n[31] = 'b';
    n[32] = '\0';
    if (fn_strstr(h, n) != h + 169)
      return 136;

    /* Repeating-prefix needle absent */
    h[200] = 'a';
    if (fn_strstr(h, n) != NULL)
      return 137;

    /* Periodic needle: "abababac" in "ababababababac" */
    const char *ph = "ababababababac";
    const char *pn = "abababac";
    fn_strcpy(h, ph);
    fn_strcpy(n, pn);
    if (fn_strstr(h, n) != h + 6)
      return 138;

    /* Match at start, middle, and exact end */
    const char *mh = "0123456789abcdef";
    fn_strcpy(h, mh);
    fn_strcpy(n, "0123");
    if (fn_strstr(h, n) != h)
      return 139;
    fn_strcpy(n, "789a");
    if (fn_strstr(h, n) != h + 7)
      return 140;
    fn_strcpy(n, "cdef");
    if (fn_strstr(h, n) != h + 12)
      return 141;
    fn_strcpy(n, "cdefg");
    if (fn_strstr(h, n) != NULL)
      return 142;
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
  if ((rc = test_strnlen()) != 0)
    return rc;
  if ((rc = test_strcmp_strncmp()) != 0)
    return rc;
  if ((rc = test_strcpy_strncpy()) != 0)
    return rc;
  if ((rc = test_strcat_strncat()) != 0)
    return rc;
  if ((rc = test_strchr_strrchr()) != 0)
    return rc;
  if ((rc = test_strstr()) != 0)
    return rc;
  return 0;
}
