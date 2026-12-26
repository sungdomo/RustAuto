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

#define __tricore_mfcr(addr) ((uint32_t)__builtin_tricore_mfcr(addr))

#define __tricore_mtcr(addr, val)                                              \
  __builtin_tricore_mtcr((addr), (uint32_t)(val))

static inline void __tricore_isync(void) { __builtin_tricore_isync(); }
static inline void __tricore_dsync(void) { __builtin_tricore_dsync(); }
#ifdef __TC18__
static inline void __tricore_lsync(void) { __builtin_tricore_lsync(); }
#endif /* __TC18__ */
static inline void __tricore_nop(void) { __builtin_tricore_nop(); }
static inline void __tricore_wait(void) { __builtin_tricore_wait(); }
static inline void __tricore_debug(void) { __builtin_tricore_debug(); }
static inline void __tricore_disable(void) { __builtin_tricore_disable(); }
static inline void __tricore_enable(void) { __builtin_tricore_enable(); }
static inline void __tricore_svlcx(void) { __builtin_tricore_svlcx(); }
static inline void __tricore_rslcx(void) { __builtin_tricore_rslcx(); }

static inline uint32_t __tricore_disable_and_save(void) {
  return __builtin_tricore_disable_and_save();
}

static inline void __tricore_restore(uint32_t state) {
  __builtin_tricore_restore(state);
}

static inline uint32_t __tricore_swap(volatile uint32_t *addr, uint32_t val) {
  return __builtin_tricore_swap(addr, val);
}

static inline uint32_t __tricore_cmpswap(volatile uint32_t *addr, uint32_t val,
                                         uint32_t cmp) {
  return __builtin_tricore_cmpswap(addr, val, cmp);
}

static inline uint32_t __tricore_swapmskw(volatile uint32_t *addr, uint32_t val,
                                          uint32_t mask) {
  return __builtin_tricore_swapmskw(addr, val, mask);
}

static inline void __tricore_ldmst(volatile void *addr, uint32_t mask,
                                   uint32_t val) {
  __builtin_tricore_ldmst(addr, mask, val);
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

#define __tricore_bisr(priority) __builtin_tricore_bisr(priority)

#define __tricore_syscall(tin) __builtin_tricore_syscall(tin)

#define __tricore_extru(a, p, w)                                               \
  ((uint32_t)__builtin_tricore_extru((uint32_t)(a), (p), (w)))

#define __tricore_extr(a, p, w)                                                \
  ((int32_t)__builtin_tricore_extr((int32_t)(a), (p), (w)))

#define __tricore_ins(trg, trgbit, src, srcbit)                                \
  ((uint32_t)__builtin_tricore_ins((uint32_t)(trg), (trgbit), (uint32_t)(src), \
                                   (srcbit)))

#define __tricore_insn(trg, trgbit, src, srcbit)                               \
  ((uint32_t)__builtin_tricore_insn((uint32_t)(trg), (trgbit),                 \
                                    (uint32_t)(src), (srcbit)))

static inline uint32_t __tricore_clz(uint32_t a) {
  return __builtin_tricore_clz(a);
}

static inline uint32_t __tricore_clo(uint32_t a) {
  return __builtin_tricore_clo(a);
}

static inline uint32_t __tricore_cls(int32_t a) {
  return __builtin_tricore_cls(a);
}

static inline int32_t __tricore_min(int32_t a, int32_t b) {
  return __builtin_tricore_min(a, b);
}

static inline int32_t __tricore_max(int32_t a, int32_t b) {
  return __builtin_tricore_max(a, b);
}

static inline uint32_t __tricore_minu(uint32_t a, uint32_t b) {
  return __builtin_tricore_minu(a, b);
}

static inline uint32_t __tricore_maxu(uint32_t a, uint32_t b) {
  return __builtin_tricore_maxu(a, b);
}

static inline int32_t __tricore_abs(int32_t a) {
  return __builtin_tricore_abs(a);
}

static inline int32_t __tricore_absdif(int32_t a, int32_t b) {
  return __builtin_tricore_absdif(a, b);
}

static inline int32_t __tricore_abss(int32_t a) {
  return __builtin_tricore_abss(a);
}

static inline uint32_t __tricore_parity(uint32_t a) {
  return __builtin_tricore_parity(a);
}

static inline uint32_t __tricore_rol(uint32_t a, uint32_t n) {
  return __builtin_tricore_rol(a, n);
}

static inline uint32_t __tricore_ror(uint32_t a, uint32_t n) {
  return __builtin_tricore_ror(a, n);
}

static inline int32_t __tricore_satb(int32_t a) {
  return __builtin_tricore_satb(a);
}

static inline uint32_t __tricore_satbu(uint32_t a) {
  return __builtin_tricore_satbu(a);
}

static inline int32_t __tricore_sath(int32_t a) {
  return __builtin_tricore_sath(a);
}

static inline uint32_t __tricore_sathu(uint32_t a) {
  return __builtin_tricore_sathu(a);
}

static inline uint32_t __tricore_crc32(uint32_t crc, uint32_t data) {
  return __builtin_tricore_crc32(crc, data);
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
