#include <errno.h>
#include <malloc.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Contiguous 64 KiB static heap backing __HEAP_BEGIN .. __HEAP_END. */
__asm__(
    ".bss\n"
    ".balign 16\n"
    ".globl __HEAP_BEGIN\n"
    "__HEAP_BEGIN:\n"
    ".space 65536\n"
    ".globl __HEAP_END\n"
    "__HEAP_END:\n"
    ".previous\n");

static int fail(int code) { return code; }

static size_t g_oom_calls = 0u;
static size_t g_oom_last_size = 0u;
static size_t g_oom_last_align = 0u;
static size_t g_oom_observed_largest = 0u;
static size_t g_oom_observed_arena = 0u;

static void test_oom_hook(size_t requested_size, size_t alignment) {
  ++g_oom_calls;
  g_oom_last_size = requested_size;
  g_oom_last_align = alignment;
  /* Must not deadlock: hook is invoked outside g_heap_lock. */
  struct mallinfo2 mi = mallinfo2();
  g_oom_observed_arena = mi.arena;
  g_oom_observed_largest = rustauto_heap_largest_free_block();
}

static int check_mallinfo_invariants(const struct mallinfo2 *mi2) {
  if (mi2->arena == 0u)
    return 0;
  if (mi2->uordblks + mi2->fordblks != mi2->arena)
    return 0;
  if (mi2->usmblks < mi2->uordblks)
    return 0;
  if (mi2->keepcost > mi2->fordblks)
    return 0;
  if (rustauto_heap_peak_usage() != mi2->usmblks)
    return 0;
  if (rustauto_heap_largest_free_block() != mi2->keepcost)
    return 0;
  struct mallinfo mi = mallinfo();
  if ((size_t)mi.arena != mi2->arena ||
      (size_t)mi.ordblks != mi2->ordblks ||
      (size_t)mi.usmblks != mi2->usmblks ||
      (size_t)mi.uordblks != mi2->uordblks ||
      (size_t)mi.fordblks != mi2->fordblks ||
      (size_t)mi.keepcost != mi2->keepcost)
    return 0;
  return 1;
}

