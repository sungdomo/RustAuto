#include "rustauto_twoway.h"

#include <stdint.h>
#include <string.h>

static size_t twoway_max_suffix(const uint8_t *n, size_t l, int rev,
                                size_t *out_p) {
  size_t ms = (size_t)-1;
  size_t j = 0u;
  size_t k = 1u;
  size_t p = 1u;
  while (j + k < l) {
    uint8_t a = n[j + k];
    uint8_t b = n[ms + k];
    int cmp = rev ? ((int)b - (int)a) : ((int)a - (int)b);
    if (cmp < 0) {
      j += k;
      k = 1u;
      p = j - ms;
    } else if (cmp == 0) {
      if (k != p) {
        ++k;
      } else {
        j += p;
        k = 1u;
      }
    } else {
      ms = j;
      j = ms + 1u;
      k = 1u;
      p = 1u;
    }
  }
  *out_p = p;
  return ms + 1u;
}

static const unsigned char *twoway_search(const unsigned char *haystack,
                                          size_t hlen, int bounded,
                                          const unsigned char *needle,
                                          size_t nlen) {
  if (nlen == 0u)
    return haystack;
  if (bounded && nlen > hlen)
    return NULL;

  const uint8_t *n = (const uint8_t *)needle;
  const uint8_t *h = (const uint8_t *)haystack;
  const uint8_t *z = bounded ? (h + hlen) : h;
  int end_known = bounded;

  size_t p1 = 0u;
  size_t p2 = 0u;
  size_t ip1 = twoway_max_suffix(n, nlen, 0, &p1);
  size_t ip2 = twoway_max_suffix(n, nlen, 1, &p2);
  size_t ip = ip1;
  size_t p = p1;
  if (ip2 > ip1) {
    ip = ip2;
    p = p2;
  }

  int periodic = (ip == 0u || memcmp(n, n + p, ip) == 0);
  if (!periodic) {
    size_t right = nlen - ip;
    p = (ip > right ? ip : right) + 1u;
  }

  size_t mem = 0u;
  size_t grow = nlen < 256u ? 256u : nlen;

  for (;;) {
    if ((size_t)(z - h) < nlen) {
      if (end_known)
        return NULL;
      const uint8_t *z2 = (const uint8_t *)memchr(z, 0, grow);
      if (z2) {
        z = z2;
        end_known = 1;
        if ((size_t)(z - h) < nlen)
          return NULL;
      } else {
        z += grow;
      }
    }

    if (mem == 0u && *h != n[0]) {
      size_t rem = (size_t)(z - h) - nlen;
      const uint8_t *next =
          rem > 0u ? (const uint8_t *)memchr(h + 1, n[0], rem) : NULL;
      if (next) {
        h = next;
      } else {
        if (end_known)
          return NULL;
        h = z - nlen + 1u;
        continue;
      }
    }

    size_t k = ip > mem ? ip : mem;
    while (k < nlen && n[k] == h[k])
      ++k;
    if (k < nlen) {
      h += k - ip + 1u;
      mem = 0u;
      continue;
    }

    k = ip;
    while (k > mem && n[k - 1u] == h[k - 1u])
      --k;
    if (k <= mem)
      return (const unsigned char *)h;

    h += p;
    mem = periodic ? (nlen - p) : 0u;
  }
}

size_t __rustauto_twoway_find_bytes(const unsigned char *haystack, size_t hlen,
                                    const unsigned char *needle, size_t nlen) {
  const unsigned char *found = twoway_search(haystack, hlen, 1, needle, nlen);
  return found ? (size_t)(found - haystack) : (size_t)-1;
}

const unsigned char *__rustauto_twoway_find_cstr(const unsigned char *haystack,
                                                 const unsigned char *needle,
                                                 size_t nlen) {
  return twoway_search(haystack, 0u, 0, needle, nlen);
}
