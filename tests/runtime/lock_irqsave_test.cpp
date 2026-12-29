#include <assert.h>
#include <pthread.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

#define RUSTAUTO_LOCK_TEST_HOOKS 1
#include "rustauto_lock.h"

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

extern "C" {
extern void *ra_malloc(size_t size);
extern void *ra_realloc(void *ptr, size_t size);
extern void ra_free(void *ptr);
extern int _rustauto_putc(int c);
extern int _rustauto_getc(void);
extern int ra_cxa_guard_acquire(uint64_t *guard);
extern void ra_cxa_guard_release(uint64_t *guard);
extern void ra_cxa_guard_abort(uint64_t *guard);
extern int ra_cxa_atexit(void (*fn)(void *), void *arg, void *dso);
extern void ra_cxa_finalize(void *dso);
}

namespace std {
typedef void (*terminate_handler)();
terminate_handler set_terminate(terminate_handler handler) noexcept;
terminate_handler get_terminate() noexcept;
} // namespace std

static volatile uint32_t g_irq_enabled = 1u;
static volatile uint32_t g_save_count = 0u;
static volatile uint32_t g_restore_count = 0u;
static volatile uint32_t g_isr_pending = 0u;
static volatile uint32_t g_isr_ran = 0u;

static void simulated_isr(void) {
  /* Entered with local interrupts masked (g_irq_enabled == 0). */
  assert(__atomic_load_n(&g_irq_enabled, __ATOMIC_ACQUIRE) == 0u);
  void *p = ra_malloc(32u);
  assert(p != NULL);
  ra_free(p);
  assert(_rustauto_putc('I') == 'I');
  (void)std::get_terminate();
  /* Calling runtime locks inside an ISR must not spuriously re-enable IRQs. */
  assert(__atomic_load_n(&g_irq_enabled, __ATOMIC_ACQUIRE) == 0u);
  __atomic_fetch_add(&g_isr_ran, 1u, __ATOMIC_RELAXED);
}

extern "C" uint32_t rustauto_test_irq_disable_save(void) {
  uint32_t prev = __atomic_exchange_n(&g_irq_enabled, 0u, __ATOMIC_ACQ_REL);
  __atomic_fetch_add(&g_save_count, 1u, __ATOMIC_RELAXED);
  return prev;
}

extern "C" void rustauto_test_irq_restore(uint32_t state) {
  __atomic_fetch_add(&g_restore_count, 1u, __ATOMIC_RELAXED);
  if (state != 0u) {
    /* If an ISR became pending while interrupts were masked, deliver it now
     * that the spinlock has been released and IRQs are being unmasked. */
    if (__atomic_exchange_n(&g_isr_pending, 0u, __ATOMIC_ACQ_REL) != 0u) {
      simulated_isr();
    }
    __atomic_store_n(&g_irq_enabled, 1u, __ATOMIC_RELEASE);
  }
}

typedef struct {
  rustauto_spinlock_t *lock;
  volatile uint32_t lock_held;
  volatile uint32_t observed_masked_while_held;
} ContendArgs;

static void *contend_holder(void *arg) {
  ContendArgs *a = static_cast<ContendArgs *>(arg);
  rustauto_spin_lock(a->lock);
  __atomic_store_n(&a->lock_held, 1u, __ATOMIC_RELEASE);

  /* Wait until the main thread masks interrupts BEFORE spinning on a->lock. */
  while (__atomic_load_n(&g_irq_enabled, __ATOMIC_ACQUIRE) != 0u) {
    __asm__ volatile("" ::: "memory");
  }
  __atomic_store_n(&a->observed_masked_while_held, 1u, __ATOMIC_RELEASE);
  rustauto_spin_unlock(a->lock);
  return NULL;
}

static void test_irqsave_masks_before_spinning(void) {
  rustauto_spinlock_t lock = RUSTAUTO_SPINLOCK_INIT;
  ContendArgs args = {&lock, 0u, 0u};
  pthread_t th;

  __atomic_store_n(&g_irq_enabled, 1u, __ATOMIC_RELEASE);
  assert(pthread_create(&th, NULL, contend_holder, &args) == 0);
  while (__atomic_load_n(&args.lock_held, __ATOMIC_ACQUIRE) == 0u) {
    __asm__ volatile("" ::: "memory");
  }

  uint32_t before_saves = g_save_count;
  uint32_t before_restores = g_restore_count;
  uint32_t saved = rustauto_spin_lock_irqsave(&lock);
  assert(saved == 1u);
  assert(__atomic_load_n(&g_irq_enabled, __ATOMIC_ACQUIRE) == 0u);
  assert(__atomic_load_n(&args.observed_masked_while_held, __ATOMIC_ACQUIRE) == 1u);
  assert(g_save_count == before_saves + 1u);
  assert(g_restore_count == before_restores);

  rustauto_spin_unlock_irqrestore(&lock, saved);
  assert(__atomic_load_n(&g_irq_enabled, __ATOMIC_ACQUIRE) == 1u);
  assert(g_restore_count == before_restores + 1u);
  assert(pthread_join(th, NULL) == 0);
}

static void test_nested_disabled_state_preserved(void) {
  rustauto_spinlock_t lock = RUSTAUTO_SPINLOCK_INIT;
  __atomic_store_n(&g_irq_enabled, 0u, __ATOMIC_RELEASE);

  uint32_t saved = rustauto_spin_lock_irqsave(&lock);
  assert(saved == 0u);
  assert(__atomic_load_n(&g_irq_enabled, __ATOMIC_ACQUIRE) == 0u);

  rustauto_spin_unlock_irqrestore(&lock, saved);
  assert(__atomic_load_n(&g_irq_enabled, __ATOMIC_ACQUIRE) == 0u);

  __atomic_store_n(&g_irq_enabled, 1u, __ATOMIC_RELEASE);
}

