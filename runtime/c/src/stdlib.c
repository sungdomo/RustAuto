#include <ctype.h>
#include <errno.h>
#include <limits.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "rustauto_lock.h"

extern char __HEAP_BEGIN[];
extern char __HEAP_END[];

/*
 * Segregated power-of-two free-list allocator with O(1) boundary-tag coalescing.
 *
 * Physical block layout (all headers and payloads are 8-byte aligned):
 *   [HeapBlock header: prev_size, size_flags] [payload: >= 2 * sizeof(void *)]
 *
 * - size_flags stores the 8-byte-aligned payload size in the upper bits and
 *   FREE (bit 0) / PREV_FREE (bit 1) in the low 3 bits.
 * - Free blocks store intrusive doubly-linked FreeNode pointers in their payload
 *   and mirror their payload size into next_block(b)->prev_size.
 * - An allocated zero-size epilogue header terminates the heap so every real
 *   block has a valid physical successor without bounds checks.
 */
typedef struct HeapBlock {
  size_t prev_size;
  size_t size_flags;
} HeapBlock;

typedef struct FreeNode {
  struct FreeNode *next;
  struct FreeNode *prev;
} FreeNode;

#define HEAP_FLAG_FREE      ((size_t)1u)
#define HEAP_FLAG_PREV_FREE ((size_t)2u)
#define HEAP_FLAG_MASK      ((size_t)7u)
#define HEAP_HDR_SIZE       sizeof(HeapBlock)
#define HEAP_MIN_PAYLOAD    (2u * sizeof(void *))
#define HEAP_NUM_BINS       28u
#define HEAP_SAME_BIN_PROBE 4u

_Static_assert((sizeof(HeapBlock) & 7u) == 0u,
               "HeapBlock header must be 8-byte aligned");
_Static_assert(sizeof(FreeNode) <= HEAP_MIN_PAYLOAD,
               "FreeNode must fit in minimum free-block payload");
_Static_assert((HEAP_MIN_PAYLOAD & 7u) == 0u,
               "Minimum payload size must be 8-byte aligned");

static FreeNode *g_free_bins[HEAP_NUM_BINS];
static uint32_t g_nonempty_mask;
static int g_heap_initialized;
static rustauto_spinlock_t g_heap_lock = RUSTAUTO_SPINLOCK_INIT;

static int align8_checked(size_t n, size_t *out) {
  if (n > SIZE_MAX - 7u)
    return 0;
  *out = (n + 7u) & ~(size_t)7u;
  return 1;
}

static int request_size_checked(size_t size, size_t *out) {
  size_t need;
  if (!align8_checked(size, &need))
    return 0;
  *out = need < HEAP_MIN_PAYLOAD ? HEAP_MIN_PAYLOAD : need;
  return 1;
}

static size_t block_size(const HeapBlock *b) {
  return b->size_flags & ~HEAP_FLAG_MASK;
}

static int block_is_free(const HeapBlock *b) {
  return (b->size_flags & HEAP_FLAG_FREE) != 0u;
}

static int block_is_prev_free(const HeapBlock *b) {
  return (b->size_flags & HEAP_FLAG_PREV_FREE) != 0u;
}

static void *block_payload(HeapBlock *b) {
  return (uint8_t *)b + HEAP_HDR_SIZE;
}

static HeapBlock *payload_to_block(void *ptr) {
  return (HeapBlock *)((uint8_t *)ptr - HEAP_HDR_SIZE);
}

static HeapBlock *next_block(HeapBlock *b) {
  return (HeapBlock *)((uint8_t *)b + HEAP_HDR_SIZE + block_size(b));
}

static HeapBlock *prev_block(HeapBlock *b) {
  return (HeapBlock *)((uint8_t *)b - HEAP_HDR_SIZE - b->prev_size);
}

