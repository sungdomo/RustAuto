#include <wchar.h>

size_t wcslen(const wchar_t *s) {
  size_t n = 0u;
  while (s[n] != (wchar_t)0)
    ++n;
  return n;
}

wchar_t *wcscpy(wchar_t *dst, const wchar_t *src) {
  wchar_t *d = dst;
  while ((*d++ = *src++) != (wchar_t)0) {
  }
  return dst;
}

wchar_t *wcsncpy(wchar_t *dst, const wchar_t *src, size_t n) {
  size_t i = 0u;
  for (; i < n && src[i] != (wchar_t)0; ++i)
    dst[i] = src[i];
  for (; i < n; ++i)
    dst[i] = (wchar_t)0;
  return dst;
}

int wcscmp(const wchar_t *s1, const wchar_t *s2) {
  while (*s1 != (wchar_t)0 && *s1 == *s2) {
    ++s1;
    ++s2;
  }
  return (*s1 > *s2) - (*s1 < *s2);
}

int wcsncmp(const wchar_t *s1, const wchar_t *s2, size_t n) {
  for (size_t i = 0u; i < n; ++i) {
    if (s1[i] != s2[i])
      return (s1[i] > s2[i]) - (s1[i] < s2[i]);
    if (s1[i] == (wchar_t)0)
      return 0;
  }
  return 0;
}

wchar_t *wcschr(const wchar_t *s, wchar_t c) {
  for (;;) {
    if (*s == c)
      return (wchar_t *)s;
    if (*s == (wchar_t)0)
      return NULL;
    ++s;
  }
}

wchar_t *wcsrchr(const wchar_t *s, wchar_t c) {
  const wchar_t *last = NULL;
  for (;;) {
    if (*s == c)
      last = s;
    if (*s == (wchar_t)0)
      return (wchar_t *)last;
    ++s;
  }
}

wchar_t *wmemcpy(wchar_t *dst, const wchar_t *src, size_t n) {
  for (size_t i = 0u; i < n; ++i)
    dst[i] = src[i];
  return dst;
}

wchar_t *wmemmove(wchar_t *dst, const wchar_t *src, size_t n) {
  if (dst < src || dst >= src + n) {
    for (size_t i = 0u; i < n; ++i)
      dst[i] = src[i];
  } else {
    for (size_t i = n; i > 0u; --i)
      dst[i - 1u] = src[i - 1u];
  }
  return dst;
}

wchar_t *wmemset(wchar_t *dst, wchar_t c, size_t n) {
  for (size_t i = 0u; i < n; ++i)
    dst[i] = c;
  return dst;
}

int wmemcmp(const wchar_t *s1, const wchar_t *s2, size_t n) {
  for (size_t i = 0u; i < n; ++i) {
    if (s1[i] != s2[i])
      return (s1[i] > s2[i]) - (s1[i] < s2[i]);
  }
  return 0;
}

wchar_t *wmemchr(const wchar_t *s, wchar_t c, size_t n) {
  for (size_t i = 0u; i < n; ++i) {
    if (s[i] == c)
      return (wchar_t *)(s + i);
  }
  return NULL;
}
