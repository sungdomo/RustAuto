#include <cstdint>

#include "rustauto_lock.h"
#include "rustauto_mutex_abi.h"

extern "C" {

extern uint32_t _rustauto_core_id(void);

static constexpr uint32_t kMaxCores = 8u;

struct CoreIrqNest {
  uint32_t depth;
  uint32_t saved_irq;
};

static CoreIrqNest g_irq_nest[kMaxCores];

__attribute__((weak)) void _rustauto_mutex_lock(_rustauto_mutex_t *m) {
  uint32_t irq = rustauto_irq_disable_save();
  while (__atomic_exchange_n(&m->state, 1u, __ATOMIC_ACQUIRE) != 0u) {
    __asm__ volatile("" ::: "memory");
  }
  CoreIrqNest &nest = g_irq_nest[_rustauto_core_id() & (kMaxCores - 1u)];
  if (nest.depth == 0u)
    nest.saved_irq = irq;
  ++nest.depth;
}

__attribute__((weak)) int _rustauto_mutex_trylock(_rustauto_mutex_t *m) {
  uint32_t irq = rustauto_irq_disable_save();
  if (__atomic_exchange_n(&m->state, 1u, __ATOMIC_ACQUIRE) == 0u) {
    CoreIrqNest &nest = g_irq_nest[_rustauto_core_id() & (kMaxCores - 1u)];
    if (nest.depth == 0u)
      nest.saved_irq = irq;
    ++nest.depth;
    return 1;
  }
  rustauto_irq_restore(irq);
  return 0;
}

__attribute__((weak)) void _rustauto_mutex_unlock(_rustauto_mutex_t *m) {
  __atomic_store_n(&m->state, 0u, __ATOMIC_RELEASE);
  CoreIrqNest &nest = g_irq_nest[_rustauto_core_id() & (kMaxCores - 1u)];
  if (nest.depth > 0u) {
    --nest.depth;
    if (nest.depth == 0u)
      rustauto_irq_restore(nest.saved_irq);
  }
}

} // extern "C"