/* Map payload size (>= 8) to power-of-two bin index in [0, HEAP_NUM_BINS - 1]. */
static unsigned size_to_bin(size_t size) {
  if (size <= 8u)
    return 0u;
  if (size >= ((size_t)8u << (HEAP_NUM_BINS - 1u)))
    return HEAP_NUM_BINS - 1u;
  uint32_t v = (uint32_t)(size >> 3u);
  unsigned bin = 0u;
  if (v >= 0x10000u) {
    bin += 16u;
    v >>= 16u;
  }
  if (v >= 0x00100u) {
    bin += 8u;
    v >>= 8u;
  }
  if (v >= 0x00010u) {
    bin += 4u;
    v >>= 4u;
  }
  if (v >= 0x00004u) {
    bin += 2u;
    v >>= 2u;
  }
  if (v >= 0x00002u)
    bin += 1u;
  return bin;
}

/* Count trailing zeros for non-zero 32-bit mask without libcall dependencies. */
static unsigned ctz32(uint32_t x) {
  unsigned n = 0u;
  if ((x & 0x0000FFFFu) == 0u) {
    n += 16u;
    x >>= 16u;
  }
  if ((x & 0x000000FFu) == 0u) {
    n += 8u;
    x >>= 8u;
  }
  if ((x & 0x0000000Fu) == 0u) {
    n += 4u;
    x >>= 4u;
  }
  if ((x & 0x00000003u) == 0u) {
    n += 2u;
    x >>= 2u;
  }
  if ((x & 0x00000001u) == 0u)
    n += 1u;
  return n;
}

static void free_list_insert(HeapBlock *b) {
  unsigned bin = size_to_bin(block_size(b));
  FreeNode *node = (FreeNode *)block_payload(b);
  FreeNode *head = g_free_bins[bin];
  node->prev = NULL;
  node->next = head;
  if (head)
    head->prev = node;
  g_free_bins[bin] = node;
  g_nonempty_mask |= ((uint32_t)1u << bin);
}

static void free_list_remove(HeapBlock *b) {
  unsigned bin = size_to_bin(block_size(b));
  FreeNode *node = (FreeNode *)block_payload(b);
  if (node->prev)
    node->prev->next = node->next;
  else
    g_free_bins[bin] = node->next;
  if (node->next)
    node->next->prev = node->prev;
  if (!g_free_bins[bin])
    g_nonempty_mask &= ~((uint32_t)1u << bin);
}

static void mark_block_free(HeapBlock *b, size_t sz) {
  size_t prev_flag = b->size_flags & HEAP_FLAG_PREV_FREE;
  b->size_flags = sz | prev_flag | HEAP_FLAG_FREE;
  HeapBlock *next = next_block(b);
  next->prev_size = sz;
  next->size_flags |= HEAP_FLAG_PREV_FREE;
}

static void mark_block_allocated(HeapBlock *b, size_t sz) {
  size_t prev_flag = b->size_flags & HEAP_FLAG_PREV_FREE;
  b->size_flags = sz | prev_flag;
  HeapBlock *next = next_block(b);
  next->size_flags &= ~HEAP_FLAG_PREV_FREE;
}

static void heap_init(void) {
  if (g_heap_initialized)
    return;
  g_heap_initialized = 1;
  uintptr_t begin = ((uintptr_t)__HEAP_BEGIN + 7u) & ~(uintptr_t)7u;
  uintptr_t end = (uintptr_t)__HEAP_END & ~(uintptr_t)7u;
  if (end <= begin || (size_t)(end - begin) < 2u * HEAP_HDR_SIZE + HEAP_MIN_PAYLOAD)
    return;
  size_t init_size = (size_t)(end - begin) - 2u * HEAP_HDR_SIZE;
  HeapBlock *b = (HeapBlock *)begin;
  b->prev_size = 0u;
  b->size_flags = init_size | HEAP_FLAG_FREE;

  HeapBlock *epilogue = next_block(b);
  epilogue->prev_size = init_size;
  epilogue->size_flags = HEAP_FLAG_PREV_FREE;

  free_list_insert(b);
}

