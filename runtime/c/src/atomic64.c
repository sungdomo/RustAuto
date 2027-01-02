/* Multi-core and ISR-safe 64-bit atomic runtime libcalls for 32-bit targets
 * (max_atomic_width = 32: TriCore tc162/tc18, RH850 g3m/g4mh/ccrh).
 *
 * Uses a 16-bucket address-hashed spinlock table placed in RUSTAUTO_SHARED_BSS
 * (.shared_bss in Cluster RAM on RH850) with local IRQ save/disable so 64-bit
 * atomics never deadlock with ISRs or tear across cores.
 *
 * All 9 symbols are marked weak so Rust firmware linking crates/rustauto-atomic64
 * can override libc.a cleanly without duplicate-symbol errors. */

#include "rustauto_lock.h"
#include <stdbool.h>
#include <stdint.h>

#define RUSTAUTO_ATOMIC64_BUCKETS 16u

static RUSTAUTO_SHARED_BSS rustauto_spinlock_t
    g_atomic64_locks[RUSTAUTO_ATOMIC64_BUCKETS];

static inline rustauto_spinlock_t *atomic64_bucket(const volatile void *ptr) {
  return &g_atomic64_locks[((uintptr_t)ptr >> 3) &
                           (RUSTAUTO_ATOMIC64_BUCKETS - 1u)];
}

__attribute__((weak)) uint64_t
__atomic_load_8(const volatile uint64_t *ptr, int memorder) {
  (void)memorder;
  rustauto_spinlock_t *lock = atomic64_bucket(ptr);
  uint32_t irq_state = rustauto_spin_lock_irqsave(lock);
  uint64_t val = *ptr;
  rustauto_spin_unlock_irqrestore(lock, irq_state);
  return val;
}

__attribute__((weak)) void
__atomic_store_8(volatile uint64_t *ptr, uint64_t val, int memorder) {
  (void)memorder;
  rustauto_spinlock_t *lock = atomic64_bucket(ptr);
  uint32_t irq_state = rustauto_spin_lock_irqsave(lock);
  *ptr = val;
  rustauto_spin_unlock_irqrestore(lock, irq_state);
}

__attribute__((weak)) uint64_t
__atomic_exchange_8(volatile uint64_t *ptr, uint64_t val, int memorder) {
  (void)memorder;
  rustauto_spinlock_t *lock = atomic64_bucket(ptr);
  uint32_t irq_state = rustauto_spin_lock_irqsave(lock);
  uint64_t prev = *ptr;
  *ptr = val;
  rustauto_spin_unlock_irqrestore(lock, irq_state);
  return prev;
}

__attribute__((weak)) bool
__atomic_compare_exchange_8(volatile uint64_t *ptr, uint64_t *expected,
                            uint64_t desired, int success_memorder,
                            int failure_memorder) {
  (void)success_memorder;
  (void)failure_memorder;
  rustauto_spinlock_t *lock = atomic64_bucket(ptr);
  uint32_t irq_state = rustauto_spin_lock_irqsave(lock);
  uint64_t cur = *ptr;
  bool ok = (cur == *expected);
  if (ok) {
    *ptr = desired;
  } else {
    *expected = cur;
  }
  rustauto_spin_unlock_irqrestore(lock, irq_state);
  return ok;
}

__attribute__((weak)) uint64_t
__atomic_fetch_add_8(volatile uint64_t *ptr, uint64_t val, int memorder) {
  (void)memorder;
  rustauto_spinlock_t *lock = atomic64_bucket(ptr);
  uint32_t irq_state = rustauto_spin_lock_irqsave(lock);
  uint64_t prev = *ptr;
  *ptr = prev + val;
  rustauto_spin_unlock_irqrestore(lock, irq_state);
  return prev;
}

__attribute__((weak)) uint64_t
__atomic_fetch_sub_8(volatile uint64_t *ptr, uint64_t val, int memorder) {
  (void)memorder;
  rustauto_spinlock_t *lock = atomic64_bucket(ptr);
  uint32_t irq_state = rustauto_spin_lock_irqsave(lock);
  uint64_t prev = *ptr;
  *ptr = prev - val;
  rustauto_spin_unlock_irqrestore(lock, irq_state);
  return prev;
}

__attribute__((weak)) uint64_t
__atomic_fetch_and_8(volatile uint64_t *ptr, uint64_t val, int memorder) {
  (void)memorder;
  rustauto_spinlock_t *lock = atomic64_bucket(ptr);
  uint32_t irq_state = rustauto_spin_lock_irqsave(lock);
  uint64_t prev = *ptr;
  *ptr = prev & val;
  rustauto_spin_unlock_irqrestore(lock, irq_state);
  return prev;
}

__attribute__((weak)) uint64_t
__atomic_fetch_or_8(volatile uint64_t *ptr, uint64_t val, int memorder) {
  (void)memorder;
  rustauto_spinlock_t *lock = atomic64_bucket(ptr);
  uint32_t irq_state = rustauto_spin_lock_irqsave(lock);
  uint64_t prev = *ptr;
  *ptr = prev | val;
  rustauto_spin_unlock_irqrestore(lock, irq_state);
  return prev;
}

__attribute__((weak)) uint64_t
__atomic_fetch_xor_8(volatile uint64_t *ptr, uint64_t val, int memorder) {
  (void)memorder;
  rustauto_spinlock_t *lock = atomic64_bucket(ptr);
  uint32_t irq_state = rustauto_spin_lock_irqsave(lock);
  uint64_t prev = *ptr;
  *ptr = prev ^ val;
  rustauto_spin_unlock_irqrestore(lock, irq_state);
  return prev;
}
