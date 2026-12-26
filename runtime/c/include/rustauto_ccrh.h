#ifndef _RUSTAUTO_CCRH_H
#define _RUSTAUTO_CCRH_H

/* Renesas CC-RH Intrinsics Compatibility Layer for RustAuto.
 * Maps familiar Renesas CC-RH intrinsic names and qualifiers onto
 * rustauto_rh850.h, analogous to IfxCpu_IntrinsicsRustAuto.h on TriCore. */
#include "rustauto_rh850.h"

#ifdef __cplusplus
extern "C" {
#endif

#ifndef CCRH_INLINE
#define CCRH_INLINE static inline __attribute__((always_inline))
#endif

#ifndef CCRH_EXTERN
#define CCRH_EXTERN extern
#endif

#ifndef CCRH_PACKED
#define CCRH_PACKED __attribute__((packed))
#endif

#ifndef CCRH_CONST
#define CCRH_CONST const
#endif

#ifndef CCRH_ALIGN
#define CCRH_ALIGN(n) __attribute__((aligned(n)))
#endif

#ifndef CCRH_NOINLINE
#define CCRH_NOINLINE __attribute__((noinline))
#endif

#ifndef CCRH_USED
#define CCRH_USED __attribute__((used))
#endif

/* RH850 hardware interrupt handler attributes (EI, FE, and register-banked EI). */
#ifndef CCRH_INTERRUPT
#define CCRH_INTERRUPT(isr) __attribute__((interrupt)) void isr(void)
#endif

#ifndef CCRH_FE_INTERRUPT
#define CCRH_FE_INTERRUPT(isr) __attribute__((interrupt("fe"))) void isr(void)
#endif

#ifndef CCRH_BANKED_INTERRUPT
#define CCRH_BANKED_INTERRUPT(isr)                                             \
  __attribute__((interrupt("ei-bank"))) void isr(void)
#endif

/* CC-RH small-data / addressing section qualifiers. */
#ifndef __sdata
#define __sdata __attribute__((section(".sdata")))
#endif
#ifndef __near
#define __near __attribute__((section(".sdata")))
#endif
#ifndef __far
#define __far
#endif

#ifdef __RH850__

/* CC-RH system register access:
 *   __stsr(regID)                -> stsr regID, dst, 0
 *   __ldsr(regID, val)           -> ldsr val, regID, 0
 *   __stsr_rh(regID, selID)      -> stsr regID, dst, selID
 *   __ldsr_rh(regID, selID, val) -> ldsr val, regID, selID */
#define __stsr(regID) __rh850_stsr((regID), 0)
#define __ldsr(regID, val) __rh850_ldsr((val), (regID), 0)
#define __stsr_rh(regID, selID) __rh850_stsr((regID), (selID))
#define __ldsr_rh(regID, selID, val) __rh850_ldsr((val), (regID), (selID))

/* Bit manipulation & atomic instructions (CC-RH names). */
#define __set1(addr, bit) __rh850_set1((addr), (bit))
#define __clr1(addr, bit) __rh850_clr1((addr), (bit))
#define __not1(addr, bit) __rh850_not1((addr), (bit))
#define __tst1(addr, bit) __rh850_tst1((addr), (bit))
#define __caxi(addr, cmp, newval)                                              \
  __rh850_caxi((volatile uint32_t *)(addr), (uint32_t)(cmp), (uint32_t)(newval))
#define __ldlw(addr) __rh850_ldlw((volatile uint32_t *)(addr))
#define __stcw(addr, val)                                                      \
  __rh850_stcw((volatile uint32_t *)(addr), (uint32_t)(val))

/* Interrupt control & critical-section helpers. */
#define __DI() __rh850_di()
#define __EI() __rh850_ei()
CCRH_INLINE void __disable(void) { __rh850_disable(); }
CCRH_INLINE void __enable(void) { __rh850_enable(); }
CCRH_INLINE uint32_t __disable_and_save(void) {
  return __rh850_disable_and_save();
}
CCRH_INLINE void __restore(uint32_t state) { __rh850_restore(state); }

/* Execution control & low-power wait. */
#define __nop() __rh850_nop()
#define __halt() __rh850_halt()
CCRH_INLINE void __wait(void) { __rh850_wait(); }
#define __snooze() __rh850_snooze()

/* Synchronization barriers & LL/SC reservation clear. */
#define __synce() __rh850_synce()
#define __synci() __rh850_synci()
#define __syncm() __rh850_syncm()
#define __syncp() __rh850_syncp()
#define __cll() __rh850_cll()

/* Cache maintenance & prefetch. */
#define __cache(op, addr) __rh850_cache((op), (addr))
#define __pref(op, addr) __rh850_pref((op), (addr))

CCRH_INLINE void __cache_chbii(const void *addr) { __rh850_cache_chbii(addr); }
CCRH_INLINE void __cache_cibii(const void *addr) { __rh850_cache_cibii(addr); }
CCRH_INLINE void __cache_cfali(const void *addr) { __rh850_cache_cfali(addr); }
CCRH_INLINE void __cache_cisti(const void *addr) { __rh850_cache_cisti(addr); }
CCRH_INLINE void __cache_cildi(const void *addr) { __rh850_cache_cildi(addr); }
CCRH_INLINE void __pref_i(const void *addr) { __rh850_pref_i(addr); }

/* Traps, system calls, and hypervisor operations. */
CCRH_INLINE void __trap0(void) { __rh850_trap0(); }
#define __fetrap(vec) __rh850_fetrap(vec)
#define __syscall(vec) __rh850_syscall(vec)
#define __callt(idx) __rh850_callt(idx)
#define __hvtrap(vec) __rh850_hvtrap(vec)

CCRH_INLINE void __ldm_gsr(const uint32_t *buf) { __rh850_ldm_gsr(buf); }
CCRH_INLINE void __stm_gsr(uint32_t *buf) { __rh850_stm_gsr(buf); }

/* Byte/halfword swap, bit search, and saturating arithmetic. */
#define __bsw(a) __rh850_bsw(a)
#define __bsh(a) __rh850_bsh(a)
#define __hsw(a) __rh850_hsw(a)
#define __hsh(a) __rh850_hsh(a)
#define __sch0r(a) __rh850_sch0r(a)
#define __sch1r(a) __rh850_sch1r(a)
#define __sch0l(a) __rh850_sch0l(a)
#define __sch1l(a) __rh850_sch1l(a)
#define __satadd(a, b) __rh850_satadd((a), (b))
#define __satsub(a, b) __rh850_satsub((a), (b))

#endif /* __RH850__ */

#ifdef __cplusplus
}
#endif

#endif /* _RUSTAUTO_CCRH_H */