static void dummy_term_handler(void) {}

static void dummy_atexit_cb(void *arg) {
  int *called = static_cast<int *>(arg);
  *called += 1;
}

static void verify_runtime_locks_with_irq_state(uint32_t initial_irq) {
  __atomic_store_n(&g_irq_enabled, initial_irq, __ATOMIC_RELEASE);

  /* 1. g_heap_lock: malloc / realloc / free */
  uint32_t s0 = g_save_count;
  uint32_t r0 = g_restore_count;
  void *p = ra_malloc(64u);
  assert(p != NULL);
  p = ra_realloc(p, 128u);
  assert(p != NULL);
  ra_free(p);
  assert(g_save_count >= s0 + 3u);
  assert(g_save_count - s0 == g_restore_count - r0);
  assert(__atomic_load_n(&g_irq_enabled, __ATOMIC_ACQUIRE) == initial_irq);

  /* 2. g_rtt_lock: _rustauto_putc and _rustauto_getc */
  s0 = g_save_count;
  r0 = g_restore_count;
  assert(_rustauto_putc('X') == 'X');
  assert(_rustauto_getc() == EOF);
  assert(g_save_count == s0 + 2u);
  assert(g_restore_count == r0 + 2u);
  assert(__atomic_load_n(&g_irq_enabled, __ATOMIC_ACQUIRE) == initial_irq);

  /* 3. g_term_lock: std::set_terminate / std::get_terminate */
  s0 = g_save_count;
  r0 = g_restore_count;
  (void)std::set_terminate(dummy_term_handler);
  assert(std::get_terminate() == dummy_term_handler);
  assert(g_save_count == s0 + 2u);
  assert(g_restore_count == r0 + 2u);
  assert(__atomic_load_n(&g_irq_enabled, __ATOMIC_ACQUIRE) == initial_irq);

  /* 4. g_guard_lock: __cxa_guard_acquire / abort / release */
  s0 = g_save_count;
  r0 = g_restore_count;
  uint64_t guard = 0u;
  assert(ra_cxa_guard_acquire(&guard) == 1);
  ra_cxa_guard_abort(&guard);
  assert(ra_cxa_guard_acquire(&guard) == 1);
  ra_cxa_guard_release(&guard);
  assert(ra_cxa_guard_acquire(&guard) == 0);
  assert(g_save_count == s0 + 4u);
  assert(g_restore_count == r0 + 4u);
  assert(__atomic_load_n(&g_irq_enabled, __ATOMIC_ACQUIRE) == initial_irq);

  /* 5. g_atexit_lock: __cxa_atexit / __cxa_finalize */
  s0 = g_save_count;
  r0 = g_restore_count;
  int dso_tag = 0;
  int cb_called = 0;
  assert(ra_cxa_atexit(dummy_atexit_cb, &cb_called, &dso_tag) == 0);
  ra_cxa_finalize(&dso_tag);
  assert(cb_called == 1);
  assert(g_save_count >= s0 + 2u);
  assert(g_save_count - s0 == g_restore_count - r0);
  assert(__atomic_load_n(&g_irq_enabled, __ATOMIC_ACQUIRE) == initial_irq);
}

static void test_isr_reentrancy_on_unlock(void) {
  __atomic_store_n(&g_irq_enabled, 1u, __ATOMIC_RELEASE);
  __atomic_store_n(&g_isr_ran, 0u, __ATOMIC_RELEASE);

  /* Pending ISR fires right as g_heap_lock unlocks and unmasks IRQs. */
  __atomic_store_n(&g_isr_pending, 1u, __ATOMIC_RELEASE);
  void *p = ra_malloc(48u);
  assert(p != NULL);
  assert(__atomic_load_n(&g_isr_ran, __ATOMIC_ACQUIRE) == 1u);
  assert(__atomic_load_n(&g_irq_enabled, __ATOMIC_ACQUIRE) == 1u);
  ra_free(p);

  /* Pending ISR fires right as g_rtt_lock unlocks and unmasks IRQs. */
  __atomic_store_n(&g_isr_pending, 1u, __ATOMIC_RELEASE);
  assert(_rustauto_putc('M') == 'M');
  assert(__atomic_load_n(&g_isr_ran, __ATOMIC_ACQUIRE) == 2u);
  assert(__atomic_load_n(&g_irq_enabled, __ATOMIC_ACQUIRE) == 1u);

  /* Pending ISR fires right as g_term_lock unlocks and unmasks IRQs. */
  __atomic_store_n(&g_isr_pending, 1u, __ATOMIC_RELEASE);
  (void)std::set_terminate(NULL);
  assert(__atomic_load_n(&g_isr_ran, __ATOMIC_ACQUIRE) == 3u);
  assert(__atomic_load_n(&g_irq_enabled, __ATOMIC_ACQUIRE) == 1u);
}

int main(void) {
  test_irqsave_masks_before_spinning();
  test_nested_disabled_state_preserved();
  verify_runtime_locks_with_irq_state(1u);
  verify_runtime_locks_with_irq_state(0u);
  test_isr_reentrancy_on_unlock();
  printf("lock_irqsave_test: PASS\n");
  return 0;
}