static void split_block(HeapBlock *b, size_t need) {
  size_t sz = block_size(b);
  if (sz >= need && sz - need >= HEAP_HDR_SIZE + HEAP_MIN_PAYLOAD) {
    size_t prev_flag = b->size_flags & HEAP_FLAG_PREV_FREE;
    b->size_flags = need | prev_flag;

    HeapBlock *nb = (HeapBlock *)((uint8_t *)b + HEAP_HDR_SIZE + need);
    size_t rem = sz - need - HEAP_HDR_SIZE;
    nb->prev_size = 0u;
    nb->size_flags = rem | HEAP_FLAG_FREE;

    HeapBlock *succ = next_block(nb);
    if (block_is_free(succ)) {
      free_list_remove(succ);
      rem += HEAP_HDR_SIZE + block_size(succ);
    }
    mark_block_free(nb, rem);
    free_list_insert(nb);
  } else {
    mark_block_allocated(b, sz);
  }
}

static void *malloc_unlocked(size_t size) {
  if (size == 0u)
    return NULL;
  size_t need;
  if (!request_size_checked(size, &need))
    return NULL;
  heap_init();
  unsigned bin = size_to_bin(need);
  HeapBlock *best = NULL;

  /* 1. Bounded O(1) probe in the target size-class bin. */
  if (g_nonempty_mask & ((uint32_t)1u << bin)) {
    FreeNode *node = g_free_bins[bin];
    for (unsigned probes = 0u; node && probes < HEAP_SAME_BIN_PROBE;
         node = node->next, ++probes) {
      HeapBlock *cand = payload_to_block(node);
      if (block_size(cand) >= need) {
        best = cand;
        break;
      }
    }
  }

  /* 2. O(1) bitmask lookup of the smallest strictly larger non-empty bin. */
  if (!best) {
    uint32_t higher = g_nonempty_mask & (~(uint32_t)0u << (bin + 1u));
    if (higher != 0u) {
      unsigned hbin = ctz32(higher);
      best = payload_to_block(g_free_bins[hbin]);
    } else if (g_nonempty_mask & ((uint32_t)1u << bin)) {
      /* Last-resort scan of target bin only when no larger bin is available. */
      for (FreeNode *node = g_free_bins[bin]; node; node = node->next) {
        HeapBlock *cand = payload_to_block(node);
        if (block_size(cand) >= need) {
          best = cand;
          break;
        }
      }
    }
  }

  if (!best)
    return NULL;

  free_list_remove(best);
  split_block(best, need);
  return block_payload(best);
}

void *malloc(size_t size) {
  if (size == 0u)
    return NULL;
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_heap_lock);
  void *p = malloc_unlocked(size);
  rustauto_spin_unlock_irqrestore(&g_heap_lock, irq_state);
  if (!p)
    errno = ENOMEM;
  return p;
}

void *calloc(size_t nmemb, size_t size) {
  if (nmemb == 0u || size == 0u)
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
  HeapBlock *b = payload_to_block(ptr);
  size_t sz = block_size(b);

  HeapBlock *next = next_block(b);
  if (block_is_free(next)) {
    free_list_remove(next);
    sz += HEAP_HDR_SIZE + block_size(next);
  }

  if (block_is_prev_free(b)) {
    HeapBlock *prev = prev_block(b);
    free_list_remove(prev);
    sz += HEAP_HDR_SIZE + block_size(prev);
    b = prev;
  }

  mark_block_free(b, sz);
  free_list_insert(b);
}

void free(void *ptr) {
  if (!ptr)
    return;
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_heap_lock);
  free_unlocked(ptr);
  rustauto_spin_unlock_irqrestore(&g_heap_lock, irq_state);
}

