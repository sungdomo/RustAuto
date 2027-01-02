/* Host unit tests for runtime/c/src/atomic64.c:
 * - Exercises all 9 weak __atomic_*_8 libcalls directly
 * - Verifies IRQ save/restore symmetry via RUSTAUTO_LOCK_TEST_HOOKS
 * - Exercises multi-threaded contention across hashed lock buckets */

#include <assert.h>
#include <pthread.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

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

extern void rustauto_atomic_load_generic(size_t size, const volatile void *src,
                                         void *dest, int memorder)
    __asm__("__atomic_load");
extern void rustauto_atomic_store_generic(size_t size, volatile void *dest,
                                          const void *src, int memorder)
    __asm__("__atomic_store");
extern void rustauto_atomic_exchange_generic(size_t size, volatile void *dest,
                                             const void *val, void *ret,
                                             int memorder)
    __asm__("__atomic_exchange");
extern bool rustauto_atomic_compare_exchange_generic(
    size_t size, volatile void *ptr, void *expected, const void *desired,
    int success_memorder, int failure_memorder)
    __asm__("__atomic_compare_exchange");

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

  /* Generic size-parameterized weak fallbacks:
   * 1) 4-byte-aligned 8-byte payload (unaligned relative to 8 bytes) */
  uint32_t unaligned_buf[3] = {0u, 0u, 0u};
  volatile void *unaligned_ptr = (volatile void *)&unaligned_buf[1];
  uint64_t src64 = 0x1122334455667788ULL;
  uint64_t dst64 = 0ULL;
  rustauto_atomic_store_generic(sizeof(src64), unaligned_ptr, &src64,
                                __ATOMIC_SEQ_CST);
  rustauto_atomic_load_generic(sizeof(dst64), unaligned_ptr, &dst64,
                               __ATOMIC_SEQ_CST);
  assert(dst64 == 0x1122334455667788ULL);

  uint64_t swap64 = 0xAABBCCDDEEFF0011ULL;
  uint64_t prev64 = 0ULL;
  rustauto_atomic_exchange_generic(sizeof(swap64), unaligned_ptr, &swap64,
                                   &prev64, __ATOMIC_ACQ_REL);
  assert(prev64 == 0x1122334455667788ULL);
  /* Verify val == ret aliasing works cleanly */
  uint64_t alias64 = 0x0102030405060708ULL;
  rustauto_atomic_exchange_generic(sizeof(alias64), unaligned_ptr, &alias64,
                                   &alias64, __ATOMIC_SEQ_CST);
  assert(alias64 == 0xAABBCCDDEEFF0011ULL);
  rustauto_atomic_load_generic(sizeof(dst64), unaligned_ptr, &dst64,
                               __ATOMIC_SEQ_CST);
  assert(dst64 == 0x0102030405060708ULL);

  uint64_t gen_exp = 0xDEADBEEFULL;
  uint64_t gen_des = 0xCAFEBABE12345678ULL;
  assert(!rustauto_atomic_compare_exchange_generic(
      sizeof(gen_exp), unaligned_ptr, &gen_exp, &gen_des, __ATOMIC_SEQ_CST,
      __ATOMIC_ACQUIRE));
  assert(gen_exp == 0x0102030405060708ULL);
  assert(rustauto_atomic_compare_exchange_generic(
      sizeof(gen_exp), unaligned_ptr, &gen_exp, &gen_des, __ATOMIC_SEQ_CST,
      __ATOMIC_ACQUIRE));
  rustauto_atomic_load_generic(sizeof(dst64), unaligned_ptr, &dst64,
                               __ATOMIC_SEQ_CST);
  assert(dst64 == 0xCAFEBABE12345678ULL);

  /* 2) Non-power-of-two 12-byte struct payload */
  struct Blob12 {
    uint32_t a;
    uint32_t b;
    uint32_t c;
  };
  volatile struct Blob12 blob = {0u, 0u, 0u};
  struct Blob12 in12 = {1u, 2u, 3u};
  struct Blob12 out12 = {0u, 0u, 0u};
  rustauto_atomic_store_generic(sizeof(in12), &blob, &in12, __ATOMIC_SEQ_CST);
  rustauto_atomic_load_generic(sizeof(out12), &blob, &out12, __ATOMIC_SEQ_CST);
  assert(memcmp(&in12, &out12, sizeof(in12)) == 0);

  struct Blob12 exp12 = {9u, 9u, 9u};
  struct Blob12 des12 = {4u, 5u, 6u};
  assert(!rustauto_atomic_compare_exchange_generic(
      sizeof(exp12), &blob, &exp12, &des12, __ATOMIC_SEQ_CST, __ATOMIC_RELAXED));
  assert(memcmp(&exp12, &in12, sizeof(in12)) == 0);
  assert(rustauto_atomic_compare_exchange_generic(
      sizeof(exp12), &blob, &exp12, &des12, __ATOMIC_SEQ_CST, __ATOMIC_RELAXED));
  rustauto_atomic_load_generic(sizeof(out12), &blob, &out12, __ATOMIC_SEQ_CST);
  assert(memcmp(&des12, &out12, sizeof(des12)) == 0);

  assert(g_irq_saves == g_irq_restores);

  return 0;
}
