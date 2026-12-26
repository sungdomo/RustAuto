#ifndef _RUSTAUTO_TRICORE_H
#define _RUSTAUTO_TRICORE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#ifdef __TRICORE__

/* Named Core Special Function Register (CSFR) offsets for mfcr / mtcr / mfdcr /
 * mtdcr (Infineon TriCore TC1.8 Architecture Manual Vol. 1, Section 15). */

/* Core control & context */
#define TRICORE_CSFR_PCXI 0xFE00u
#define TRICORE_CSFR_PSW 0xFE04u
#define TRICORE_CSFR_PC 0xFE08u
#define TRICORE_CSFR_CORECON 0xFE14u
#define TRICORE_CSFR_CPU_ID 0xFE18u
#define TRICORE_CSFR_CORE_ID 0xFE1Cu
#define TRICORE_CSFR_BIV 0xFE20u
#define TRICORE_CSFR_BTV 0xFE24u
#define TRICORE_CSFR_ISP 0xFE28u
#define TRICORE_CSFR_ICR 0xFE2Cu
#define TRICORE_CSFR_PPRS 0xFE34u
#define TRICORE_CSFR_FCX 0xFE38u
#define TRICORE_CSFR_LCX 0xFE3Cu
#define TRICORE_CSFR_BOOTCON 0xFE60u
#define TRICORE_CSFR_CCON 0xFE68u
#define TRICORE_CSFR_TCCON 0xFE6Cu

/* Performance counters */
#define TRICORE_CSFR_CCTRL 0xFC00u
#define TRICORE_CSFR_CCNT 0xFC04u
#define TRICORE_CSFR_ICNT 0xFC08u

/* Floating-point trap registers */
#define TRICORE_CSFR_FPU_TRAP_CON 0xA000u
#define TRICORE_CSFR_FPU_TRAP_PC 0xA004u
#define TRICORE_CSFR_FPU_TRAP_OPC 0xA008u
#define TRICORE_CSFR_FPU_SYNC_TRAP_CON 0xA030u
#define TRICORE_CSFR_FPU_SYNC_TRAP_OPC 0xA034u

/* Real-time virtualization registers (TC1.8 hypervisor only) */
#define TRICORE_CSFR_VCON0 0xB000u
#define TRICORE_CSFR_VCON1 0xB004u
#define TRICORE_CSFR_VCON2 0xB008u
#define TRICORE_CSFR_BHV 0xB010u
#define TRICORE_CSFR_VM0_ICR 0xB100u
#define TRICORE_CSFR_VM1_ICR 0xB104u
#define TRICORE_CSFR_VM2_ICR 0xB108u
#define TRICORE_CSFR_VM3_ICR 0xB10Cu
#define TRICORE_CSFR_VM4_ICR 0xB110u
#define TRICORE_CSFR_VM5_ICR 0xB114u
#define TRICORE_CSFR_VM6_ICR 0xB118u
#define TRICORE_CSFR_VM7_ICR 0xB11Cu
#define TRICORE_CSFR_VM0_PETHRESH 0xB200u
#define TRICORE_CSFR_VM1_PETHRESH 0xB204u
#define TRICORE_CSFR_VM2_PETHRESH 0xB208u
#define TRICORE_CSFR_VM3_PETHRESH 0xB20Cu
#define TRICORE_CSFR_VM4_PETHRESH 0xB210u
#define TRICORE_CSFR_VM5_PETHRESH 0xB214u
#define TRICORE_CSFR_VM6_PETHRESH 0xB218u
#define TRICORE_CSFR_VM7_PETHRESH 0xB21Cu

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
#ifdef __TC18__
static inline void __tricore_lsync(void) {
  __asm__ volatile("lsync" ::: "memory");
}
#endif /* __TC18__ */
static inline void __tricore_nop(void) {
  __asm__ volatile("nop" ::: "memory");
}
static inline void __tricore_wait(void) {
  __asm__ volatile("wait" ::: "memory");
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
  uint64_t __pair = ((uint64_t)cmp << 32) | (uint64_t)val;
  __asm__ volatile("cmpswap.w [%1]0, %0"
                   : "+e"(__pair)
                   : "a"(addr)
                   : "memory");
  return (uint32_t)__pair;
}

static inline uint32_t __tricore_swapmskw(volatile uint32_t *addr, uint32_t val,
                                          uint32_t mask) {
  uint64_t __pair = ((uint64_t)mask << 32) | (uint64_t)val;
  __asm__ volatile("swapmsk.w [%1]0, %0"
                   : "+e"(__pair)
                   : "a"(addr)
                   : "memory");
  return (uint32_t)__pair;
}

static inline void __tricore_ldmst(volatile void *addr, uint32_t mask,
                                   uint32_t val) {
  uint64_t __pair = ((uint64_t)mask << 32) | (uint64_t)val;
  __asm__ volatile("ldmst [%0]0, %1"
                   :
                   : "a"(addr), "e"(__pair)
                   : "memory");
}

#define __tricore_imaskldmst(addr, val, offset, bits)                          \
  do {                                                                         \
    uint64_t __tmp;                                                            \
    __asm__ volatile("imask %0, %1, %2, %3\n\t"                                \
                     "ldmst [%4]0, %0"                                         \
                     : "=&e"(__tmp)                                            \
                     : "d"((uint32_t)(val)), "i"(offset), "i"(bits),           \
                       "a"(addr)                                               \
                     : "memory");                                              \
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

/* Data cache maintenance by address and by index. */
static inline void __tricore_cachea_i(const void *addr) {
  __asm__ volatile("cachea.i [%0]0" : : "a"(addr) : "memory");
}

static inline void __tricore_cachea_w(const void *addr) {
  __asm__ volatile("cachea.w [%0]0" : : "a"(addr) : "memory");
}

static inline void __tricore_cachea_wi(const void *addr) {
  __asm__ volatile("cachea.wi [%0]0" : : "a"(addr) : "memory");
}

static inline void __tricore_cachei_i(const void *addr) {
  __asm__ volatile("cachei.i [%0]0" : : "a"(addr) : "memory");
}

static inline void __tricore_cachei_w(const void *addr) {
  __asm__ volatile("cachei.w [%0]0" : : "a"(addr) : "memory");
}

static inline void __tricore_cachei_wi(const void *addr) {
  __asm__ volatile("cachei.wi [%0]0" : : "a"(addr) : "memory");
}

#ifdef __TRICORE_HV__
/* TC1.8 real-time virtualization (+hv) intrinsics. */
#define __tricore_mfdcr(addr)                                                  \
  __extension__({                                                              \
    uint64_t __val;                                                            \
    __asm__ volatile("mfdcr %0, %1" : "=e"(__val) : "i"(addr) : "memory");     \
    __val;                                                                     \
  })

#define __tricore_mtdcr(addr, val)                                             \
  do {                                                                         \
    uint64_t __val = (uint64_t)(val);                                          \
    __asm__ volatile("mtdcr %0, %1" : : "i"(addr), "e"(__val) : "memory");     \
  } while (0)

#define __tricore_hvcall(tin)                                                  \
  __asm__ volatile("hvcall %0" : : "i"(tin) : "memory")

static inline void __tricore_cachea_wi_vm(const void *addr) {
  __asm__ volatile("cachea.wi.vm [%0]0" : : "a"(addr) : "memory");
}
#endif /* __TRICORE_HV__ */

#else
#error "rustauto_tricore.h requires a TriCore target (__TRICORE__ is not defined)"
#endif /* __TRICORE__ */

#ifdef __cplusplus
}
#endif

#endif