void *realloc(void *ptr, size_t size) {
  if (!ptr)
    return malloc(size);
  if (size == 0u) {
    free(ptr);
    return NULL;
  }
  size_t need;
  if (!request_size_checked(size, &need)) {
    errno = ENOMEM;
    return NULL;
  }
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_heap_lock);
  HeapBlock *b = payload_to_block(ptr);
  size_t sz = block_size(b);
  if (sz >= need) {
    split_block(b, need);
    rustauto_spin_unlock_irqrestore(&g_heap_lock, irq_state);
    return ptr;
  }
  HeapBlock *n = next_block(b);
  if (block_is_free(n) && sz + HEAP_HDR_SIZE + block_size(n) >= need) {
    free_list_remove(n);
    size_t combined = sz + HEAP_HDR_SIZE + block_size(n);
    b->size_flags = combined | (b->size_flags & HEAP_FLAG_PREV_FREE);
    split_block(b, need);
    rustauto_spin_unlock_irqrestore(&g_heap_lock, irq_state);
    return ptr;
  }
  void *np = malloc_unlocked(size);
  if (!np) {
    rustauto_spin_unlock_irqrestore(&g_heap_lock, irq_state);
    errno = ENOMEM;
    return NULL;
  }
  rustauto_spin_unlock_irqrestore(&g_heap_lock, irq_state);
  memcpy(np, ptr, sz);
  free(ptr);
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
  if (base != 0 && (base < 2 || base > 36)) {
    errno = EINVAL;
    if (endptr)
      *endptr = (char *)nptr;
    return 0;
  }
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
    if (*s == '0' && (s[1] == 'x' || s[1] == 'X') && digit_val((unsigned char)s[2]) < 16) {
      base = 16;
      s += 2;
    } else if (*s == '0') {
      base = 8;
    } else {
      base = 10;
    }
  } else if (base == 16 && *s == '0' && (s[1] == 'x' || s[1] == 'X') &&
             digit_val((unsigned char)s[2]) < 16) {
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
  if (base != 0 && (base < 2 || base > 36)) {
    errno = EINVAL;
    if (endptr)
      *endptr = (char *)nptr;
    return 0;
  }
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
    if (*s == '0' && (s[1] == 'x' || s[1] == 'X') && digit_val((unsigned char)s[2]) < 16) {
      base = 16;
      s += 2;
    } else if (*s == '0') {
      base = 8;
    } else {
      base = 10;
    }
  } else if (base == 16 && *s == '0' && (s[1] == 'x' || s[1] == 'X') &&
             digit_val((unsigned char)s[2]) < 16) {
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
  if (neg && acc == (unsigned long)LONG_MAX + 1UL)
    return LONG_MIN;
  return neg ? -(long)acc : (long)acc;
}

int atoi(const char *nptr) { return (int)strtol(nptr, NULL, 10); }
long atol(const char *nptr) { return strtol(nptr, NULL, 10); }
long long atoll(const char *nptr) { return strtoll(nptr, NULL, 10); }
double atof(const char *nptr) { return strtod(nptr, NULL); }

unsigned long long strtoull(const char *nptr, char **endptr, int base) {
  if (base != 0 && (base < 2 || base > 36)) {
    errno = EINVAL;
    if (endptr)
      *endptr = (char *)nptr;
    return 0ULL;
  }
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
    if (*s == '0' && (s[1] == 'x' || s[1] == 'X') && digit_val((unsigned char)s[2]) < 16) {
      base = 16;
      s += 2;
    } else if (*s == '0') {
      base = 8;
    } else {
      base = 10;
    }
  } else if (base == 16 && *s == '0' && (s[1] == 'x' || s[1] == 'X') &&
             digit_val((unsigned char)s[2]) < 16) {
    s += 2;
  }
  unsigned long long acc = 0ULL;
  int any = 0;
  int overflow = 0;
  unsigned long long ub = (unsigned long long)base;
  unsigned long long cutoff = ULLONG_MAX / ub;
  unsigned long long cutlim = ULLONG_MAX % ub;
  for (;;) {
    int d = digit_val((unsigned char)*s);
    if (d >= base)
      break;
    any = 1;
    if (acc > cutoff || (acc == cutoff && (unsigned long long)d > cutlim))
      overflow = 1;
    else
      acc = acc * ub + (unsigned long long)d;
    ++s;
  }
  if (endptr)
    *endptr = (char *)(any ? s : nptr);
  if (overflow) {
    errno = ERANGE;
    return ULLONG_MAX;
  }
  return neg ? (0ULL - acc) : acc;
}

