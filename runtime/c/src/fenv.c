#include <errno.h>
#include <fenv.h>
#include <stddef.h>

#if defined(__RH850__)
#include "rustauto_rh850.h"
#endif

#define RUSTAUTO_FENV_MAX_CORES 8u

const fenv_t _rustauto_fe_dfl_env = {0u, FE_TONEAREST};

/*
 * Per-core software <fenv.h> state used on host, soft-float targets, RH850
 * when PSW.CU0 is clear, and TriCore. On TriCore, FPU_TRAP_CON[30:26] are
 * read-only trap-capture bits and mtcr(PSW) is Supervisor-only and overwritten
 * on RET when COMPAT.RM == 1, so software state is maintained by default.
 */
static fenv_t g_fenv_state[RUSTAUTO_FENV_MAX_CORES];

static fenv_t *cur_fenv(void) {
  return &g_fenv_state[_rustauto_core_id() & (RUSTAUTO_FENV_MAX_CORES - 1u)];
}

#if defined(__RH850__) && defined(__RH850_FPU__)

/* RH850 PSW (SR5, 0) CU0 bit (bit 16) gates FPU coprocessor access. */
#define RH850_SR_PSW_REG          5
#define RH850_SR_PSW_SEL          0
#define RH850_PSW_CU0_MASK        (1u << 16)

/* RH850 FPSR (SR6, 0) rounding mode (RM, bits 19:18) and sticky flags (XP, bits 4:0). */
#define RH850_SR_FPSR_REG         6
#define RH850_SR_FPSR_SEL         0
#define RH850_FPSR_RM_SHIFT       18u
#define RH850_FPSR_RM_MASK        (0x3u << RH850_FPSR_RM_SHIFT)
#define RH850_FPSR_RM_TONEAREST   0u /* RN: round to nearest even */
#define RH850_FPSR_RM_TOWARDZERO  1u /* RZ: round toward zero */
#define RH850_FPSR_RM_UPWARD      2u /* RP: round toward +inf */
#define RH850_FPSR_RM_DOWNWARD    3u /* RM: round toward -inf */

#define RH850_FPSR_XP_I           (1u << 0) /* Inexact */
#define RH850_FPSR_XP_U           (1u << 1) /* Underflow */
#define RH850_FPSR_XP_O           (1u << 2) /* Overflow */
#define RH850_FPSR_XP_Z           (1u << 3) /* Division by zero */
#define RH850_FPSR_XP_V           (1u << 4) /* Invalid operation */

static int rh850_fpu_enabled(void) {
  return (__rh850_stsr(RH850_SR_PSW_REG, RH850_SR_PSW_SEL) &
          RH850_PSW_CU0_MASK) != 0u;
}

static uint32_t rh850_fe_to_hw_excepts(uint32_t excepts) {
  uint32_t hw = 0u;
  if (excepts & FE_INEXACT)
    hw |= RH850_FPSR_XP_I;
  if (excepts & FE_UNDERFLOW)
    hw |= RH850_FPSR_XP_U;
  if (excepts & FE_OVERFLOW)
    hw |= RH850_FPSR_XP_O;
  if (excepts & FE_DIVBYZERO)
    hw |= RH850_FPSR_XP_Z;
  if (excepts & FE_INVALID)
    hw |= RH850_FPSR_XP_V;
  return hw;
}

static uint32_t rh850_hw_to_fe_excepts(uint32_t fpsr) {
  uint32_t fe = 0u;
  if (fpsr & RH850_FPSR_XP_I)
    fe |= FE_INEXACT;
  if (fpsr & RH850_FPSR_XP_U)
    fe |= FE_UNDERFLOW;
  if (fpsr & RH850_FPSR_XP_O)
    fe |= FE_OVERFLOW;
  if (fpsr & RH850_FPSR_XP_Z)
    fe |= FE_DIVBYZERO;
  if (fpsr & RH850_FPSR_XP_V)
    fe |= FE_INVALID;
  return fe;
}

__attribute__((weak)) int _rustauto_fegetround(void) {
  if (!rh850_fpu_enabled())
    return cur_fenv()->round_mode;
  uint32_t rm = (__rh850_stsr(RH850_SR_FPSR_REG, RH850_SR_FPSR_SEL) &
                 RH850_FPSR_RM_MASK) >>
                RH850_FPSR_RM_SHIFT;
  switch (rm) {
  case RH850_FPSR_RM_TONEAREST:
    return FE_TONEAREST;
  case RH850_FPSR_RM_TOWARDZERO:
    return FE_TOWARDZERO;
  case RH850_FPSR_RM_UPWARD:
    return FE_UPWARD;
  case RH850_FPSR_RM_DOWNWARD:
    return FE_DOWNWARD;
  default:
    return FE_TONEAREST;
  }
}

__attribute__((weak)) int _rustauto_fesetround(int round) {
  uint32_t hw_rm;
  switch (round) {
  case FE_TONEAREST:
    hw_rm = RH850_FPSR_RM_TONEAREST;
    break;
  case FE_TOWARDZERO:
    hw_rm = RH850_FPSR_RM_TOWARDZERO;
    break;
  case FE_UPWARD:
    hw_rm = RH850_FPSR_RM_UPWARD;
    break;
  case FE_DOWNWARD:
    hw_rm = RH850_FPSR_RM_DOWNWARD;
    break;
  default:
    return -1;
  }
  if (!rh850_fpu_enabled()) {
    cur_fenv()->round_mode = round;
    return 0;
  }
  uint32_t fpsr = __rh850_stsr(RH850_SR_FPSR_REG, RH850_SR_FPSR_SEL);
  fpsr = (fpsr & ~RH850_FPSR_RM_MASK) | (hw_rm << RH850_FPSR_RM_SHIFT);
  __rh850_ldsr(fpsr, RH850_SR_FPSR_REG, RH850_SR_FPSR_SEL);
  __rh850_syncp();
  return 0;
}

