#ifndef _RUSTAUTO_TRICORE_H
#define _RUSTAUTO_TRICORE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#ifdef __TRICORE__

#define __tricore_mfcr(addr)                                                   \
  __extension__({                                                              \
    uint32_t __val;                                                            \
    __asm__ volatile("mfcr %0, %1" : "=d"(__val) : "i"(addr) : "memory");      \
    __val;                                                                     \
  })

#define __tricore_mtcr(addr, val)                                              \
  do {                                                                         \
    uint32_t __val = (uint32_t)(val);                                          \
    __asm__ volatile("mtcr %0, %1" : : "i"(addr), "d"(__val) : "memory");      \
  } while (0)

static inline void __tricore_isync(void) {
  __asm__ volatile("isync" ::: "memory");
}
static inline void __tricore_dsync(void) {
  __asm__ volatile("dsync" ::: "memory");
}
static inline void __tricore_nop(void) {
  __asm__ volatile("nop" ::: "memory");
}
static inline void __tricore_debug(void) {
  __asm__ volatile("debug" ::: "memory");
}
static inline void __tricore_disable(void) {
  __asm__ volatile("disable" ::: "memory");
}
static inline void __tricore_enable(void) {
  __asm__ volatile("enable" ::: "memory");
}
static inline void __tricore_svlcx(void) {
  __asm__ volatile("svlcx" ::: "memory");
}
static inline void __tricore_rslcx(void) {
  __asm__ volatile("rslcx" ::: "memory");
}

static inline uint32_t __tricore_disable_and_save(void) {
  uint32_t prev;
  __asm__ volatile("disable %0" : "=d"(prev) : : "memory");
  return prev;
}

static inline void __tricore_restore(uint32_t state) {
  __asm__ volatile("restore %0" : : "d"(state) : "memory");
}

static inline uint32_t __tricore_swap(volatile uint32_t *addr, uint32_t val) {
  __asm__ volatile("swap.w [%1]0, %0"
                   : "+d"(val)
                   : "a"(addr)
                   : "memory");
  return val;
}

static inline uint32_t __tricore_cmpswap(volatile uint32_t *addr, uint32_t val,
                                         uint32_t cmp) {
  register uint32_t __lo __asm__("d4") = val;
  register uint32_t __hi __asm__("d5") = cmp;
  __asm__ volatile("cmpswap.w [%2]0, e4"
                   : "+d"(__lo), "+d"(__hi)
                   : "a"(addr)
                   : "memory");
  return __lo;
}

static inline uint32_t __tricore_swapmskw(volatile uint32_t *addr, uint32_t val,
                                          uint32_t mask) {
  register uint32_t __lo __asm__("d4") = val;
  register uint32_t __hi __asm__("d5") = mask;
  __asm__ volatile("swapmsk.w [%2]0, e4"
                   : "+d"(__lo), "+d"(__hi)
                   : "a"(addr)
                   : "memory");
  return __lo;
}

static inline void __tricore_ldmst(volatile void *addr, uint32_t mask,
                                   uint32_t val) {
  register uint32_t __lo __asm__("d4") = val;
  register uint32_t __hi __asm__("d5") = mask;
  __asm__ volatile("ldmst [%0]0, e4"
                   :
                   : "a"(addr), "d"(__lo), "d"(__hi)
                   : "memory");
}

#define __tricore_imaskldmst(addr, val, offset, bits)                          \
  do {                                                                         \
    register uint32_t __v __asm__("d6") = (uint32_t)(val);                     \
    __asm__ volatile("imask e4, %0, %1, %2\n\t"                                \
                     "ldmst [%3]0, e4"                                         \
                     :                                                         \
                     : "d"(__v), "i"(offset), "i"(bits), "a"(addr)             \
                     : "d4", "d5", "memory");                                  \
  } while (0)

#define __tricore_st_t(addr, bpos, bval)                                       \
  __asm__ volatile("st.t %0, %1, %2"                                           \
                   :                                                           \
                   : "i"(addr), "i"(bpos), "i"(bval)                           \
                   : "memory")

#define __tricore_bisr(priority)                                               \
  __asm__ volatile("bisr %0" : : "i"(priority) : "memory")