long long strtoll(const char *nptr, char **endptr, int base) {
  if (base != 0 && (base < 2 || base > 36)) {
    errno = EINVAL;
    if (endptr)
      *endptr = (char *)nptr;
    return 0LL;
  }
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
    if (*s == '0' && (s[1] == 'x' || s[1] == 'X') && digit_val((unsigned char)s[2]) < 16) {
      base = 16;
      s += 2;
    } else if (*s == '0') {
      base = 8;
    } else {
      base = 10;
    }
  } else if (base == 16 && *s == '0' && (s[1] == 'x' || s[1] == 'X') &&
             digit_val((unsigned char)s[2]) < 16) {
    s += 2;
  }
  unsigned long long ub = (unsigned long long)base;
  unsigned long long limit = neg ? ((unsigned long long)LLONG_MAX + 1ULL) : (unsigned long long)LLONG_MAX;
  unsigned long long cutoff = limit / ub;
  unsigned long long cutlim = limit % ub;
  unsigned long long acc = 0ULL;
  int any = 0;
  int overflow = 0;
  for (;;) {
    int d = digit_val((unsigned char)*s);
    if (d >= base)
      break;
    any = 1;
    if (acc > cutoff || (acc == cutoff && (unsigned long long)d > cutlim))
      overflow = 1;
    else
      acc = acc * ub + (unsigned long long)d;
    ++s;
  }
  if (endptr)
    *endptr = (char *)(any ? s : nptr);
  if (overflow) {
    errno = ERANGE;
    return neg ? LLONG_MIN : LLONG_MAX;
  }
  if (neg && acc == (unsigned long long)LLONG_MAX + 1ULL)
    return LLONG_MIN;
  return neg ? -(long long)acc : (long long)acc;
}

static int ci_prefix_match(const char *s, const char *lit) {
  while (*lit != '\0') {
    int c = (unsigned char)*s;
    if (c >= 'A' && c <= 'Z')
      c += 'a' - 'A';
    if (c != *lit)
      return 0;
    ++s;
    ++lit;
  }
  return 1;
}

static double scale_pow2_d(double v, int e2) {
  while (e2 > 0) {
    int step = e2 > 1022 ? 1022 : e2;
    uint64_t bits = (uint64_t)(step + 1023) << 52;
    double mul;
    memcpy(&mul, &bits, sizeof(mul));
    v *= mul;
    e2 -= step;
  }
  while (e2 < 0) {
    int step = e2 < -1022 ? -1022 : e2;
    uint64_t bits = (uint64_t)(step + 1023) << 52;
    double mul;
    memcpy(&mul, &bits, sizeof(mul));
    v *= mul;
    e2 -= step;
  }
  return v;
}

static double scale_pow10_d(double v, int e10) {
  static const double pow10_small[23] = {
      1e0,  1e1,  1e2,  1e3,  1e4,  1e5,  1e6,  1e7,
      1e8,  1e9,  1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
      1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
  };
  if (e10 == 0 || v == 0.0)
    return v;
  if (e10 > 0) {
    if (e10 <= 22)
      return v * pow10_small[e10];
    while (e10 >= 256) { v *= 1e256; e10 -= 256; }
    if (e10 >= 128) { v *= 1e128; e10 -= 128; }
    if (e10 >= 64)  { v *= 1e64;  e10 -= 64; }
    if (e10 >= 32)  { v *= 1e32;  e10 -= 32; }
    if (e10 >= 16)  { v *= 1e16;  e10 -= 16; }
    if (e10 > 0)    { v *= pow10_small[e10]; }
    return v;
  }
  int ne = -e10;
  if (ne <= 22)
    return v / pow10_small[ne];
  while (ne >= 256) { v /= 1e256; ne -= 256; }
  if (ne >= 128) { v /= 1e128; ne -= 128; }
  if (ne >= 64)  { v /= 1e64;  ne -= 64; }
  if (ne >= 32)  { v /= 1e32;  ne -= 32; }
  if (ne >= 16)  { v /= 1e16;  ne -= 16; }
  if (ne > 0)    { v /= pow10_small[ne]; }
  return v;
}

