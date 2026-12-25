#include <ctype.h>
#include <errno.h>
#include <limits.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "rustauto_lock.h"

extern char __HEAP_BEGIN[];
extern char __HEAP_END[];

typedef struct HeapBlock {
  size_t size;
  int free;
  struct HeapBlock *next;
  struct HeapBlock *prev;
} HeapBlock;

static HeapBlock *g_heap_head;
static rustauto_spinlock_t g_heap_lock = RUSTAUTO_SPINLOCK_INIT;

static size_t align8(size_t n) { return (n + 7u) & ~(size_t)7u; }

static int align8_checked(size_t n, size_t *out) {
  if (n > SIZE_MAX - 7u)
    return 0;
  *out = (n + 7u) & ~(size_t)7u;
  return 1;
}

static void heap_init(void) {
  if (g_heap_head)
    return;
  uintptr_t begin = ((uintptr_t)__HEAP_BEGIN + 7u) & ~(uintptr_t)7u;
  uintptr_t end = (uintptr_t)__HEAP_END & ~(uintptr_t)7u;
  size_t hdr = align8(sizeof(HeapBlock));
  if (end <= begin + hdr)
    return;
  HeapBlock *b = (HeapBlock *)begin;
  b->size = (size_t)(end - begin - hdr);
  b->free = 1;
  b->next = NULL;
  b->prev = NULL;
  g_heap_head = b;
}

static void split_block(HeapBlock *b, size_t need) {
  size_t hdr = align8(sizeof(HeapBlock));
  if (b->size >= need && b->size - need >= hdr + 8u) {
    HeapBlock *nb = (HeapBlock *)((uint8_t *)b + hdr + need);
    nb->size = b->size - need - hdr;
    nb->free = 1;
    nb->next = b->next;
    nb->prev = b;
    if (nb->next)
      nb->next->prev = nb;
    b->size = need;
    b->next = nb;
  }
}

static void *malloc_unlocked(size_t size) {
  if (size == 0)
    return NULL;
  size_t need;
  if (!align8_checked(size, &need))
    return NULL;
  heap_init();
  size_t hdr = align8(sizeof(HeapBlock));
  for (HeapBlock *b = g_heap_head; b; b = b->next) {
    if (b->free && b->size >= need) {
      split_block(b, need);
      b->free = 0;
      return (uint8_t *)b + hdr;
    }
  }
  return NULL;
}

void *malloc(size_t size) {
  if (size == 0)
    return NULL;
  rustauto_spin_lock(&g_heap_lock);
  void *p = malloc_unlocked(size);
  rustauto_spin_unlock(&g_heap_lock);
  if (!p)
    errno = ENOMEM;
  return p;
}

void *calloc(size_t nmemb, size_t size) {
  if (nmemb == 0 || size == 0)
    return NULL;
  if (nmemb > (size_t)-1 / size) {
    errno = ENOMEM;
    return NULL;
  }
  size_t total = nmemb * size;
  void *p = malloc(total);
  if (p)
    memset(p, 0, total);
  return p;
}

static void free_unlocked(void *ptr) {
  if (!ptr)
    return;
  size_t hdr = align8(sizeof(HeapBlock));
  HeapBlock *b = (HeapBlock *)((uint8_t *)ptr - hdr);
  b->free = 1;
  if (b->next && b->next->free) {
    HeapBlock *n = b->next;
    b->size += hdr + n->size;
    b->next = n->next;
    if (b->next)
      b->next->prev = b;
  }
  if (b->prev && b->prev->free) {
    HeapBlock *p = b->prev;
    p->size += hdr + b->size;
    p->next = b->next;
    if (p->next)
      p->next->prev = p;
  }
}

void free(void *ptr) {
  if (!ptr)
    return;
  rustauto_spin_lock(&g_heap_lock);
  free_unlocked(ptr);
  rustauto_spin_unlock(&g_heap_lock);
}

void *realloc(void *ptr, size_t size) {
  if (!ptr)
    return malloc(size);
  if (size == 0) {
    free(ptr);
    return NULL;
  }
  size_t need;
  if (!align8_checked(size, &need)) {
    errno = ENOMEM;
    return NULL;
  }
  rustauto_spin_lock(&g_heap_lock);
  size_t hdr = align8(sizeof(HeapBlock));
  HeapBlock *b = (HeapBlock *)((uint8_t *)ptr - hdr);
  if (b->size >= need) {
    split_block(b, need);
    rustauto_spin_unlock(&g_heap_lock);
    return ptr;
  }
  if (b->next && b->next->free && b->size + hdr + b->next->size >= need) {
    HeapBlock *n = b->next;
    b->size += hdr + n->size;
    b->next = n->next;
    if (b->next)
      b->next->prev = b;
    split_block(b, need);
    rustauto_spin_unlock(&g_heap_lock);
    return ptr;
  }
  void *np = malloc_unlocked(size);
  if (!np) {
    rustauto_spin_unlock(&g_heap_lock);
    errno = ENOMEM;
    return NULL;
  }
  memcpy(np, ptr, b->size);
  free_unlocked(ptr);
  rustauto_spin_unlock(&g_heap_lock);
  return np;
}

int abs(int j) { return j < 0 ? -j : j; }
long labs(long j) { return j < 0 ? -j : j; }
long long llabs(long long j) { return j < 0 ? -j : j; }

div_t div(int numer, int denom) {
  div_t r = {numer / denom, numer % denom};
  return r;
}

