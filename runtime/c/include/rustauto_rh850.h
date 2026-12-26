#ifndef _RUSTAUTO_RH850_H
#define _RUSTAUTO_RH850_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Named RH850G3M / RH850G4MH CACHE instruction opcodes (7-bit cacheop). */
#define RH850_CACHE_CHBII 0x00u /* I-cache hit-based block invalidate */
#define RH850_CACHE_CIBII 0x20u /* I-cache index-based block invalidate */
#define RH850_CACHE_CFALI 0x40u /* I-cache fetch and lock */
#define RH850_CACHE_CISTI 0x60u /* I-cache index-based tag store */
#define RH850_CACHE_CILDI 0x61u /* I-cache index-based tag load */

/* Named RH850G3M / RH850G4MH PREF instruction opcodes (5-bit prefop). */
#define RH850_PREF_PREFI 0x00u /* Instruction cache line prefetch */

/* PSW.ID (bit 5): EI-level interrupt disable flag (1 = disabled, 0 = enabled). */
#define RH850_PSW_ID_MASK 0x20u

#ifdef __RH850__

/* System register access (stsr / ldsr). */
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

/* Memory, pipeline, instruction, exception, and LL/SC synchronization. */
static inline void __rh850_synci(void) { __asm__ volatile("synci" ::: "memory"); }
static inline void __rh850_syncm(void) { __asm__ volatile("syncm" ::: "memory"); }
static inline void __rh850_syncp(void) { __asm__ volatile("syncp" ::: "memory"); }
static inline void __rh850_synce(void) { __asm__ volatile("synce" ::: "memory"); }
static inline void __rh850_cll(void) { __asm__ volatile("cll" ::: "memory"); }

/* Interrupt control and critical-section save/restore. */
static inline void __rh850_di(void) { __asm__ volatile("di" ::: "memory"); }
static inline void __rh850_ei(void) { __asm__ volatile("ei" ::: "memory"); }
static inline void __rh850_disable(void) { __rh850_di(); }
static inline void __rh850_enable(void) { __rh850_ei(); }

static inline uint32_t __rh850_disable_and_save(void) {
  uint32_t __psw;
  __asm__ volatile("stsr 5, %0, 0\n\t"
                   "di"
                   : "=r"(__psw)
                   :
                   : "memory");
  return __psw;
}

static inline void __rh850_restore(uint32_t state) {
  if ((state & RH850_PSW_ID_MASK) == 0u) {
    __rh850_ei();
  }
}

/* Execution control and low-power wait. */
static inline void __rh850_nop(void) { __asm__ volatile("nop" ::: "memory"); }
static inline void __rh850_halt(void) { __asm__ volatile("halt" ::: "memory"); }
static inline void __rh850_wait(void) { __rh850_halt(); }
static inline void __rh850_snooze(void) {
  __asm__ volatile("snooze" ::: "memory");
}

/* Cache maintenance and prefetch. */
#define __rh850_cache(op, addr)                                                 \
  __asm__ volatile("cache %0, [%1]"                                             \
                   :                                                            \
                   : "i"(op), "r"(addr)                                         \
                   : "memory")

#define __rh850_pref(op, addr)                                                  \
  __asm__ volatile("pref %0, [%1]"                                              \
                   :                                                            \
                   : "i"(op), "r"(addr)                                         \
                   : "memory")

static inline void __rh850_cache_chbii(const void *addr) {
  __rh850_cache(RH850_CACHE_CHBII, addr);
}
static inline void __rh850_cache_cibii(const void *addr) {
  __rh850_cache(RH850_CACHE_CIBII, addr);
}
static inline void __rh850_cache_cfali(const void *addr) {
  __rh850_cache(RH850_CACHE_CFALI, addr);
}
static inline void __rh850_cache_cisti(const void *addr) {
  __rh850_cache(RH850_CACHE_CISTI, addr);
}
static inline void __rh850_cache_cildi(const void *addr) {
  __rh850_cache(RH850_CACHE_CILDI, addr);
}
static inline void __rh850_pref_i(const void *addr) {
  __rh850_pref(RH850_PREF_PREFI, addr);
}

/* Traps, system calls, and hypervisor calls. */
static inline void __rh850_trap0(void) {
  __asm__ volatile("trap 0" ::: "memory");
}
static inline void __rh850_rie(void) { __asm__ volatile("rie" ::: "memory"); }

#define __rh850_fetrap(vec)                                                     \
  __asm__ volatile("fetrap %0" : : "i"(vec) : "memory")

#define __rh850_syscall(vec)                                                    \
  __asm__ volatile("syscall %0" : : "i"(vec) : "memory")

#define __rh850_callt(idx)                                                      \
  __asm__ volatile("callt %0" : : "i"(idx) : "memory")

#define __rh850_hvtrap(vec)                                                     \
  __asm__ volatile("hvtrap %0" : : "i"(vec) : "memory")

/* RH850G4MH virtualization Guest System Register (GSR) block transfers.
 * buf must be 4-byte aligned and point to a 32-word (128-byte) GSR save area.
 * Must execute in Host Mode with Supervisor privilege (+hv). */
static inline void __rh850_ldm_gsr(const uint32_t *buf) {
  __asm__ volatile("ldm.gsr [%0]" : : "r"(buf) : "memory");
}

static inline void __rh850_stm_gsr(uint32_t *buf) {
  __asm__ volatile("stm.gsr [%0]" : : "r"(buf) : "memory");
}

/* Byte/halfword swap, bit search, and saturating arithmetic intrinsics. */
static inline uint32_t __rh850_bsw(uint32_t a) {
  uint32_t res;
  __asm__("bsw %1, %0" : "=r"(res) : "r"(a));
  return res;
}

static inline uint32_t __rh850_bsh(uint32_t a) {
  uint32_t res;
  __asm__("bsh %1, %0" : "=r"(res) : "r"(a));
  return res;
}

static inline uint32_t __rh850_hsw(uint32_t a) {
  uint32_t res;
  __asm__("hsw %1, %0" : "=r"(res) : "r"(a));
  return res;
}

static inline uint32_t __rh850_hsh(uint32_t a) {
  uint32_t res;
  __asm__("hsh %1, %0" : "=r"(res) : "r"(a));
  return res;
}

static inline uint32_t __rh850_sch0r(uint32_t a) {
  uint32_t res;
  __asm__("sch0r %1, %0" : "=r"(res) : "r"(a));
  return res;
}

static inline uint32_t __rh850_sch1r(uint32_t a) {
  uint32_t res;
  __asm__("sch1r %1, %0" : "=r"(res) : "r"(a));
  return res;
}

static inline uint32_t __rh850_sch0l(uint32_t a) {
  uint32_t res;
  __asm__("sch0l %1, %0" : "=r"(res) : "r"(a));
  return res;
}

static inline uint32_t __rh850_sch1l(uint32_t a) {
  uint32_t res;
  __asm__("sch1l %1, %0" : "=r"(res) : "r"(a));
  return res;
}

static inline int32_t __rh850_satadd(int32_t a, int32_t b) {
  int32_t res;
  __asm__("satadd %2, %1, %0" : "=r"(res) : "r"(a), "r"(b));
  return res;
}

static inline int32_t __rh850_satsub(int32_t a, int32_t b) {
  int32_t res;
  __asm__("satsub %2, %1, %0" : "=r"(res) : "r"(a), "r"(b));
  return res;
}

#else
#error "rustauto_rh850.h requires an RH850 target (__RH850__ is not defined)"
#endif /* __RH850__ */

#ifdef __cplusplus
}
#endif

#endif /* _RUSTAUTO_RH850_H */
