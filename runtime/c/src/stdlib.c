#include <ctype.h>
#include <errno.h>
#include <inttypes.h>
#include <limits.h>
#include <malloc.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "decimal_float.h"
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

static RUSTAUTO_SHARED_BSS FreeNode *g_free_bins[HEAP_NUM_BINS];
static RUSTAUTO_SHARED_BSS uint32_t g_nonempty_mask;
static RUSTAUTO_SHARED_BSS int g_heap_initialized;
static RUSTAUTO_SHARED_BSS size_t g_heap_total_bytes;
static RUSTAUTO_SHARED_BSS size_t g_heap_used_bytes;
static RUSTAUTO_SHARED_BSS size_t g_heap_peak_bytes;
static RUSTAUTO_SHARED_BSS size_t g_heap_free_blocks;
static RUSTAUTO_SHARED_BSS rustauto_oom_hook_t g_oom_hook;
static RUSTAUTO_SHARED_BSS rustauto_spinlock_t g_heap_lock = RUSTAUTO_SPINLOCK_INIT;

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
  ++g_heap_free_blocks;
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
  --g_heap_free_blocks;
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
  g_heap_total_bytes = init_size + HEAP_HDR_SIZE;
  g_heap_used_bytes = 0u;
  g_heap_peak_bytes = 0u;
  g_heap_free_blocks = 0u;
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
  g_heap_used_bytes += HEAP_HDR_SIZE + block_size(best);
  if (g_heap_used_bytes > g_heap_peak_bytes)
    g_heap_peak_bytes = g_heap_used_bytes;
  return block_payload(best);
}

static int is_power_of_two(size_t n) {
  return n != 0u && (n & (n - 1u)) == 0u;
}

static int block_fits_aligned(HeapBlock *cand, size_t alignment, size_t need,
                              uintptr_t *out_aligned_payload) {
  uintptr_t p0 = (uintptr_t)block_payload(cand);
  uintptr_t mask = (uintptr_t)(alignment - 1u);
  uintptr_t p_aligned;
  if ((p0 & mask) == 0u) {
    p_aligned = p0;
  } else {
    uintptr_t min_p = p0 + HEAP_HDR_SIZE + HEAP_MIN_PAYLOAD;
    if (min_p < p0 || min_p > UINTPTR_MAX - mask)
      return 0;
    p_aligned = (min_p + mask) & ~mask;
  }
  size_t prefix = (size_t)(p_aligned - p0);
  size_t sz = block_size(cand);
  if (sz < prefix || sz - prefix < need)
    return 0;
  if (out_aligned_payload)
    *out_aligned_payload = p_aligned;
  return 1;
}

static HeapBlock *probe_bin_aligned(unsigned bin, size_t alignment, size_t need,
                                    unsigned max_probes,
                                    uintptr_t *out_aligned) {
  if ((g_nonempty_mask & ((uint32_t)1u << bin)) == 0u)
    return NULL;
  FreeNode *node = g_free_bins[bin];
  for (unsigned probes = 0u; node && probes < max_probes;
       node = node->next, ++probes) {
    HeapBlock *cand = payload_to_block(node);
    uintptr_t p_aligned = 0u;
    if (block_fits_aligned(cand, alignment, need, &p_aligned)) {
      *out_aligned = p_aligned;
      return cand;
    }
  }
  return NULL;
}