ldiv_t ldiv(long numer, long denom) {
  ldiv_t r = {numer / denom, numer % denom};
  return r;
}

lldiv_t lldiv(long long numer, long long denom) {
  lldiv_t r = {numer / denom, numer % denom};
  return r;
}

static int digit_val(int c) {
  if (c >= '0' && c <= '9')
    return c - '0';
  if (c >= 'a' && c <= 'z')
    return c - 'a' + 10;
  if (c >= 'A' && c <= 'Z')
    return c - 'A' + 10;
  return 36;
}

unsigned long strtoul(const char *nptr, char **endptr, int base) {
  const char *s = nptr;
  while (isspace((unsigned char)*s))
    ++s;
  int neg = 0;
  if (*s == '-') {
    neg = 1;
    ++s;
  } else if (*s == '+') {
    ++s;
  }
  if (base == 0) {
    if (*s == '0' && (s[1] == 'x' || s[1] == 'X')) {
      base = 16;
      s += 2;
    } else if (*s == '0') {
      base = 8;
    } else {
      base = 10;
    }
  } else if (base == 16 && *s == '0' && (s[1] == 'x' || s[1] == 'X')) {
    s += 2;
  }
  unsigned long acc = 0;
  int any = 0;
  int overflow = 0;
  unsigned long ub = (unsigned long)base;
  unsigned long cutoff = ULONG_MAX / ub;
  unsigned long cutlim = ULONG_MAX % ub;
  for (;;) {
    int d = digit_val((unsigned char)*s);
    if (d >= base)
      break;
    any = 1;
    if (acc > cutoff || (acc == cutoff && (unsigned long)d > cutlim))
      overflow = 1;
    else
      acc = acc * ub + (unsigned long)d;
    ++s;
  }
  if (endptr)
    *endptr = (char *)(any ? s : nptr);
  if (overflow) {
    errno = ERANGE;
    return ULONG_MAX;
  }
  return neg ? (0UL - acc) : acc;
}

long strtol(const char *nptr, char **endptr, int base) {
  const char *s = nptr;
  while (isspace((unsigned char)*s))
    ++s;
  int neg = 0;
  if (*s == '-') {
    neg = 1;
    ++s;
  } else if (*s == '+') {
    ++s;
  }
  if (base == 0) {
    if (*s == '0' && (s[1] == 'x' || s[1] == 'X')) {
      base = 16;
      s += 2;
    } else if (*s == '0') {
      base = 8;
    } else {
      base = 10;
    }
  } else if (base == 16 && *s == '0' && (s[1] == 'x' || s[1] == 'X')) {
    s += 2;
  }
  unsigned long ub = (unsigned long)base;
  unsigned long limit = neg ? ((unsigned long)LONG_MAX + 1UL) : (unsigned long)LONG_MAX;
  unsigned long cutoff = limit / ub;
  unsigned long cutlim = limit % ub;
  unsigned long acc = 0;
  int any = 0;
  int overflow = 0;
  for (;;) {
    int d = digit_val((unsigned char)*s);
    if (d >= base)
      break;
    any = 1;
    if (acc > cutoff || (acc == cutoff && (unsigned long)d > cutlim))
      overflow = 1;
    else
      acc = acc * ub + (unsigned long)d;
    ++s;
  }
  if (endptr)
    *endptr = (char *)(any ? s : nptr);
  if (overflow) {
    errno = ERANGE;
    return neg ? LONG_MIN : LONG_MAX;
  }
  return neg ? -(long)acc : (long)acc;
}

int atoi(const char *nptr) { return (int)strtol(nptr, NULL, 10); }
long atol(const char *nptr) { return strtol(nptr, NULL, 10); }

static void swap_bytes(uint8_t *a, uint8_t *b, size_t size) {
  for (size_t i = 0; i < size; ++i) {
    uint8_t t = a[i];
    a[i] = b[i];
    b[i] = t;
  }
}

/* Iterative heapsort: guaranteed O(n log n) worst-case and O(1) stack depth. */
static void sift_down(uint8_t *base, size_t root, size_t end, size_t size,
                      int (*compar)(const void *, const void *)) {
  for (;;) {
    size_t child = root * 2u + 1u;
    if (child >= end)
      break;
    if (child + 1u < end &&
        compar(base + child * size, base + (child + 1u) * size) < 0)
      ++child;
    if (compar(base + root * size, base + child * size) >= 0)
      break;
    swap_bytes(base + root * size, base + child * size, size);
    root = child;
  }
}

void qsort(void *base, size_t nmemb, size_t size,
           int (*compar)(const void *, const void *)) {
  if (!base || nmemb < 2u || size == 0u)
    return;
  uint8_t *b = (uint8_t *)base;
  for (size_t i = nmemb / 2u; i > 0u; --i)
    sift_down(b, i - 1u, nmemb, size, compar);
  for (size_t end = nmemb - 1u; end > 0u; --end) {
    swap_bytes(b, b + end * size, size);
    sift_down(b, 0u, end, size, compar);
  }
}

void *bsearch(const void *key, const void *base, size_t nmemb, size_t size,
              int (*compar)(const void *, const void *)) {
  const uint8_t *b = (const uint8_t *)base;
  size_t lo = 0, hi = nmemb;
  while (lo < hi) {
    size_t mid = lo + (hi - lo) / 2u;
    const void *elem = b + mid * size;
    int cmp = compar(key, elem);
    if (cmp == 0)
      return (void *)elem;
    if (cmp < 0)
      hi = mid;
    else
      lo = mid + 1u;
  }
  return NULL;
}
