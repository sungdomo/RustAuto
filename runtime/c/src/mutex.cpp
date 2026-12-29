#include <cstdint>

#include "rustauto_lock.h"

extern "C" {

struct _rustauto_mutex_t {
  rustauto_spinlock_t lock;
  uint32_t irq_state;
};

__attribute__((weak)) void _rustauto_mutex_lock(_rustauto_mutex_t *m) {
  uint32_t irq = rustauto_spin_lock_irqsave(&m->lock);
  m->irq_state = irq;
}

__attribute__((weak)) int _rustauto_mutex_trylock(_rustauto_mutex_t *m) {
  uint32_t irq = rustauto_irq_disable_save();
  if (__atomic_exchange_n(&m->lock.state, 1u, __ATOMIC_ACQUIRE) == 0u) {
    m->irq_state = irq;
    return 1;
  }
  rustauto_irq_restore(irq);
  return 0;
}

__attribute__((weak)) void _rustauto_mutex_unlock(_rustauto_mutex_t *m) {
  uint32_t irq = m->irq_state;
  rustauto_spin_unlock_irqrestore(&m->lock, irq);
}

} // extern "C"