static void *memalign_unlocked(size_t alignment, size_t size) {
  if (size == 0u)
    return NULL;
  if (alignment <= 8u)
    return malloc_unlocked(size);
  size_t need;
  if (!request_size_checked(size, &need))
    return NULL;
  if (alignment > SIZE_MAX - (HEAP_HDR_SIZE + HEAP_MIN_PAYLOAD))
    return NULL;
  size_t pad = alignment + HEAP_HDR_SIZE + HEAP_MIN_PAYLOAD;
  if (need > SIZE_MAX - pad)
    return NULL;

  heap_init();
  unsigned start_bin = size_to_bin(need);
  size_t total_need = need + pad;
  unsigned fit_bin = size_to_bin(total_need);
  unsigned guaranteed_bin;
  if (total_need <= ((size_t)8u << fit_bin))
    guaranteed_bin = fit_bin;
  else if (fit_bin < HEAP_NUM_BINS - 1u)
    guaranteed_bin = fit_bin + 1u;
  else
    guaranteed_bin = HEAP_NUM_BINS;

  HeapBlock *best = NULL;
  uintptr_t best_aligned = 0u;

  /* 1. Bounded O(1) probe in the minimum payload bin. */
  best = probe_bin_aligned(start_bin, alignment, need, HEAP_SAME_BIN_PROBE,
                           &best_aligned);

  /* 2. Bounded O(1) probe in the padded-size bin if it is below guaranteed_bin. */
  if (!best && fit_bin > start_bin && fit_bin < guaranteed_bin) {
    best = probe_bin_aligned(fit_bin, alignment, need, HEAP_SAME_BIN_PROBE,
                             &best_aligned);
  }

  /* 3. O(1) bitmask jump to the smallest non-empty guaranteed-fit bin. */
  uint32_t higher = 0u;
  if (!best && guaranteed_bin < HEAP_NUM_BINS) {
    higher = g_nonempty_mask & (~(uint32_t)0u << guaranteed_bin);
    if (higher != 0u) {
      unsigned hbin = ctz32(higher);
      HeapBlock *cand = payload_to_block(g_free_bins[hbin]);
      uintptr_t p_aligned = 0u;
      if (block_fits_aligned(cand, alignment, need, &p_aligned)) {
        best = cand;
        best_aligned = p_aligned;
      }
    }
  }

  /* 4. Last-resort scan of lower bins only when no guaranteed bin is non-empty. */
  if (!best && higher == 0u) {
    uint32_t mask = g_nonempty_mask & (~(uint32_t)0u << start_bin);
    if (guaranteed_bin < HEAP_NUM_BINS)
      mask &= (((uint32_t)1u << guaranteed_bin) - 1u);
    while (mask != 0u && !best) {
      unsigned bin = ctz32(mask);
      mask &= mask - 1u;
      for (FreeNode *node = g_free_bins[bin]; node; node = node->next) {
        HeapBlock *cand = payload_to_block(node);
        uintptr_t p_aligned = 0u;
        if (block_fits_aligned(cand, alignment, need, &p_aligned)) {
          best = cand;
          best_aligned = p_aligned;
          break;
        }
      }
    }
  }

  if (!best)
    return NULL;

  free_list_remove(best);

  uintptr_t p0 = (uintptr_t)block_payload(best);
  if (best_aligned > p0) {
    size_t total_sz = block_size(best);
    size_t prefix = (size_t)(best_aligned - p0);
    size_t prefix_sz = prefix - HEAP_HDR_SIZE;
    HeapBlock *ab = (HeapBlock *)(best_aligned - HEAP_HDR_SIZE);
    size_t ab_sz = total_sz - prefix;
    ab->prev_size = prefix_sz;
    ab->size_flags = ab_sz | HEAP_FLAG_PREV_FREE;
    mark_block_free(best, prefix_sz);
    free_list_insert(best);
    best = ab;
  }

  split_block(best, need);
  g_heap_used_bytes += HEAP_HDR_SIZE + block_size(best);
  if (g_heap_used_bytes > g_heap_peak_bytes)
    g_heap_peak_bytes = g_heap_used_bytes;
  return block_payload(best);
}

static size_t largest_free_block_unlocked(void) {
  heap_init();
  if (g_nonempty_mask == 0u)
    return 0u;
  unsigned top_bin = HEAP_NUM_BINS - 1u;
  while (top_bin > 0u && (g_nonempty_mask & ((uint32_t)1u << top_bin)) == 0u)
    --top_bin;
  size_t best = 0u;
  for (FreeNode *node = g_free_bins[top_bin]; node; node = node->next) {
    size_t sz = block_size(payload_to_block(node));
    if (sz > best)
      best = sz;
  }
  return best;
}

static void notify_oom(size_t requested_size, size_t alignment) {
  rustauto_oom_hook_t hook = rustauto_get_oom_hook();
  if (hook)
    hook(requested_size, alignment);
}

void *malloc(size_t size) {
  if (size == 0u)
    return NULL;
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_heap_lock);
  void *p = malloc_unlocked(size);
  rustauto_oom_hook_t hook = p ? NULL : g_oom_hook;
  rustauto_spin_unlock_irqrestore(&g_heap_lock, irq_state);
  if (!p) {
    errno = ENOMEM;
    if (hook)
      hook(size, 8u);
  }
  return p;
}

