#ifndef _RUSTAUTO_RH850_H
#define _RUSTAUTO_RH850_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#ifdef __RH850__
#define __rh850_stsr(reg, sel)                                                  \
  __extension__({                                                               \
    uint32_t __val;                                                             \
    __asm__ volatile("stsr %1, %0, %2"                                          \
                     : "=r"(__val)                                              \
                     : "i"(reg), "i"(sel)                                       \
                     : "memory");                                               \
    __val;                                                                      \
  })

#define __rh850_ldsr(val, reg, sel)                                             \
  do {                                                                          \
    uint32_t __val = (uint32_t)(val);                                           \
    __asm__ volatile("ldsr %0, %1, %2"                                          \
                     :                                                          \
                     : "r"(__val), "i"(reg), "i"(sel)                           \
                     : "memory");                                               \
  } while (0)

static inline void __rh850_synci(void) { __asm__ volatile("synci" ::: "memory"); }
static inline void __rh850_syncm(void) { __asm__ volatile("syncm" ::: "memory"); }
static inline void __rh850_syncp(void) { __asm__ volatile("syncp" ::: "memory"); }
static inline void __rh850_di(void) { __asm__ volatile("di" ::: "memory"); }
static inline void __rh850_ei(void) { __asm__ volatile("ei" ::: "memory"); }
static inline void __rh850_nop(void) { __asm__ volatile("nop" ::: "memory"); }
static inline void __rh850_halt(void) { __asm__ volatile("halt" ::: "memory"); }
#endif

#ifdef __cplusplus
}
#endif

#endif