int main(void) {
  /* Initial empty heap telemetry */
  struct mallinfo2 mi0 = mallinfo2();
  if (!check_mallinfo_invariants(&mi0))
    return fail(1);
  if (mi0.uordblks != 0u || mi0.usmblks != 0u || mi0.ordblks != 1u)
    return fail(2);
  size_t initial_largest = mi0.keepcost;
  if (initial_largest == 0u || initial_largest >= mi0.arena)
    return fail(3);

  /* Invalid alignments rejected with EINVAL (and no OOM hook call) */
  rustauto_set_oom_hook(test_oom_hook);
  if (rustauto_get_oom_hook() != test_oom_hook)
    return fail(4);

  const size_t bad_aligns[] = {0u, 3u, 6u, 12u, 24u, 48u, 96u, 100u};
  for (size_t i = 0u; i < sizeof(bad_aligns) / sizeof(bad_aligns[0]); ++i) {
    errno = 0;
    if (aligned_alloc(bad_aligns[i], 64u) != NULL || errno != EINVAL)
      return fail(5);
    errno = 0;
    if (memalign(bad_aligns[i], 64u) != NULL || errno != EINVAL)
      return fail(6);
  }
  if (g_oom_calls != 0u)
    return fail(7);

  /* aligned_alloc rejects non-multiple sizes with EINVAL */
  errno = 0;
  if (aligned_alloc(32u, 40u) != NULL || errno != EINVAL)
    return fail(8);
  errno = 0;
  if (aligned_alloc(64u, 1u) != NULL || errno != EINVAL)
    return fail(9);
  if (g_oom_calls != 0u)
    return fail(10);

  /* Zero size preserves errno and does not trigger OOM hook */
  errno = EBUSY;
  if (aligned_alloc(64u, 0u) != NULL || errno != EBUSY)
    return fail(11);
  errno = EBUSY;
  if (memalign(64u, 0u) != NULL || errno != EBUSY)
    return fail(12);
  if (g_oom_calls != 0u)
    return fail(13);

  /* Overflow in aligned size arithmetic rejected with ENOMEM */
  errno = 0;
  if (aligned_alloc(64u, SIZE_MAX & ~(size_t)63u) != NULL || errno != ENOMEM)
    return fail(14);
  errno = 0;
  if (memalign(64u, SIZE_MAX - 16u) != NULL || errno != ENOMEM)
    return fail(15);
  if (g_oom_calls != 2u)
    return fail(16);

  /* Aligned allocations across powers of two, including unaligned leading prefix split */
  void *nudger = malloc(16u);
  if (!nudger)
    return fail(17);

  const size_t alignments[] = {1u, 2u, 4u, 8u, 16u, 32u, 64u, 128u, 256u, 512u, 1024u, 4096u};
  const size_t n_al = sizeof(alignments) / sizeof(alignments[0]);
  void *ptrs[12];
  for (size_t i = 0u; i < n_al; ++i) {
    size_t al = alignments[i];
    size_t sz = al < 32u ? 32u : al;
    ptrs[i] = aligned_alloc(al, sz);
    if (!ptrs[i])
      return fail(18);
    if (((uintptr_t)ptrs[i] & (al - 1u)) != 0u)
      return fail(19);
    memset(ptrs[i], (int)(0xA0u + i), sz);
  }

  /* Verify memalign accepts non-multiple sizes */
  void *ma = memalign(128u, 19u);
  if (!ma || ((uintptr_t)ma & 127u) != 0u)
    return fail(20);
  memset(ma, 0x5Au, 19u);

  struct mallinfo2 mi_busy = mallinfo2();
  if (!check_mallinfo_invariants(&mi_busy))
    return fail(21);
  if (mi_busy.uordblks == 0u || mi_busy.usmblks < mi_busy.uordblks)
    return fail(22);
  size_t peak_so_far = mi_busy.usmblks;

  /* Verify data integrity across all aligned blocks */
  for (size_t i = 0u; i < n_al; ++i) {
    size_t al = alignments[i];
    size_t sz = al < 32u ? 32u : al;
    const unsigned char *p = (const unsigned char *)ptrs[i];
    for (size_t j = 0u; j < sz; ++j) {
      if (p[j] != (unsigned char)(0xA0u + i))
        return fail(23);
    }
  }
  for (size_t j = 0u; j < 19u; ++j) {
    if (((const unsigned char *)ma)[j] != 0x5Au)
      return fail(24);
  }

  /* Test realloc on an aligned block */
  void *ma_grown = realloc(ma, 200u);
  if (!ma_grown)
    return fail(25);
  for (size_t j = 0u; j < 19u; ++j) {
    if (((const unsigned char *)ma_grown)[j] != 0x5Au)
      return fail(26);
  }
  free(ma_grown);

  /* Free all aligned blocks and nudger: verify full coalescing back to 1 block */
  for (size_t i = 0u; i < n_al; ++i)
    free(ptrs[i]);
  free(nudger);

  struct mallinfo2 mi_after = mallinfo2();
  if (!check_mallinfo_invariants(&mi_after))
    return fail(27);
  if (mi_after.uordblks != 0u || mi_after.ordblks != 1u ||
      mi_after.keepcost != initial_largest)
    return fail(28);
  if (mi_after.usmblks < peak_so_far)
    return fail(29);

  /* Trigger OOM on malloc & aligned_alloc and verify hook runs outside lock */
  g_oom_calls = 0u;
  g_oom_observed_arena = 0u;
  g_oom_observed_largest = 0u;
  errno = 0;
  if (malloc(128u * 1024u) != NULL || errno != ENOMEM)
    return fail(30);
  if (g_oom_calls != 1u || g_oom_last_size != 128u * 1024u ||
      g_oom_last_align != 8u || g_oom_observed_arena != mi0.arena ||
      g_oom_observed_largest != initial_largest)
    return fail(31);

  errno = 0;
  if (aligned_alloc(256u, 128u * 1024u) != NULL || errno != ENOMEM)
    return fail(32);
  if (g_oom_calls != 2u || g_oom_last_size != 128u * 1024u ||
      g_oom_last_align != 256u)
    return fail(33);

  /* Unregister OOM hook */
  if (rustauto_set_oom_hook(NULL) != test_oom_hook)
    return fail(34);
  if (rustauto_get_oom_hook() != NULL)
    return fail(35);

  /* Fragmented start_bin (> HEAP_SAME_BIN_PROBE unaligned nodes) + guaranteed bin */
  {
    void *slots[16];
    void *guards[16];
    for (size_t i = 0u; i < 16u; ++i) {
      slots[i] = malloc(64u);
      guards[i] = malloc(32u);
      if (!slots[i] || !guards[i])
        return fail(36);
      memset(guards[i], (int)(0x30u + i), 32u);
    }
    for (size_t i = 0u; i < 16u; ++i) {
      if (((uintptr_t)slots[i] & 63u) != 0u) {
        free(slots[i]);
        slots[i] = NULL;
      }
    }
    void *aa = aligned_alloc(64u, 64u);
    void *ma = memalign(128u, 48u);
    if (!aa || ((uintptr_t)aa & 63u) != 0u || !ma ||
        ((uintptr_t)ma & 127u) != 0u)
      return fail(37);
    memset(aa, 0x61, 64u);
    memset(ma, 0x62, 48u);
    free(ma);
    free(aa);
    for (size_t i = 0u; i < 16u; ++i) {
      if (slots[i])
        free(slots[i]);
      const unsigned char *g = (const unsigned char *)guards[i];
      for (size_t j = 0u; j < 32u; ++j) {
        if (g[j] != (unsigned char)(0x30u + i))
          return fail(38);
      }
      free(guards[i]);
    }
    struct mallinfo2 mi_frag = mallinfo2();
    if (!check_mallinfo_invariants(&mi_frag) || mi_frag.uordblks != 0u ||
        mi_frag.ordblks != 1u || mi_frag.keepcost != initial_largest)
      return fail(39);
  }

  /* Near-OOM fallback: fitting block buried > HEAP_SAME_BIN_PROBE deep in start_bin */
  {
    void *cand = aligned_alloc(128u, 128u);
    void *cand_guard = malloc(16u);
    if (!cand || ((uintptr_t)cand & 127u) != 0u || !cand_guard)
      return fail(40);

    void *decoys[16];
    void *dguards[16];
    for (size_t i = 0u; i < 16u; ++i) {
      decoys[i] = malloc(128u);
      dguards[i] = malloc(16u);
      if (!decoys[i] || !dguards[i])
        return fail(41);
    }

    /* Drain all blocks >= 256 B so fit_bin and guaranteed_bin are empty. */
    void *drain[256];
    size_t n_drain = 0u;
    while (n_drain < 256u) {
      void *blk = malloc(256u);
      if (!blk)
        break;
      drain[n_drain++] = blk;
    }

    /* Bury aligned cand behind > HEAP_SAME_BIN_PROBE unaligned 128 B blocks. */
    free(cand);
    for (size_t i = 0u; i < 16u; ++i) {
      if (((uintptr_t)decoys[i] & 127u) != 0u) {
        free(decoys[i]);
        decoys[i] = NULL;
      }
    }

    void *reused = aligned_alloc(128u, 128u);
    if (!reused || ((uintptr_t)reused & 127u) != 0u)
      return fail(42);
    memset(reused, 0x7E, 128u);

    free(reused);
    for (size_t i = 0u; i < n_drain; ++i)
      free(drain[i]);
    for (size_t i = 0u; i < 16u; ++i) {
      if (decoys[i])
        free(decoys[i]);
      free(dguards[i]);
    }
    free(cand_guard);

    struct mallinfo2 mi_oom = mallinfo2();
    if (!check_mallinfo_invariants(&mi_oom) || mi_oom.uordblks != 0u ||
        mi_oom.ordblks != 1u || mi_oom.keepcost != initial_largest)
      return fail(43);
  }

  /* Exercise malloc_stats (writes summary to stderr) */
  malloc_stats();

  return 0;
}