void *memalign(size_t alignment, size_t size) {
  if (!is_power_of_two(alignment)) {
    errno = EINVAL;
    return NULL;
  }
  if (size == 0u)
    return NULL;
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_heap_lock);
  void *p = memalign_unlocked(alignment, size);
  rustauto_oom_hook_t hook = p ? NULL : g_oom_hook;
  rustauto_spin_unlock_irqrestore(&g_heap_lock, irq_state);
  if (!p) {
    errno = ENOMEM;
    if (hook)
      hook(size, alignment);
  }
  return p;
}

void *aligned_alloc(size_t alignment, size_t size) {
  if (!is_power_of_two(alignment)) {
    errno = EINVAL;
    return NULL;
  }
  if ((size & (alignment - 1u)) != 0u) {
    errno = EINVAL;
    return NULL;
  }
  if (size == 0u)
    return NULL;
  return memalign(alignment, size);
}

void *calloc(size_t nmemb, size_t size) {
  if (nmemb == 0u || size == 0u)
    return NULL;
  if (nmemb > (size_t)-1 / size) {
    errno = ENOMEM;
    notify_oom(SIZE_MAX, 8u);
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
  g_heap_used_bytes -= HEAP_HDR_SIZE + sz;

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
    notify_oom(size, 8u);
    return NULL;
  }
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_heap_lock);
  HeapBlock *b = payload_to_block(ptr);
  size_t sz = block_size(b);
  if (sz >= need) {
    split_block(b, need);
    size_t new_sz = block_size(b);
    g_heap_used_bytes -= (sz - new_sz);
    rustauto_spin_unlock_irqrestore(&g_heap_lock, irq_state);
    return ptr;
  }
  HeapBlock *n = next_block(b);
  if (block_is_free(n) && sz + HEAP_HDR_SIZE + block_size(n) >= need) {
    free_list_remove(n);
    size_t combined = sz + HEAP_HDR_SIZE + block_size(n);
    b->size_flags = combined | (b->size_flags & HEAP_FLAG_PREV_FREE);
    split_block(b, need);
    size_t new_sz = block_size(b);
    g_heap_used_bytes += (new_sz - sz);
    if (g_heap_used_bytes > g_heap_peak_bytes)
      g_heap_peak_bytes = g_heap_used_bytes;
    rustauto_spin_unlock_irqrestore(&g_heap_lock, irq_state);
    return ptr;
  }
  void *np = malloc_unlocked(size);
  if (!np) {
    rustauto_oom_hook_t hook = g_oom_hook;
    rustauto_spin_unlock_irqrestore(&g_heap_lock, irq_state);
    errno = ENOMEM;
    if (hook)
      hook(size, 8u);
    return NULL;
  }
  rustauto_spin_unlock_irqrestore(&g_heap_lock, irq_state);
  memcpy(np, ptr, sz);
  free(ptr);
  return np;
}

static int clamp_size_to_int(size_t v) {
  return v > (size_t)INT_MAX ? INT_MAX : (int)v;
}

struct mallinfo2 mallinfo2(void) {
  struct mallinfo2 mi;
  memset(&mi, 0, sizeof(mi));
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_heap_lock);
  heap_init();
  mi.arena = g_heap_total_bytes;
  mi.ordblks = g_heap_free_blocks;
  mi.usmblks = g_heap_peak_bytes;
  mi.uordblks = g_heap_used_bytes;
  mi.fordblks = g_heap_total_bytes - g_heap_used_bytes;
  mi.keepcost = largest_free_block_unlocked();
  rustauto_spin_unlock_irqrestore(&g_heap_lock, irq_state);
  return mi;
}

struct mallinfo mallinfo(void) {
  struct mallinfo2 mi2 = mallinfo2();
  struct mallinfo mi;
  mi.arena = clamp_size_to_int(mi2.arena);
  mi.ordblks = clamp_size_to_int(mi2.ordblks);
  mi.smblks = 0;
  mi.hblks = 0;
  mi.hblkhd = 0;
  mi.usmblks = clamp_size_to_int(mi2.usmblks);
  mi.fsmblks = 0;
  mi.uordblks = clamp_size_to_int(mi2.uordblks);
  mi.fordblks = clamp_size_to_int(mi2.fordblks);
  mi.keepcost = clamp_size_to_int(mi2.keepcost);
  return mi;
}

