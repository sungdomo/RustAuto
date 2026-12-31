#include <errno.h>
#include <rustauto_twoway.h>
#include <stdint.h>
#include <string.h>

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
  const char *p = (const char *)memchr(s, '\0', maxlen);
  return p ? (size_t)(p - s) : maxlen;
}

int strcmp(const char *a, const char *b) {
  const uint8_t *pa = (const uint8_t *)a;
  const uint8_t *pb = (const uint8_t *)b;
  if ((((uintptr_t)pa ^ (uintptr_t)pb) & 3u) == 0u) {
    while (((uintptr_t)pa & 3u) != 0u) {
      if (*pa != *pb || *pa == 0u)
        return (int)*pa - (int)*pb;
      ++pa;
      ++pb;
    }
    const word32_t *wa = (const word32_t *)(const void *)pa;
    const word32_t *wb = (const word32_t *)(const void *)pb;
    for (;;) {
      uint32_t xa = *wa;
      uint32_t xb = *wb;
      if (((xa ^ xb) | has_zero_byte(xa)) != 0u)
        break;
      ++wa;
      ++wb;
    }
    pa = (const uint8_t *)wa;
    pb = (const uint8_t *)wb;
  }
  while (*pa != 0u && *pa == *pb) {
    ++pa;
    ++pb;
  }
  return (int)*pa - (int)*pb;
}

int strncmp(const char *a, const char *b, size_t n) {
  const uint8_t *pa = (const uint8_t *)a;
  const uint8_t *pb = (const uint8_t *)b;
  if ((((uintptr_t)pa ^ (uintptr_t)pb) & 3u) == 0u) {
    while (n > 0u && (((uintptr_t)pa & 3u) != 0u)) {
      if (*pa != *pb || *pa == 0u)
        return (int)*pa - (int)*pb;
      ++pa;
      ++pb;
      --n;
    }
    const word32_t *wa = (const word32_t *)(const void *)pa;
    const word32_t *wb = (const word32_t *)(const void *)pb;
    while (n >= 4u) {
      uint32_t xa = *wa;
      uint32_t xb = *wb;
      if (((xa ^ xb) | has_zero_byte(xa)) != 0u)
        break;
      ++wa;
      ++wb;
      n -= 4u;
    }
    pa = (const uint8_t *)wa;
    pb = (const uint8_t *)wb;
  }
  while (n > 0u) {
    if (*pa != *pb || *pa == 0u)
      return (int)*pa - (int)*pb;
    ++pa;
    ++pb;
    --n;
  }
  return 0;
}

char *strcpy(char *dst, const char *src) {
  uint8_t *d = (uint8_t *)dst;
  const uint8_t *s = (const uint8_t *)src;
  if ((((uintptr_t)d ^ (uintptr_t)s) & 3u) == 0u) {
    while (((uintptr_t)s & 3u) != 0u) {
      uint8_t b = *s++;
      *d++ = b;
      if (b == 0u)
        return dst;
    }
    word32_t *dw = (word32_t *)(void *)d;
    const word32_t *sw = (const word32_t *)(const void *)s;
    for (;;) {
      uint32_t x = *sw;
      if (has_zero_byte(x))
        break;
      *dw++ = x;
      ++sw;
    }
    d = (uint8_t *)dw;
    s = (const uint8_t *)sw;
  }
  for (;;) {
    uint8_t b = *s++;
    *d++ = b;
    if (b == 0u)
      return dst;
  }
}

char *strncpy(char *dst, const char *src, size_t n) {
  uint8_t *d = (uint8_t *)dst;
  const uint8_t *s = (const uint8_t *)src;
  if ((((uintptr_t)d ^ (uintptr_t)s) & 3u) == 0u) {
    while (n > 0u && (((uintptr_t)s & 3u) != 0u)) {
      uint8_t b = *s++;
      *d++ = b;
      --n;
      if (b == 0u) {
        memset(d, 0, n);
        return dst;
      }
    }
    word32_t *dw = (word32_t *)(void *)d;
    const word32_t *sw = (const word32_t *)(const void *)s;
    while (n >= 4u) {
      uint32_t x = *sw;
      if (has_zero_byte(x))
        break;
      *dw++ = x;
      ++sw;
      n -= 4u;
    }
    d = (uint8_t *)dw;
    s = (const uint8_t *)sw;
  }
  while (n > 0u) {
    uint8_t b = *s++;
    *d++ = b;
    --n;
    if (b == 0u) {
      memset(d, 0, n);
      return dst;
    }
  }
  return dst;
}

char *strcat(char *dst, const char *src) {
  char *d = dst + strlen(dst);
  strcpy(d, src);
  return dst;
}

char *strncat(char *dst, const char *src, size_t n) {
  char *d = dst + strlen(dst);
  size_t len = strnlen(src, n);
  memcpy(d, src, len);
  d[len] = '\0';
  return dst;
}