#define __tricore_syscall(tin)                                                 \
  __asm__ volatile("syscall %0" : : "i"(tin) : "memory")

#define __tricore_extru(a, p, w)                                               \
  __extension__({                                                              \
    uint32_t __res;                                                            \
    __asm__("extr.u %0, %1, %2, %3"                                            \
            : "=d"(__res)                                                      \
            : "d"((uint32_t)(a)), "i"(p), "i"(w));                             \
    __res;                                                                     \
  })

#define __tricore_extr(a, p, w)                                                \
  __extension__({                                                              \
    int32_t __res;                                                             \
    __asm__("extr %0, %1, %2, %3"                                              \
            : "=d"(__res)                                                      \
            : "d"((int32_t)(a)), "i"(p), "i"(w));                              \
    __res;                                                                     \
  })

#define __tricore_ins(trg, trgbit, src, srcbit)                                \
  __extension__({                                                              \
    uint32_t __res;                                                            \
    __asm__("ins.t %0, %1, %2, %3, %4"                                         \
            : "=d"(__res)                                                      \
            : "d"((uint32_t)(trg)), "i"(trgbit), "d"((uint32_t)(src)),         \
              "i"(srcbit));                                                    \
    __res;                                                                     \
  })

#define __tricore_insn(trg, trgbit, src, srcbit)                               \
  __extension__({                                                              \
    uint32_t __res;                                                            \
    __asm__("insn.t %0, %1, %2, %3, %4"                                        \
            : "=d"(__res)                                                      \
            : "d"((uint32_t)(trg)), "i"(trgbit), "d"((uint32_t)(src)),         \
              "i"(srcbit));                                                    \
    __res;                                                                     \
  })

static inline uint32_t __tricore_clz(uint32_t a) {
  uint32_t res;
  __asm__("clz %0, %1" : "=d"(res) : "d"(a));
  return res;
}

static inline int32_t __tricore_min(int32_t a, int32_t b) {
  int32_t res;
  __asm__("min %0, %1, %2" : "=d"(res) : "d"(a), "d"(b));
  return res;
}

static inline int32_t __tricore_max(int32_t a, int32_t b) {
  int32_t res;
  __asm__("max %0, %1, %2" : "=d"(res) : "d"(a), "d"(b));
  return res;
}

static inline uint32_t __tricore_minu(uint32_t a, uint32_t b) {
  uint32_t res;
  __asm__("min.u %0, %1, %2" : "=d"(res) : "d"(a), "d"(b));
  return res;
}

static inline uint32_t __tricore_maxu(uint32_t a, uint32_t b) {
  uint32_t res;
  __asm__("max.u %0, %1, %2" : "=d"(res) : "d"(a), "d"(b));
  return res;
}

static inline int32_t __tricore_abs(int32_t a) {
  int32_t res;
  __asm__("abs %0, %1" : "=d"(res) : "d"(a));
  return res;
}

static inline int32_t __tricore_satb(int32_t a) {
  int32_t res;
  __asm__("sat.b %0, %1" : "=d"(res) : "d"(a));
  return res;
}

static inline uint32_t __tricore_satbu(uint32_t a) {
  uint32_t res;
  __asm__("sat.bu %0, %1" : "=d"(res) : "d"(a));
  return res;
}

static inline int32_t __tricore_sath(int32_t a) {
  int32_t res;
  __asm__("sat.h %0, %1" : "=d"(res) : "d"(a));
  return res;
}

static inline uint32_t __tricore_sathu(uint32_t a) {
  uint32_t res;
  __asm__("sat.hu %0, %1" : "=d"(res) : "d"(a));
  return res;
}

static inline uint32_t __tricore_crc32(uint32_t crc, uint32_t data) {
  uint32_t res;
  __asm__("crc32 %0, %1, %2" : "=d"(res) : "d"(crc), "d"(data));
  return res;
}

static inline uint32_t __tricore_get_a11(void) {
  uint32_t res;
  __asm__ volatile("mov.d %0, a11" : "=d"(res));
  return res;
}

#endif /* __TRICORE__ */

#ifdef __cplusplus
}
#endif

#endif