void malloc_stats(void) {
  struct mallinfo2 mi = mallinfo2();
  fprintf(stderr,
          "max system bytes = %10zu\n"
          "system bytes     = %10zu\n"
          "in use bytes     = %10zu\n"
          "peak use bytes   = %10zu\n"
          "free blocks      = %10zu\n"
          "largest free     = %10zu\n",
          mi.arena, mi.arena, mi.uordblks, mi.usmblks,
          mi.ordblks, mi.keepcost);
}

size_t rustauto_heap_largest_free_block(void) {
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_heap_lock);
  size_t largest = largest_free_block_unlocked();
  rustauto_spin_unlock_irqrestore(&g_heap_lock, irq_state);
  return largest;
}

size_t rustauto_heap_peak_usage(void) {
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_heap_lock);
  heap_init();
  size_t peak = g_heap_peak_bytes;
  rustauto_spin_unlock_irqrestore(&g_heap_lock, irq_state);
  return peak;
}

rustauto_oom_hook_t rustauto_set_oom_hook(rustauto_oom_hook_t hook) {
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_heap_lock);
  rustauto_oom_hook_t prev = g_oom_hook;
  g_oom_hook = hook;
  rustauto_spin_unlock_irqrestore(&g_heap_lock, irq_state);
  return prev;
}

rustauto_oom_hook_t rustauto_get_oom_hook(void) {
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_heap_lock);
  rustauto_oom_hook_t hook = g_oom_hook;
  rustauto_spin_unlock_irqrestore(&g_heap_lock, irq_state);
  return hook;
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

intmax_t imaxabs(intmax_t j) { return j < 0 ? -j : j; }