__attribute__((weak)) int _rustauto_fetestexcept(int excepts) {
  if (!rh850_fpu_enabled())
    return (int)(cur_fenv()->excepts & (uint32_t)excepts & FE_ALL_EXCEPT);
  uint32_t fpsr = __rh850_stsr(RH850_SR_FPSR_REG, RH850_SR_FPSR_SEL);
  return (int)(rh850_hw_to_fe_excepts(fpsr) & (uint32_t)excepts &
               FE_ALL_EXCEPT);
}

__attribute__((weak)) int _rustauto_feclearexcept(int excepts) {
  uint32_t mask = (uint32_t)excepts & FE_ALL_EXCEPT;
  if (!rh850_fpu_enabled()) {
    cur_fenv()->excepts &= ~mask;
    return 0;
  }
  uint32_t hw_mask = rh850_fe_to_hw_excepts(mask);
  if (hw_mask != 0u) {
    uint32_t fpsr = __rh850_stsr(RH850_SR_FPSR_REG, RH850_SR_FPSR_SEL);
    fpsr &= ~hw_mask;
    __rh850_ldsr(fpsr, RH850_SR_FPSR_REG, RH850_SR_FPSR_SEL);
    __rh850_syncp();
  }
  return 0;
}

__attribute__((weak)) int _rustauto_feraiseexcept(int excepts) {
  uint32_t mask = (uint32_t)excepts & FE_ALL_EXCEPT;
  if (!rh850_fpu_enabled()) {
    cur_fenv()->excepts |= mask;
    return 0;
  }
  uint32_t hw_bits = rh850_fe_to_hw_excepts(mask);
  if (hw_bits != 0u) {
    uint32_t fpsr = __rh850_stsr(RH850_SR_FPSR_REG, RH850_SR_FPSR_SEL);
    fpsr |= hw_bits;
    __rh850_ldsr(fpsr, RH850_SR_FPSR_REG, RH850_SR_FPSR_SEL);
    __rh850_syncp();
  }
  return 0;
}

#else

__attribute__((weak)) int _rustauto_fegetround(void) {
  return cur_fenv()->round_mode;
}

__attribute__((weak)) int _rustauto_fesetround(int round) {
  if (round != FE_TONEAREST && round != FE_DOWNWARD &&
      round != FE_UPWARD && round != FE_TOWARDZERO)
    return -1;
  cur_fenv()->round_mode = round;
  return 0;
}

__attribute__((weak)) int _rustauto_fetestexcept(int excepts) {
  return (int)(cur_fenv()->excepts & (uint32_t)excepts & FE_ALL_EXCEPT);
}

__attribute__((weak)) int _rustauto_feclearexcept(int excepts) {
  cur_fenv()->excepts &= ~((uint32_t)excepts & FE_ALL_EXCEPT);
  return 0;
}

__attribute__((weak)) int _rustauto_feraiseexcept(int excepts) {
  cur_fenv()->excepts |= ((uint32_t)excepts & FE_ALL_EXCEPT);
  return 0;
}

#endif

int feclearexcept(int excepts) {
  return _rustauto_feclearexcept(excepts);
}

int fegetexceptflag(fexcept_t *flagp, int excepts) {
  if (!flagp)
    return -1;
  *flagp = (fexcept_t)_rustauto_fetestexcept(excepts);
  return 0;
}

int feraiseexcept(int excepts) {
  return _rustauto_feraiseexcept(excepts);
}

int fesetexceptflag(const fexcept_t *flagp, int excepts) {
  if (!flagp)
    return -1;
  uint32_t mask = (uint32_t)excepts & FE_ALL_EXCEPT;
  _rustauto_feclearexcept((int)mask);
  _rustauto_feraiseexcept((int)(*flagp & mask));
  return 0;
}

int fetestexcept(int excepts) {
  return _rustauto_fetestexcept(excepts);
}

int fegetround(void) {
  return _rustauto_fegetround();
}

int fesetround(int round) {
  return _rustauto_fesetround(round);
}

int fegetenv(fenv_t *envp) {
  if (!envp)
    return -1;
  envp->excepts = (uint32_t)_rustauto_fetestexcept((int)FE_ALL_EXCEPT);
  envp->round_mode = _rustauto_fegetround();
  return 0;
}

int feholdexcept(fenv_t *envp) {
  if (fegetenv(envp) != 0)
    return -1;
  return _rustauto_feclearexcept((int)FE_ALL_EXCEPT);
}

int fesetenv(const fenv_t *envp) {
  if (!envp)
    return -1;
  if (_rustauto_fesetround(envp->round_mode) != 0)
    return -1;
  _rustauto_feclearexcept((int)FE_ALL_EXCEPT);
  _rustauto_feraiseexcept((int)(envp->excepts & FE_ALL_EXCEPT));
  return 0;
}

int feupdateenv(const fenv_t *envp) {
  if (!envp)
    return -1;
  int raised = _rustauto_fetestexcept((int)FE_ALL_EXCEPT);
  if (fesetenv(envp) != 0)
    return -1;
  return _rustauto_feraiseexcept(raised);
}