double strtod(const char *nptr, char **endptr) {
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

  /* Special values: inf / infinity / nan / nan(...) */
  if (ci_prefix_match(s, "infinity")) {
    if (endptr)
      *endptr = (char *)(s + 8);
    return neg ? -__builtin_huge_val() : __builtin_huge_val();
  }
  if (ci_prefix_match(s, "inf")) {
    if (endptr)
      *endptr = (char *)(s + 3);
    return neg ? -__builtin_huge_val() : __builtin_huge_val();
  }
  if (ci_prefix_match(s, "nan")) {
    s += 3;
    if (*s == '(') {
      const char *p = s + 1;
      while (isalnum((unsigned char)*p) || *p == '_')
        ++p;
      if (*p == ')')
        s = p + 1;
    }
    if (endptr)
      *endptr = (char *)s;
    double nanv = (double)__builtin_nanf("");
    return neg ? -nanv : nanv;
  }

  /* Hexadecimal floating-point: 0x[h...][.h...][p[+-]d...] */
  if (*s == '0' && (s[1] == 'x' || s[1] == 'X')) {
    const char *hs = s + 2;
    const char *p = hs;
    uint64_t mant = 0ULL;
    int sig_bits = 0;
    int frac_bits = 0;
    int any_hex = 0;
    int saw_dot = 0;
    int extra_bits = 0;
    for (;;) {
      if (*p == '.' && !saw_dot) {
        saw_dot = 1;
        ++p;
        continue;
      }
      int d = digit_val((unsigned char)*p);
      if (d >= 16)
        break;
      any_hex = 1;
      if (mant == 0ULL && d == 0) {
        if (saw_dot)
          frac_bits += 4;
      } else if (sig_bits < 60) {
        mant = (mant << 4) | (uint64_t)d;
        sig_bits += 4;
        if (saw_dot)
          frac_bits += 4;
      } else {
        if (!saw_dot)
          extra_bits += 4;
        if (d != 0)
          mant |= 1ULL;
      }
      ++p;
    }
    if (any_hex) {
      int exp2 = extra_bits - frac_bits;
      if (*p == 'p' || *p == 'P') {
        const char *ep = p + 1;
        int eneg = 0;
        if (*ep == '-') { eneg = 1; ++ep; }
        else if (*ep == '+') { ++ep; }
        if (isdigit((unsigned char)*ep)) {
          int e = 0;
          while (isdigit((unsigned char)*ep)) {
            if (e < 100000)
              e = e * 10 + (*ep - '0');
            ++ep;
          }
          exp2 += eneg ? -e : e;
          p = ep;
        }
      }
      if (endptr)
        *endptr = (char *)p;
      if (mant == 0ULL)
        return neg ? -0.0 : 0.0;
      double val = scale_pow2_d((double)mant, exp2);
      if (__builtin_isinf(val)) {
        errno = ERANGE;
        val = __builtin_huge_val();
      } else if (val == 0.0) {
        errno = ERANGE;
      }
      return neg ? -val : val;
    }
  }

  /* Decimal floating-point */
  uint64_t mant = 0ULL;
  int sig_digits = 0;
  int exp10 = 0;
  int any = 0;
  int saw_dot = 0;
  int nonzero_dropped = 0;
  for (;;) {
    if (*s == '.' && !saw_dot) {
      saw_dot = 1;
      ++s;
      continue;
    }
    if (*s < '0' || *s > '9')
      break;
    any = 1;
    int d = *s - '0';
    if (mant == 0ULL && d == 0) {
      if (saw_dot)
        --exp10;
    } else if (sig_digits < 19) {
      mant = mant * 10ULL + (uint64_t)d;
      ++sig_digits;
      if (saw_dot)
        --exp10;
    } else {
      if (!saw_dot)
        ++exp10;
      if (d != 0)
        nonzero_dropped = 1;
    }
    ++s;
  }

  if (!any) {
    if (endptr)
      *endptr = (char *)nptr;
    return 0.0;
  }

  if (*s == 'e' || *s == 'E') {
    const char *ep = s + 1;
    int eneg = 0;
    if (*ep == '-') { eneg = 1; ++ep; }
    else if (*ep == '+') { ++ep; }
    if (isdigit((unsigned char)*ep)) {
      int e = 0;
      while (isdigit((unsigned char)*ep)) {
        if (e < 100000)
          e = e * 10 + (*ep - '0');
        ++ep;
      }
      exp10 += eneg ? -e : e;
      s = ep;
    }
  }

  if (endptr)
    *endptr = (char *)s;

  if (mant == 0ULL)
    return neg ? -0.0 : 0.0;

  (void)nonzero_dropped;
  if (exp10 > 350) {
    errno = ERANGE;
    return neg ? -__builtin_huge_val() : __builtin_huge_val();
  }
  if (exp10 < -350) {
    errno = ERANGE;
    return neg ? -0.0 : 0.0;
  }

  double val = scale_pow10_d((double)mant, exp10);
  if (__builtin_isinf(val)) {
    errno = ERANGE;
    val = __builtin_huge_val();
  } else if (val == 0.0) {
    errno = ERANGE;
  }
  return neg ? -val : val;
}

