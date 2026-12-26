#include <assert.h>
#include <errno.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Contiguous 8 MiB static heap backing __HEAP_BEGIN .. __HEAP_END. */
__asm__(
    ".bss\n"
    ".balign 16\n"
    ".globl __HEAP_BEGIN\n"
    "__HEAP_BEGIN:\n"
    ".space 8388608\n"
    ".globl __HEAP_END\n"
    "__HEAP_END:\n"
    ".previous\n");

/* Symbols provided by runtime/c/src/stdlib.c compiled with ra_* prefixes. */
extern void *ra_malloc(size_t size);
extern void *ra_calloc(size_t nmemb, size_t size);
extern void *ra_realloc(void *ptr, size_t size);
extern void ra_free(void *ptr);

static void fill_pattern(uint8_t *p, size_t n, uint8_t seed) {
  for (size_t i = 0; i < n; ++i)
    p[i] = (uint8_t)(seed + (uint8_t)(i * 17u));
}

static int check_pattern(const uint8_t *p, size_t n, uint8_t seed) {
  for (size_t i = 0; i < n; ++i) {
    if (p[i] != (uint8_t)(seed + (uint8_t)(i * 17u)))
      return 0;
  }
  return 1;
}

static void test_realloc_contracts_single_threaded(void) {
  /* ptr == NULL delegates to malloc. */
  uint8_t *p = (uint8_t *)ra_realloc(NULL, 128u);
  assert(p != NULL);
  assert(((uintptr_t)p & 7u) == 0u);
  fill_pattern(p, 128u, 0x11u);
  assert(check_pattern(p, 128u, 0x11u));

  /* In-place shrink preserves prefix. */
  uint8_t *shrunk = (uint8_t *)ra_realloc(p, 64u);
  assert(shrunk == p);
  assert(check_pattern(shrunk, 64u, 0x11u));

  /* In-place forward coalescing with freed successor. */
  uint8_t *mid = (uint8_t *)ra_malloc(256u);
  uint8_t *guard = (uint8_t *)ra_malloc(64u);
  assert(mid != NULL && guard != NULL);
  fill_pattern(guard, 64u, 0x22u);
  ra_free(mid);
  uint8_t *grown_inplace = (uint8_t *)ra_realloc(shrunk, 112u);
  assert(grown_inplace == shrunk);
  assert(check_pattern(grown_inplace, 64u, 0x11u));
  assert(check_pattern(guard, 64u, 0x22u));

  /* Forced relocation: allocate a blocker right after grown_inplace. */
  uint8_t *blocker = (uint8_t *)ra_malloc(64u);
  assert(blocker != NULL);
  fill_pattern(blocker, 64u, 0x44u);
  uint8_t *reloc = (uint8_t *)ra_realloc(grown_inplace, 65536u);
  assert(reloc != NULL);
  assert(reloc != grown_inplace);
  assert(((uintptr_t)reloc & 7u) == 0u);
  assert(check_pattern(reloc, 64u, 0x11u));
  assert(check_pattern(guard, 64u, 0x22u));
  assert(check_pattern(blocker, 64u, 0x44u));

  /* OOM preserves original pointer, payload, and sets errno = ENOMEM. */
  fill_pattern(reloc, 65536u, 0x33u);
  errno = 0;
  assert(ra_realloc(reloc, (size_t)32u * 1024u * 1024u) == NULL);
  assert(errno == ENOMEM);
  assert(check_pattern(reloc, 65536u, 0x33u));

  errno = 0;
  assert(ra_realloc(reloc, SIZE_MAX) == NULL);
  assert(errno == ENOMEM);
  assert(check_pattern(reloc, 65536u, 0x33u));

  /* realloc(ptr, 0) frees and returns NULL. */
  assert(ra_realloc(reloc, 0u) == NULL);
  ra_free(blocker);
  ra_free(guard);
}

static atomic_int g_workers_stop;
static atomic_uint_fast64_t g_worker_ops;
static atomic_uint_fast64_t g_relocations;

typedef struct {
  uint8_t seed;
  size_t iterations;
} ReallocWorkerArg;