imaxdiv_t imaxdiv(intmax_t numer, intmax_t denom) {
  imaxdiv_t r = {numer / denom, numer % denom};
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

static int strto_parse_prefix(const char *nptr, int *base_inout,
                              const char **out_start, int *out_neg) {
  int base = *base_inout;
  *out_neg = 0;
  if (base != 0 && (base < 2 || base > 36)) {
    errno = EINVAL;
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
  *out_neg = neg;
  if (base == 0) {
    if (*s == '0' && (s[1] == 'x' || s[1] == 'X') &&
        digit_val((unsigned char)s[2]) < 16) {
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
  *base_inout = base;
  *out_start = s;
  return 1;
}

#define DEFINE_STRTO_CORE(NAME, UINT_T)                                        \
  static UINT_T NAME(const char *nptr, char **endptr, int base,                \
                     UINT_T pos_limit, UINT_T neg_limit, int *out_neg,         \
                     int *out_overflow) {                                      \
    *out_neg = 0;                                                              \
    *out_overflow = 0;                                                         \
    const char *s = nptr;                                                      \
    if (!strto_parse_prefix(nptr, &base, &s, out_neg)) {                       \
      if (endptr)                                                              \
        *endptr = (char *)nptr;                                                \
      return (UINT_T)0;                                                        \
    }                                                                          \
    UINT_T ub = (UINT_T)base;                                                  \
    UINT_T limit = *out_neg ? neg_limit : pos_limit;                           \
    UINT_T cutoff;                                                             \
    UINT_T cutlim;                                                             \
    if (base == 10) {                                                          \
      cutoff = limit / (UINT_T)10;                                             \
      cutlim = limit % (UINT_T)10;                                             \
    } else if (base == 16) {                                                   \
      cutoff = limit >> 4;                                                     \
      cutlim = limit & (UINT_T)15;                                             \
    } else if (base == 8) {                                                    \
      cutoff = limit >> 3;                                                     \
      cutlim = limit & (UINT_T)7;                                              \
    } else {                                                                   \
      cutoff = limit / ub;                                                     \
      cutlim = limit % ub;                                                     \
    }                                                                          \
    UINT_T acc = (UINT_T)0;                                                    \
    int any = 0;                                                               \
    int overflow = 0;                                                          \
    for (;;) {                                                                 \
      int d = digit_val((unsigned char)*s);                                    \
      if (d >= base)                                                           \
        break;                                                                 \
      any = 1;                                                                 \
      if (overflow || acc > cutoff || (acc == cutoff && (UINT_T)d > cutlim))   \
        overflow = 1;                                                          \
      else                                                                     \
        acc = acc * ub + (UINT_T)d;                                            \
      ++s;                                                                     \
    }                                                                          \
    if (endptr)                                                                \
      *endptr = (char *)(any ? s : nptr);                                      \
    if (overflow) {                                                            \
      errno = ERANGE;                                                          \
      *out_overflow = 1;                                                       \
      return limit;                                                            \
    }                                                                          \
    return acc;                                                                \
  }

DEFINE_STRTO_CORE(strto_ull_core, unsigned long long)
DEFINE_STRTO_CORE(strto_ul_core, unsigned long)
#undef DEFINE_STRTO_CORE

unsigned long strtoul(const char *nptr, char **endptr, int base) {
  int neg = 0;
  int overflow = 0;
  unsigned long acc = strto_ul_core(
      nptr, endptr, base, ULONG_MAX, ULONG_MAX, &neg, &overflow);
  if (overflow)
    return ULONG_MAX;
  return neg ? (0UL - acc) : acc;
}

long strtol(const char *nptr, char **endptr, int base) {
  int neg = 0;
  int overflow = 0;
  unsigned long pos_limit = (unsigned long)LONG_MAX;
  unsigned long neg_limit = pos_limit + 1UL;
  unsigned long acc = strto_ul_core(
      nptr, endptr, base, pos_limit, neg_limit, &neg, &overflow);
  if (overflow)
    return neg ? LONG_MIN : LONG_MAX;
  if (neg && acc == neg_limit)
    return LONG_MIN;
  return neg ? -(long)acc : (long)acc;
}

int atoi(const char *nptr) { return (int)strtol(nptr, NULL, 10); }
long atol(const char *nptr) { return strtol(nptr, NULL, 10); }
long long atoll(const char *nptr) { return strtoll(nptr, NULL, 10); }
double atof(const char *nptr) { return strtod(nptr, NULL); }

unsigned long long strtoull(const char *nptr, char **endptr, int base) {
  int neg = 0;
  int overflow = 0;
  unsigned long long acc = strto_ull_core(
      nptr, endptr, base, ULLONG_MAX, ULLONG_MAX, &neg, &overflow);
  if (overflow)
    return ULLONG_MAX;
  return neg ? (0ULL - acc) : acc;
}

long long strtoll(const char *nptr, char **endptr, int base) {
  int neg = 0;
  int overflow = 0;
  unsigned long long pos_limit = (unsigned long long)LLONG_MAX;
  unsigned long long neg_limit = pos_limit + 1ULL;
  unsigned long long acc = strto_ull_core(
      nptr, endptr, base, pos_limit, neg_limit, &neg, &overflow);
  if (overflow)
    return neg ? LLONG_MIN : LLONG_MAX;
  if (neg && acc == neg_limit)
    return LLONG_MIN;
  return neg ? -(long long)acc : (long long)acc;
}

_Static_assert(sizeof(intmax_t) == sizeof(long long) &&
                   INTMAX_MIN == LLONG_MIN && INTMAX_MAX == LLONG_MAX,
               "intmax_t must match long long bounds");
_Static_assert(sizeof(uintmax_t) == sizeof(unsigned long long) &&
                   UINTMAX_MAX == ULLONG_MAX,
               "uintmax_t must match unsigned long long bounds");

intmax_t strtoimax(const char *nptr, char **endptr, int base) {
  return (intmax_t)strtoll(nptr, endptr, base);
}

uintmax_t strtoumax(const char *nptr, char **endptr, int base) {
  return (uintmax_t)strtoull(nptr, endptr, base);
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
  const char *end = s;
  double val = 0.0;
  unsigned int range_flags = 0u;
  if (!__rustauto_parse_decimal_double(s, SIZE_MAX, &end, &val, &range_flags)) {
    if (endptr)
      *endptr = (char *)nptr;
    return 0.0;
  }
  if (endptr)
    *endptr = (char *)end;
  if (range_flags != 0u)
    errno = ERANGE;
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

static RUSTAUTO_SHARED_DATA uint64_t g_rand_state = 1ULL;
static RUSTAUTO_SHARED_BSS rustauto_spinlock_t g_rand_lock = RUSTAUTO_SPINLOCK_INIT;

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
