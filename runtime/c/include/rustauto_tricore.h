#ifndef _RUSTAUTO_TRICORE_H
#define _RUSTAUTO_TRICORE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#ifdef __TRICORE__
#define __tricore_mfcr(addr)                                                    \
  __extension__({                                                               \
    uint32_t __val;                                                             \
    __asm__ volatile("mfcr %0, %1" : "=d"(__val) : "i"(addr) : "memory");       \
    __val;                                                                      \
  })

#define __tricore_mtcr(addr, val)                                               \
  do {                                                                          \
    uint32_t __val = (uint32_t)(val);                                           \
    __asm__ volatile("mtcr %0, %1" : : "i"(addr), "d"(__val) : "memory");       \
  } while (0)

static inline void __tricore_isync(void) { __asm__ volatile("isync" ::: "memory"); }
static inline void __tricore_dsync(void) { __asm__ volatile("dsync" ::: "memory"); }
static inline void __tricore_nop(void) { __asm__ volatile("nop" ::: "memory"); }
static inline void __tricore_disable(void) { __asm__ volatile("disable" ::: "memory"); }
static inline void __tricore_enable(void) { __asm__ volatile("enable" ::: "memory"); }
#endif

#ifdef __cplusplus
}
#endif

#endif