static void *large_realloc_worker(void *arg) {
  const ReallocWorkerArg *cfg = (const ReallocWorkerArg *)arg;
  const size_t sizes[] = {65536u, 131072u, 262144u, 98304u, 196608u};
  const size_t n_sizes = sizeof(sizes) / sizeof(sizes[0]);

  size_t cur_sz = sizes[0];
  uint8_t *buf = (uint8_t *)ra_malloc(cur_sz);
  assert(buf != NULL);
  uint8_t seed = cfg->seed;
  fill_pattern(buf, cur_sz, seed);

  for (size_t it = 0; it < cfg->iterations; ++it) {
    /* Place a guard block so growth frequently takes the unlocked-memcpy path. */
    uint8_t *guard = (uint8_t *)ra_malloc(cur_sz);
    assert(guard != NULL);
    fill_pattern(guard, 64u, (uint8_t)(seed ^ 0xA5u));

    size_t next_sz = sizes[(it + 1u) % n_sizes];
    uint8_t *next = (uint8_t *)ra_realloc(buf, next_sz);
    assert(next != NULL);
    assert(((uintptr_t)next & 7u) == 0u);
    if (next != buf)
      atomic_fetch_add_explicit(&g_relocations, 1u, memory_order_relaxed);

    size_t preserved = cur_sz < next_sz ? cur_sz : next_sz;
    assert(check_pattern(next, preserved, seed));
    assert(check_pattern(guard, 64u, (uint8_t)(seed ^ 0xA5u)));

    /* Periodically verify OOM failure under contention leaves block intact. */
    if ((it & 7u) == 0u) {
      errno = 0;
      assert(ra_realloc(next, (size_t)64u * 1024u * 1024u) == NULL);
      assert(errno == ENOMEM);
      assert(check_pattern(next, preserved, seed));
    }

    seed = (uint8_t)(seed + 3u);
    fill_pattern(next, next_sz, seed);
    ra_free(guard);

    buf = next;
    cur_sz = next_sz;
  }

  assert(check_pattern(buf, cur_sz, seed));
  ra_free(buf);
  return NULL;
}

static void *small_alloc_worker(void *arg) {
  uint8_t seed_base = *(const uint8_t *)arg;
  const size_t sizes[] = {16u, 32u, 64u, 128u, 256u, 512u, 1024u, 4096u};
  const size_t n_sizes = sizeof(sizes) / sizeof(sizes[0]);
  uint8_t *slots[8] = {0};
  size_t slot_sz[8] = {0};
  uint8_t slot_seed[8] = {0};

  uint64_t ops = 0u;
  while (!atomic_load_explicit(&g_workers_stop, memory_order_relaxed)) {
    size_t idx = (size_t)(ops & 7u);
    if (slots[idx]) {
      assert(check_pattern(slots[idx], slot_sz[idx], slot_seed[idx]));
      ra_free(slots[idx]);
      slots[idx] = NULL;
    }
    size_t sz = sizes[(ops + seed_base) % n_sizes];
    uint8_t *p = (ops & 3u) == 0u ? (uint8_t *)ra_calloc(1u, sz)
                                  : (uint8_t *)ra_malloc(sz);
    assert(p != NULL);
    assert(((uintptr_t)p & 7u) == 0u);
    if ((ops & 3u) == 0u) {
      for (size_t i = 0; i < sz; ++i)
        assert(p[i] == 0u);
    }
    uint8_t s = (uint8_t)(seed_base + (uint8_t)ops);
    fill_pattern(p, sz, s);
    slots[idx] = p;
    slot_sz[idx] = sz;
    slot_seed[idx] = s;
    ++ops;
  }

  for (size_t i = 0; i < 8u; ++i) {
    if (slots[i]) {
      assert(check_pattern(slots[i], slot_sz[i], slot_seed[i]));
      ra_free(slots[i]);
    }
  }
  atomic_fetch_add(&g_worker_ops, ops);
  return NULL;
}

static void test_concurrent_realloc_and_alloc(void) {
  atomic_store(&g_workers_stop, 0);
  atomic_store(&g_worker_ops, 0u);
  atomic_store(&g_relocations, 0u);

  pthread_t small_threads[2];
  uint8_t small_seeds[2] = {0x40u, 0x80u};
  for (size_t i = 0; i < 2u; ++i)
    assert(pthread_create(&small_threads[i], NULL, small_alloc_worker,
                          &small_seeds[i]) == 0);

  pthread_t realloc_threads[2];
  ReallocWorkerArg realloc_args[2] = {
      {.seed = 0x10u, .iterations = 40u},
      {.seed = 0x90u, .iterations = 40u},
  };
  for (size_t i = 0; i < 2u; ++i)
    assert(pthread_create(&realloc_threads[i], NULL, large_realloc_worker,
                          &realloc_args[i]) == 0);

  for (size_t i = 0; i < 2u; ++i)
    assert(pthread_join(realloc_threads[i], NULL) == 0);

  atomic_store(&g_workers_stop, 1);
  for (size_t i = 0; i < 2u; ++i)
    assert(pthread_join(small_threads[i], NULL) == 0);

  assert(atomic_load(&g_worker_ops) > 0u);
  assert(atomic_load(&g_relocations) > 0u);

  /* Verify heap coalesced cleanly after all threads released their blocks. */
  void *big = ra_malloc(6u * 1024u * 1024u);
  assert(big != NULL);
  ra_free(big);
}

int main(void) {
  test_realloc_contracts_single_threaded();
  test_concurrent_realloc_and_alloc();
  printf("stdlib_realloc_concurrency_test: PASS\n");
  return 0;
}
