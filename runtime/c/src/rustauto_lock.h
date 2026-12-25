#ifndef _RUSTAUTO_LOCK_H
#define _RUSTAUTO_LOCK_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
  uint32_t state;
} rustauto_spinlock_t;

#define RUSTAUTO_SPINLOCK_INIT { 0u }

static inline void rustauto_cpu_relax(void) {
#if defined(__x86_64__) || defined(__i386__)
  __asm__ volatile("pause" ::: "memory");
#elif defined(__aarch64__) || (defined(__arm__) && defined(__ARM_ARCH) && __ARM_ARCH >= 7)
  __asm__ volatile("yield" ::: "memory");
#else
  __asm__ volatile("" ::: "memory");
#endif
}

static inline void rustauto_spin_lock(rustauto_spinlock_t *l) {
  while (__atomic_exchange_n(&l->state, 1u, __ATOMIC_ACQUIRE) != 0u) {
    while (__atomic_load_n(&l->state, __ATOMIC_RELAXED) != 0u) {
      rustauto_cpu_relax();
    }
  }
}

static inline void rustauto_spin_unlock(rustauto_spinlock_t *l) {
  __atomic_store_n(&l->state, 0u, __ATOMIC_RELEASE);
}

#ifdef __cplusplus
}
#endif

#endif