char *strchr(const char *s, int c) {
  uint8_t target = (uint8_t)c;
  if (target == 0u)
    return (char *)(s + strlen(s));
  const uint8_t *p = (const uint8_t *)s;
  while (((uintptr_t)p & 3u) != 0u) {
    if (*p == target)
      return (char *)p;
    if (*p == 0u)
      return NULL;
    ++p;
  }
  uint32_t mask = (uint32_t)target * 0x01010101u;
  const word32_t *w = (const word32_t *)(const void *)p;
  for (;;) {
    uint32_t x = *w;
    if ((has_zero_byte(x) | has_zero_byte(x ^ mask)) != 0u)
      break;
    ++w;
  }
  p = (const uint8_t *)w;
  for (;;) {
    if (*p == target)
      return (char *)p;
    if (*p == 0u)
      return NULL;
    ++p;
  }
}

char *strrchr(const char *s, int c) {
  uint8_t target = (uint8_t)c;
  if (target == 0u)
    return (char *)(s + strlen(s));
  const uint8_t *p = (const uint8_t *)s;
  const uint8_t *last = NULL;
  while (((uintptr_t)p & 3u) != 0u) {
    if (*p == target)
      last = p;
    if (*p == 0u)
      return (char *)last;
    ++p;
  }
  uint32_t mask = (uint32_t)target * 0x01010101u;
  const word32_t *w = (const word32_t *)(const void *)p;
  for (;;) {
    uint32_t x = *w;
    if (has_zero_byte(x))
      break;
    if (has_zero_byte(x ^ mask)) {
      const uint8_t *q = (const uint8_t *)w;
      if (q[0] == target)
        last = q;
      if (q[1] == target)
        last = q + 1;
      if (q[2] == target)
        last = q + 2;
      if (q[3] == target)
        last = q + 3;
    }
    ++w;
  }
  p = (const uint8_t *)w;
  for (;;) {
    if (*p == target)
      last = p;
    if (*p == 0u)
      return (char *)last;
    ++p;
  }
}

char *strstr(const char *haystack, const char *needle) {
  if (needle[0] == '\0')
    return (char *)haystack;
  if (needle[1] == '\0')
    return strchr(haystack, (unsigned char)needle[0]);

  const char *h = strchr(haystack, (unsigned char)needle[0]);
  if (!h)
    return NULL;

  return (char *)__rustauto_twoway_find_cstr(
      (const unsigned char *)h, (const unsigned char *)needle, strlen(needle));
}

size_t strspn(const char *s, const char *accept) {
  if (accept[0] == '\0')
    return 0u;
  uint32_t set[8] = {0u, 0u, 0u, 0u, 0u, 0u, 0u, 0u};
  for (const uint8_t *a = (const uint8_t *)accept; *a != 0u; ++a)
    set[*a >> 5] |= 1u << (*a & 31u);
  const uint8_t *p = (const uint8_t *)s;
  while (*p != 0u && ((set[*p >> 5] >> (*p & 31u)) & 1u) != 0u)
    ++p;
  return (size_t)(p - (const uint8_t *)s);
}

size_t strcspn(const char *s, const char *reject) {
  if (reject[0] == '\0')
    return strlen(s);
  uint32_t set[8] = {1u, 0u, 0u, 0u, 0u, 0u, 0u, 0u}; /* bit 0 marks '\0' */
  for (const uint8_t *r = (const uint8_t *)reject; *r != 0u; ++r)
    set[*r >> 5] |= 1u << (*r & 31u);
  const uint8_t *p = (const uint8_t *)s;
  while (((set[*p >> 5] >> (*p & 31u)) & 1u) == 0u)
    ++p;
  return (size_t)(p - (const uint8_t *)s);
}

char *strpbrk(const char *s, const char *accept) {
  size_t n = strcspn(s, accept);
  return s[n] != '\0' ? (char *)(s + n) : NULL;
}

char *strtok_r(char *str, const char *delim, char **saveptr) {
  if (!saveptr || !delim)
    return NULL;
  char *p = str ? str : *saveptr;
  if (!p)
    return NULL;
  p += strspn(p, delim);
  if (*p == '\0') {
    *saveptr = p;
    return NULL;
  }
  char *end = p + strcspn(p, delim);
  if (*end != '\0') {
    *end = '\0';
    *saveptr = end + 1;
  } else {
    *saveptr = end;
  }
  return p;
}

char *strerror(int errnum) {
  switch (errnum) {
  case 0:
    return (char *)"Success";
  case EPERM:
    return (char *)"Operation not permitted";
  case ENOENT:
    return (char *)"No such file or directory";
  case EIO:
    return (char *)"Input/output error";
  case ENOMEM:
    return (char *)"Cannot allocate memory";
  case EACCES:
    return (char *)"Permission denied";
  case EFAULT:
    return (char *)"Bad address";
  case EBUSY:
    return (char *)"Device or resource busy";
  case EINVAL:
    return (char *)"Invalid argument";
  case EDOM:
    return (char *)"Numerical argument out of domain";
  case ERANGE:
    return (char *)"Numerical result out of range";
  case ENOSYS:
    return (char *)"Function not implemented";
  default:
    return (char *)"Unknown error";
  }
}
