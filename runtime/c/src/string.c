#include <string.h>
#include <stdint.h>

typedef uint32_t __attribute__((may_alias)) word32_t;

static inline uint32_t has_zero_byte(uint32_t x) {
  return ((x - 0x01010101u) & ~x) & 0x80808080u;
}

void *memcpy(void *dst, const void *src, size_t n) {
  uint8_t *d = (uint8_t *)dst;
  const uint8_t *s = (const uint8_t *)src;
  if ((((uintptr_t)d ^ (uintptr_t)s) & 3u) == 0u) {
    while (n > 0u && (((uintptr_t)d & 3u) != 0u)) {
      *d++ = *s++;
      --n;
    }
    word32_t *dw = (word32_t *)(void *)d;
    const word32_t *sw = (const word32_t *)(const void *)s;
    while (n >= 4u) {
      *dw++ = *sw++;
      n -= 4u;
    }
    d = (uint8_t *)dw;
    s = (const uint8_t *)sw;
  }
  while (n > 0u) {
    *d++ = *s++;
    --n;
  }
  return dst;
}

void *memmove(void *dst, const void *src, size_t n) {
  uint8_t *d = (uint8_t *)dst;
  const uint8_t *s = (const uint8_t *)src;
  if (d == s || n == 0u)
    return dst;
  if ((uintptr_t)d - (uintptr_t)s >= n)
    return memcpy(dst, src, n);

  d += n;
  s += n;
  if ((((uintptr_t)d ^ (uintptr_t)s) & 3u) == 0u) {
    while (n > 0u && (((uintptr_t)d & 3u) != 0u)) {
      *--d = *--s;
      --n;
    }
    word32_t *dw = (word32_t *)(void *)d;
    const word32_t *sw = (const word32_t *)(const void *)s;
    while (n >= 4u) {
      *--dw = *--sw;
      n -= 4u;
    }
    d = (uint8_t *)dw;
    s = (const uint8_t *)sw;
  }
  while (n > 0u) {
    *--d = *--s;
    --n;
  }
  return dst;
}

void *memset(void *dst, int c, size_t n) {
  uint8_t *d = (uint8_t *)dst;
  uint8_t v = (uint8_t)c;
  while (n > 0u && (((uintptr_t)d & 3u) != 0u)) {
    *d++ = v;
    --n;
  }
  if (n >= 4u) {
    uint32_t word = (uint32_t)v * 0x01010101u;
    word32_t *dw = (word32_t *)(void *)d;
    while (n >= 4u) {
      *dw++ = word;
      n -= 4u;
    }
    d = (uint8_t *)dw;
  }
  while (n > 0u) {
    *d++ = v;
    --n;
  }
  return dst;
}

int memcmp(const void *a, const void *b, size_t n) {
  const uint8_t *pa = (const uint8_t *)a;
  const uint8_t *pb = (const uint8_t *)b;
  if ((((uintptr_t)pa ^ (uintptr_t)pb) & 3u) == 0u) {
    while (n > 0u && (((uintptr_t)pa & 3u) != 0u)) {
      if (*pa != *pb)
        return (int)*pa - (int)*pb;
      ++pa;
      ++pb;
      --n;
    }
    const word32_t *wa = (const word32_t *)(const void *)pa;
    const word32_t *wb = (const word32_t *)(const void *)pb;
    while (n >= 4u) {
      if (*wa != *wb)
        break;
      ++wa;
      ++wb;
      n -= 4u;
    }
    pa = (const uint8_t *)wa;
    pb = (const uint8_t *)wb;
  }
  while (n > 0u) {
    if (*pa != *pb)
      return (int)*pa - (int)*pb;
    ++pa;
    ++pb;
    --n;
  }
  return 0;
}

void *memchr(const void *s, int c, size_t n) {
  const uint8_t *p = (const uint8_t *)s;
  uint8_t target = (uint8_t)c;
  while (n > 0u && (((uintptr_t)p & 3u) != 0u)) {
    if (*p == target)
      return (void *)p;
    ++p;
    --n;
  }
  if (n >= 4u) {
    uint32_t mask = (uint32_t)target * 0x01010101u;
    const word32_t *w = (const word32_t *)(const void *)p;
    while (n >= 4u) {
      uint32_t x = *w ^ mask;
      if (has_zero_byte(x))
        break;
      ++w;
      n -= 4u;
    }
    p = (const uint8_t *)w;
  }
  while (n > 0u) {
    if (*p == target)
      return (void *)p;
    ++p;
    --n;
  }
  return NULL;
}

size_t strlen(const char *s) {
  const uint8_t *p = (const uint8_t *)s;
  while (((uintptr_t)p & 3u) != 0u) {
    if (*p == 0u)
      return (size_t)(p - (const uint8_t *)s);
    ++p;
  }
  const word32_t *w = (const word32_t *)(const void *)p;
  for (;;) {
    uint32_t x = *w;
    if (has_zero_byte(x))
      break;
    ++w;
  }
  p = (const uint8_t *)w;
  while (*p != 0u)
    ++p;
  return (size_t)(p - (const uint8_t *)s);
}

size_t strnlen(const char *s, size_t maxlen) {
  size_t n = 0;
  while (n < maxlen && s[n] != '\0')
    ++n;
  return n;
}

int strcmp(const char *a, const char *b) {
  while (*a && *a == *b) {
    ++a;
    ++b;
  }
  return (int)(unsigned char)*a - (int)(unsigned char)*b;
}

int strncmp(const char *a, const char *b, size_t n) {
  for (size_t i = 0; i < n; ++i) {
    if (a[i] != b[i] || a[i] == '\0')
      return (int)(unsigned char)a[i] - (int)(unsigned char)b[i];
  }
  return 0;
}

char *strcpy(char *dst, const char *src) {
  char *d = dst;
  while ((*d++ = *src++) != '\0') {
  }
  return dst;
}

char *strncpy(char *dst, const char *src, size_t n) {
  size_t i = 0;
  for (; i < n && src[i] != '\0'; ++i)
    dst[i] = src[i];
  for (; i < n; ++i)
    dst[i] = '\0';
  return dst;
}

char *strcat(char *dst, const char *src) {
  char *d = dst + strlen(dst);
  strcpy(d, src);
  return dst;
}

char *strncat(char *dst, const char *src, size_t n) {
  char *d = dst + strlen(dst);
  size_t i = 0;
  for (; i < n && src[i] != '\0'; ++i)
    d[i] = src[i];
  d[i] = '\0';
  return dst;
}

char *strchr(const char *s, int c) {
  char ch = (char)c;
  for (;;) {
    if (*s == ch)
      return (char *)s;
    if (*s == '\0')
      return NULL;
    ++s;
  }
}

char *strrchr(const char *s, int c) {
  char ch = (char)c;
  const char *last = NULL;
  for (;;) {
    if (*s == ch)
      last = s;
    if (*s == '\0')
      return (char *)last;
    ++s;
  }
}

char *strstr(const char *haystack, const char *needle) {
  if (*needle == '\0')
    return (char *)haystack;
  size_t nlen = strlen(needle);
  for (const char *p = haystack; *p != '\0'; ++p) {
    if (*p == *needle && strncmp(p, needle, nlen) == 0)
      return (char *)p;
  }
  return NULL;
}
