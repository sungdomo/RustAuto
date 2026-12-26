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

#ifndef IFX_CONST
#define IFX_CONST const
#endif

#ifndef IFX_ALIGN
#define IFX_ALIGN(n) __attribute__((aligned(n)))
#endif

#ifndef IFX_NOINLINE
#define IFX_NOINLINE __attribute__((noinline))
#endif

#ifndef IFX_USED
#define IFX_USED __attribute__((used))
#endif

typedef unsigned int Ifx_UReg_32Bit;
typedef int Ifx_SReg_32Bit;
typedef unsigned short Ifx_UReg_16Bit;
typedef unsigned char Ifx_UReg_8Bit;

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

#define __isync() __tricore_isync()
#define __dsync() __tricore_dsync()
#ifdef __TC18__
#define __lsync() __tricore_lsync()
#endif /* __TC18__ */
#define __nop() __tricore_nop()
#define __wait() __tricore_wait()
#define __debug() __tricore_debug()
#define __disable() __tricore_disable()
#define __enable() __tricore_enable()
#define __svlcx() __tricore_svlcx()
#define __rslcx() __tricore_rslcx()

#define __disable_and_save() __tricore_disable_and_save()
#define __restore(state) __tricore_restore(state)

#define __ldmst(address, mask, value) __tricore_ldmst((address), (mask), (value))

#define __imaskldmst(address, value, bitoffset, bits)                          \
  __tricore_imaskldmst(address, value, bitoffset, bits)

#define __swap(place, value)                                                   \
  __tricore_swap((volatile uint32_t *)(place), (uint32_t)(value))

#define __cmpAndSwap(address, value, condition)                                \
  __tricore_cmpswap((volatile uint32_t *)(address), (uint32_t)(value),         \
                    (uint32_t)(condition))

#define __swapmskw(address, value, mask)                                       \
  __tricore_swapmskw((volatile uint32_t *)(address), (uint32_t)(value),        \
                     (uint32_t)(mask))

#define __extru(a, p, w) __tricore_extru(a, p, w)
#define __extr(a, p, w) __tricore_extr(a, p, w)
#define __ins(trg, trgbit, src, srcbit) __tricore_ins(trg, trgbit, src, srcbit)
#define __insn(trg, trgbit, src, srcbit)                                       \
  __tricore_insn(trg, trgbit, src, srcbit)
#define __st_t(addr, bpos, bval) __tricore_st_t(addr, bpos, bval)
#define __bisr(priority) __tricore_bisr(priority)
#define __syscall(tin) __tricore_syscall(tin)

#define __clz(a) __tricore_clz((uint32_t)(a))
#define __clo(a) __tricore_clo((uint32_t)(a))
#define __cls(a) __tricore_cls((int32_t)(a))
#define __min(a, b) __tricore_min((a), (b))
#define __max(a, b) __tricore_max((a), (b))
#define __minu(a, b) __tricore_minu((a), (b))
#define __maxu(a, b) __tricore_maxu((a), (b))
#define __abs(a) __tricore_abs(a)
#define __absdif(a, b) __tricore_absdif((a), (b))
#define __abss(a) __tricore_abss(a)
#define __parity(a) __tricore_parity(a)
#define __rol(a, n) __tricore_rol((a), (n))
#define __ror(a, n) __tricore_ror((a), (n))
#define __satb(a) __tricore_satb(a)
#define __satbu(a) __tricore_satbu(a)
#define __sath(a) __tricore_sath(a)
#define __sathu(a) __tricore_sathu(a)
#define __crc32(b, a) __tricore_crc32((b), (a))
#define __setAddressReg(reg, val)                                              \
  __asm__ volatile("mov.a " #reg ", %0" : : "d"((uint32_t)(val)) : "memory")
IFX_INLINE void *__getA11(void) { return (void *)__tricore_get_a11(); }

IFX_INLINE void __cachea_i(const void *addr) { __tricore_cachea_i(addr); }
IFX_INLINE void __cachea_w(const void *addr) { __tricore_cachea_w(addr); }
IFX_INLINE void __cachea_wi(const void *addr) { __tricore_cachea_wi(addr); }
IFX_INLINE void __cachei_i(const void *addr) { __tricore_cachei_i(addr); }
IFX_INLINE void __cachei_w(const void *addr) { __tricore_cachei_w(addr); }
IFX_INLINE void __cachei_wi(const void *addr) { __tricore_cachei_wi(addr); }

#ifdef __TRICORE_HV__
#define __mfdcr(regaddr) __tricore_mfdcr(regaddr)
#define __mtdcr(regaddr, val) __tricore_mtdcr(regaddr, val)
#define __hvcall(tin) __tricore_hvcall(tin)
IFX_INLINE void __cachea_wi_vm(const void *addr) {
  __tricore_cachea_wi_vm(addr);
}
#endif /* __TRICORE_HV__ */

#endif /* __TRICORE__ */

#ifdef __cplusplus
}
#endif

#endif /* IFXCPU_INTRINSICSRUSTAUTO_H */
