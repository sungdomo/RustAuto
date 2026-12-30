#ifndef _RUSTAUTO_LOCK_H
#define _RUSTAUTO_LOCK_H

#include <stdint.h>

#if defined(__TRICORE__)
#include "rustauto_tricore.h"
#elif defined(__RH850__)
#include "rustauto_rh850.h"
#endif

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
  uint32_t state;
} rustauto_spinlock_t;

#define RUSTAUTO_SPINLOCK_INIT { 0u }

/* On Renesas RH850/U2x, default .bss and .data map to PE-private self-mapped
 * LOCAL_RAM (0xFDE00000). Shared multi-core runtime globals and spinlocks must
 * be placed in globally shared CLUSTER_RAM (0xFE000000) via .shared_bss and
 * .shared_data. On all other targets (TriCore, host), these expand to nothing. */
#if defined(__RH850__)
#define RUSTAUTO_SHARED_BSS __attribute__((section(".shared_bss")))
#define RUSTAUTO_SHARED_DATA __attribute__((section(".shared_data")))
#else
#define RUSTAUTO_SHARED_BSS
#define RUSTAUTO_SHARED_DATA
#endif

static inline uint32_t rustauto_irq_disable_save(void) {
#if defined(__TRICORE__)
  return __tricore_disable_and_save();
#elif defined(__RH850__)
  return __rh850_disable_and_save();
#elif defined(RUSTAUTO_LOCK_TEST_HOOKS)
  extern uint32_t rustauto_test_irq_disable_save(void);
  return rustauto_test_irq_disable_save();
#else
  return 0u;
#endif
}

static inline void rustauto_irq_restore(uint32_t state) {
#if defined(__TRICORE__)
  __tricore_restore(state);
#elif defined(__RH850__)
  __rh850_restore(state);
#elif defined(RUSTAUTO_LOCK_TEST_HOOKS)
  extern void rustauto_test_irq_restore(uint32_t state);
  rustauto_test_irq_restore(state);
#else
  (void)state;
#endif
}

static inline void rustauto_spin_lock(rustauto_spinlock_t *l) {
  while (__atomic_exchange_n(&l->state, 1u, __ATOMIC_ACQUIRE) != 0u) {
    __asm__ volatile("" ::: "memory");
  }
}

static inline void rustauto_spin_unlock(rustauto_spinlock_t *l) {
  __atomic_store_n(&l->state, 0u, __ATOMIC_RELEASE);
}

static inline uint32_t rustauto_spin_lock_irqsave(rustauto_spinlock_t *l) {
  uint32_t irq_state = rustauto_irq_disable_save();
  rustauto_spin_lock(l);
  return irq_state;
}

static inline void rustauto_spin_unlock_irqrestore(rustauto_spinlock_t *l,
                                                   uint32_t irq_state) {
  rustauto_spin_unlock(l);
  rustauto_irq_restore(irq_state);
}

#ifdef __cplusplus
}
#endif

#endif
