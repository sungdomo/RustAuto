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
#include <stddef.h>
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

/* Weak generic size-parameterized atomic libcalls for non-power-of-two,
 * over-sized, or under-aligned _Atomic objects. Uses asm symbol labels so
 * Clang/GCC do not reject redeclaring the polymorphic __atomic_* builtins. */
__attribute__((weak)) void rustauto_atomic_load_generic(
    size_t size, const volatile void *src, void *dest, int memorder)
    __asm__("__atomic_load");
__attribute__((weak)) void rustauto_atomic_load_generic(
    size_t size, const volatile void *src, void *dest, int memorder) {
  (void)memorder;
  rustauto_spinlock_t *lock = atomic64_bucket(src);
  uint32_t irq_state = rustauto_spin_lock_irqsave(lock);
  uint8_t *d = (uint8_t *)dest;
  const volatile uint8_t *s = (const volatile uint8_t *)src;
  for (size_t i = 0u; i < size; ++i) {
    d[i] = s[i];
  }
  rustauto_spin_unlock_irqrestore(lock, irq_state);
}

__attribute__((weak)) void rustauto_atomic_store_generic(
    size_t size, volatile void *dest, const void *src, int memorder)
    __asm__("__atomic_store");
__attribute__((weak)) void rustauto_atomic_store_generic(
    size_t size, volatile void *dest, const void *src, int memorder) {
  (void)memorder;
  rustauto_spinlock_t *lock = atomic64_bucket(dest);
  uint32_t irq_state = rustauto_spin_lock_irqsave(lock);
  volatile uint8_t *d = (volatile uint8_t *)dest;
  const uint8_t *s = (const uint8_t *)src;
  for (size_t i = 0u; i < size; ++i) {
    d[i] = s[i];
  }
  rustauto_spin_unlock_irqrestore(lock, irq_state);
}

__attribute__((weak)) void rustauto_atomic_exchange_generic(
    size_t size, volatile void *dest, const void *val, void *ret, int memorder)
    __asm__("__atomic_exchange");
__attribute__((weak)) void rustauto_atomic_exchange_generic(
    size_t size, volatile void *dest, const void *val, void *ret, int memorder) {
  (void)memorder;
  rustauto_spinlock_t *lock = atomic64_bucket(dest);
  uint32_t irq_state = rustauto_spin_lock_irqsave(lock);
  volatile uint8_t *d = (volatile uint8_t *)dest;
  const uint8_t *v = (const uint8_t *)val;
  uint8_t *r = (uint8_t *)ret;
  for (size_t i = 0u; i < size; ++i) {
    uint8_t new_b = v[i];
    uint8_t old_b = d[i];
    d[i] = new_b;
    r[i] = old_b;
  }
  rustauto_spin_unlock_irqrestore(lock, irq_state);
}

__attribute__((weak)) bool rustauto_atomic_compare_exchange_generic(
    size_t size, volatile void *ptr, void *expected, const void *desired,
    int success_memorder, int failure_memorder)
    __asm__("__atomic_compare_exchange");
__attribute__((weak)) bool rustauto_atomic_compare_exchange_generic(
    size_t size, volatile void *ptr, void *expected, const void *desired,
    int success_memorder, int failure_memorder) {
  (void)success_memorder;
  (void)failure_memorder;
  rustauto_spinlock_t *lock = atomic64_bucket(ptr);
  uint32_t irq_state = rustauto_spin_lock_irqsave(lock);
  volatile uint8_t *p = (volatile uint8_t *)ptr;
  uint8_t *e = (uint8_t *)expected;
  const uint8_t *des = (const uint8_t *)desired;
  bool ok = true;
  for (size_t i = 0u; i < size; ++i) {
    if (p[i] != e[i]) {
      ok = false;
      break;
    }
  }
  if (ok) {
    for (size_t i = 0u; i < size; ++i) {
      p[i] = des[i];
    }
  } else {
    for (size_t i = 0u; i < size; ++i) {
      e[i] = p[i];
    }
  }
  rustauto_spin_unlock_irqrestore(lock, irq_state);
  return ok;
}