float strtof(const char *nptr, char **endptr) {
  int saved_errno = errno;
  errno = 0;
  double d = strtod(nptr, endptr);
  if (errno == ERANGE) {
    if (d == 0.0)
      return (float)d;
    return __builtin_signbit(d) ? -__builtin_huge_valf() : __builtin_huge_valf();
  }
  float f = (float)d;
  if (__builtin_isinf(f) && !__builtin_isinf(d)) {
    errno = ERANGE;
    return __builtin_signbit(d) ? -__builtin_huge_valf() : __builtin_huge_valf();
  }
  if (f == 0.0f && d != 0.0) {
    errno = ERANGE;
    return f;
  }
  errno = saved_errno;
  return f;
}

static uint64_t g_rand_state = 1ULL;
static rustauto_spinlock_t g_rand_lock = RUSTAUTO_SPINLOCK_INIT;

void srand(unsigned int seed) {
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_rand_lock);
  g_rand_state = (uint64_t)seed - 1ULL;
  rustauto_spin_unlock_irqrestore(&g_rand_lock, irq_state);
}

int rand(void) {
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_rand_lock);
  g_rand_state = 6364136223846793005ULL * g_rand_state + 1ULL;
  int r = (int)((g_rand_state >> 33) & 0x7FFFFFFFULL);
  rustauto_spin_unlock_irqrestore(&g_rand_lock, irq_state);
  return r;
}

typedef uint32_t __attribute__((may_alias)) qsort_word32_t;

static void swap_bytes(uint8_t *a, uint8_t *b, size_t size) {
  if (a == b)
    return;
  if ((((uintptr_t)a | (uintptr_t)b | size) & (sizeof(uint32_t) - 1u)) == 0u) {
    qsort_word32_t *restrict wa = (qsort_word32_t *)(void *)a;
    qsort_word32_t *restrict wb = (qsort_word32_t *)(void *)b;
    size_t words = size / sizeof(uint32_t);
    for (size_t i = 0; i < words; ++i) {
      uint32_t t = wa[i];
      wa[i] = wb[i];
      wb[i] = t;
    }
    return;
  }
  for (size_t i = 0; i < size; ++i) {
    uint8_t t = a[i];
    a[i] = b[i];
    b[i] = t;
  }
}

/* Iterative Floyd bottom-up heapsort: O(n log n) worst-case, O(1) stack. */
static void sift_down(uint8_t *base, size_t root, size_t end, size_t size,
                      int (*compar)(const void *, const void *)) {
  size_t leaf = root;
  size_t half = end / 2u;
  while (leaf < half) {
    size_t child = leaf * 2u + 1u;
    if (child + 1u < end &&
        compar(base + child * size, base + (child + 1u) * size) < 0)
      ++child;
    leaf = child;
  }
  while (leaf > root && compar(base + root * size, base + leaf * size) >= 0)
    leaf = (leaf - 1u) / 2u;
  uint8_t *root_ptr = base + root * size;
  while (leaf > root) {
    swap_bytes(root_ptr, base + leaf * size, size);
    leaf = (leaf - 1u) / 2u;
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
