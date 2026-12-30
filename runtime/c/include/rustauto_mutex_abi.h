#ifndef _RUSTAUTO_MUTEX_ABI_H
#define _RUSTAUTO_MUTEX_ABI_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

struct _rustauto_mutex_t {
  uint32_t state;
  uint32_t irq_state;
};

void _rustauto_mutex_lock(struct _rustauto_mutex_t *m);
int _rustauto_mutex_trylock(struct _rustauto_mutex_t *m);
void _rustauto_mutex_unlock(struct _rustauto_mutex_t *m);

#ifdef __cplusplus
}
#endif

#endif
