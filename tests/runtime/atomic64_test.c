/* Host unit tests for runtime/c/src/atomic64.c:
 * - Exercises all 9 weak __atomic_*_8 libcalls directly
 * - Verifies IRQ save/restore symmetry via RUSTAUTO_LOCK_TEST_HOOKS
 * - Exercises multi-threaded contention across hashed lock buckets */

#include <assert.h>
#include <pthread.h>
#include <stdbool.h>
#include <stdint.h>

extern uint64_t __atomic_load_8(const volatile uint64_t *ptr, int memorder);
extern void __atomic_store_8(volatile uint64_t *ptr, uint64_t val, int memorder);
extern uint64_t __atomic_exchange_8(volatile uint64_t *ptr, uint64_t val,
                                    int memorder);
extern bool __atomic_compare_exchange_8(volatile uint64_t *ptr,
                                        uint64_t *expected, uint64_t desired,
                                        int success_memorder,
                                        int failure_memorder);
extern uint64_t __atomic_fetch_add_8(volatile uint64_t *ptr, uint64_t val,
                                     int memorder);
extern uint64_t __atomic_fetch_sub_8(volatile uint64_t *ptr, uint64_t val,
                                     int memorder);
extern uint64_t __atomic_fetch_and_8(volatile uint64_t *ptr, uint64_t val,
                                     int memorder);
extern uint64_t __atomic_fetch_or_8(volatile uint64_t *ptr, uint64_t val,
                                    int memorder);
extern uint64_t __atomic_fetch_xor_8(volatile uint64_t *ptr, uint64_t val,
                                     int memorder);

static uint32_t g_irq_saves = 0u;
static uint32_t g_irq_restores = 0u;

uint32_t rustauto_test_irq_disable_save(void) {
  __atomic_fetch_add(&g_irq_saves, 1u, __ATOMIC_RELAXED);
  return 0xA5A5u;
}

void rustauto_test_irq_restore(uint32_t state) {
  assert(state == 0xA5A5u);
  __atomic_fetch_add(&g_irq_restores, 1u, __ATOMIC_RELAXED);
}

static volatile uint64_t g_shared_counter = 0x00000000FFFFF000ULL;

static void *worker_add(void *arg) {
  (void)arg;
  for (uint32_t i = 0u; i < 10000u; ++i) {
    (void)__atomic_fetch_add_8(&g_shared_counter, 1ULL, __ATOMIC_SEQ_CST);
  }
  return NULL;
}

int main(void) {
  volatile uint64_t val = 0ULL;

  __atomic_store_8(&val, 0x0123456789ABCDEFULL, __ATOMIC_SEQ_CST);
  assert(__atomic_load_8(&val, __ATOMIC_SEQ_CST) == 0x0123456789ABCDEFULL);

  assert(__atomic_exchange_8(&val, 0x00000000FFFFFFFEULL, __ATOMIC_ACQ_REL) ==
         0x0123456789ABCDEFULL);
  assert(__atomic_load_8(&val, __ATOMIC_ACQUIRE) == 0x00000000FFFFFFFEULL);

  /* 32-bit carry and borrow */
  assert(__atomic_fetch_add_8(&val, 5ULL, __ATOMIC_SEQ_CST) ==
         0x00000000FFFFFFFEULL);
  assert(__atomic_load_8(&val, __ATOMIC_RELAXED) == 0x0000000100000003ULL);
  assert(__atomic_fetch_sub_8(&val, 4ULL, __ATOMIC_SEQ_CST) ==
         0x0000000100000003ULL);
  assert(__atomic_load_8(&val, __ATOMIC_RELAXED) == 0x00000000FFFFFFFFULL);

  /* Compare-exchange mismatch and match */
  uint64_t expected = 0x1234ULL;
  assert(!__atomic_compare_exchange_8(&val, &expected, 0x9999ULL,
                                      __ATOMIC_SEQ_CST, __ATOMIC_ACQUIRE));
  assert(expected == 0x00000000FFFFFFFFULL);
  assert(__atomic_compare_exchange_8(&val, &expected, 0xF0F0000000000F0FULL,
                                     __ATOMIC_SEQ_CST, __ATOMIC_ACQUIRE));
  assert(__atomic_load_8(&val, __ATOMIC_SEQ_CST) == 0xF0F0000000000F0FULL);

  /* Bitwise fetch ops */
  assert(__atomic_fetch_or_8(&val, 0x0000AAAA00000001ULL, __ATOMIC_SEQ_CST) ==
         0xF0F0000000000F0FULL);
  assert(__atomic_fetch_and_8(&val, 0x00FFFFFF0000FFFFULL, __ATOMIC_SEQ_CST) ==
         0xF0F0AAAA00000F0FULL);
  assert(__atomic_fetch_xor_8(&val, 0x00000000000000FFULL, __ATOMIC_SEQ_CST) ==
         0x00F0AAAA00000F0FULL);
  assert(__atomic_load_8(&val, __ATOMIC_SEQ_CST) == 0x00F0AAAA00000FF0ULL);

  /* Verify IRQ save/restore symmetry on single-threaded ops */
  assert(g_irq_saves > 0u);
  assert(g_irq_saves == g_irq_restores);

  /* Multi-threaded contention across 32-bit carry boundary */
  pthread_t threads[4];
  for (int i = 0; i < 4; ++i) {
    assert(pthread_create(&threads[i], NULL, worker_add, NULL) == 0);
  }
  for (int i = 0; i < 4; ++i) {
    assert(pthread_join(threads[i], NULL) == 0);
  }
  assert(__atomic_load_8(&g_shared_counter, __ATOMIC_SEQ_CST) ==
         0x00000000FFFFF000ULL + 40000ULL);
  assert(g_irq_saves == g_irq_restores);

  return 0;
}
