#ifndef IFXCPU_INTRINSICSRUSTAUTO_H
#define IFXCPU_INTRINSICSRUSTAUTO_H

/* Infineon AURIX iLLD / TASKING Intrinsics Compatibility Layer for RustAuto. */
#include "rustauto_tricore.h"

#ifdef __cplusplus
extern "C" {
#endif

#ifndef IFX_INLINE
#define IFX_INLINE static inline __attribute__((always_inline))
#endif

#ifndef IFX_EXTERN
#define IFX_EXTERN extern
#endif

#ifndef IFX_PACKED
#define IFX_PACKED __attribute__((packed))
#endif

#ifndef IFX_INTERRUPT
#define IFX_INTERRUPT(isr, vectabNum, prio)                                    \
  __attribute__((interrupt("isr"))) void isr(void)
#endif

/* TASKING / HighTec small-data & address-space section qualifiers. */
#ifndef __a0
#define __a0 __attribute__((section(".sdata")))
#endif
#ifndef __a1
#define __a1 __attribute__((section(".sdata2")))
#endif
#ifndef __a8
#define __a8 __attribute__((section(".sdata3")))
#endif
#ifndef __a9
#define __a9 __attribute__((section(".sdata4")))
#endif
#ifndef __near
#define __near __attribute__((section(".zdata")))
#endif
#ifndef __far
#define __far
#endif

#ifdef __TRICORE__

#define __mfcr(regaddr) __tricore_mfcr(regaddr)
#define __mtcr(regaddr, val) __tricore_mtcr(regaddr, val)

IFX_INLINE void __isync(void) { __tricore_isync(); }
IFX_INLINE void __dsync(void) { __tricore_dsync(); }
IFX_INLINE void __nop(void) { __tricore_nop(); }
IFX_INLINE void __debug(void) { __tricore_debug(); }
IFX_INLINE void __disable(void) { __tricore_disable(); }
IFX_INLINE void __enable(void) { __tricore_enable(); }
IFX_INLINE void __svlcx(void) { __tricore_svlcx(); }
IFX_INLINE void __rslcx(void) { __tricore_rslcx(); }

IFX_INLINE uint32_t __disable_and_save(void) {
  return __tricore_disable_and_save();
}
IFX_INLINE void __restore(uint32_t state) { __tricore_restore(state); }

IFX_INLINE void __ldmst(volatile void *address, uint32_t mask, uint32_t value) {
  __tricore_ldmst(address, mask, value);
}

#define __imaskldmst(address, value, bitoffset, bits)                          \
  __tricore_imaskldmst(address, value, bitoffset, bits)

IFX_INLINE uint32_t __swap(volatile unsigned int *place, unsigned int value) {
  return __tricore_swap((volatile uint32_t *)place, (uint32_t)value);
}

IFX_INLINE uint32_t __cmpAndSwap(volatile unsigned int *address,
                                 unsigned int value, unsigned int condition) {
  return __tricore_cmpswap((volatile uint32_t *)address, (uint32_t)value,
                           (uint32_t)condition);
}

IFX_INLINE uint32_t __swapmskw(volatile unsigned int *address,
                               unsigned int value, unsigned int mask) {
  return __tricore_swapmskw((volatile uint32_t *)address, (uint32_t)value,
                            (uint32_t)mask);
}

#define __extru(a, p, w) __tricore_extru(a, p, w)
#define __extr(a, p, w) __tricore_extr(a, p, w)
#define __ins(trg, trgbit, src, srcbit) __tricore_ins(trg, trgbit, src, srcbit)
#define __insn(trg, trgbit, src, srcbit)                                       \
  __tricore_insn(trg, trgbit, src, srcbit)
#define __st_t(addr, bpos, bval) __tricore_st_t(addr, bpos, bval)
#define __bisr(priority) __tricore_bisr(priority)
#define __syscall(tin) __tricore_syscall(tin)

IFX_INLINE uint32_t __clz(int32_t a) { return __tricore_clz((uint32_t)a); }
IFX_INLINE int32_t __min(int32_t a, int32_t b) { return __tricore_min(a, b); }
IFX_INLINE int32_t __max(int32_t a, int32_t b) { return __tricore_max(a, b); }
IFX_INLINE uint32_t __minu(uint32_t a, uint32_t b) {
  return __tricore_minu(a, b);
}
IFX_INLINE uint32_t __maxu(uint32_t a, uint32_t b) {
  return __tricore_maxu(a, b);
}
IFX_INLINE int32_t __abs(int32_t a) { return __tricore_abs(a); }
IFX_INLINE int32_t __satb(int32_t a) { return __tricore_satb(a); }
IFX_INLINE uint32_t __satbu(uint32_t a) { return __tricore_satbu(a); }
IFX_INLINE int32_t __sath(int32_t a) { return __tricore_sath(a); }
IFX_INLINE uint32_t __sathu(uint32_t a) { return __tricore_sathu(a); }
IFX_INLINE uint32_t __crc32(uint32_t b, uint32_t a) {
  return __tricore_crc32(b, a);
}
IFX_INLINE void *__getA11(void) { return (void *)__tricore_get_a11(); }

#endif /* __TRICORE__ */

#ifdef __cplusplus
}
#endif

#endif /* IFXCPU_INTRINSICSRUSTAUTO_H */
