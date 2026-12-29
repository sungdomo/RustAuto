#include <errno.h>
#include <fenv.h>
#include <stddef.h>

#define RUSTAUTO_FENV_MAX_CORES 8u

const fenv_t _rustauto_fe_dfl_env = {0u, FE_TONEAREST};

static fenv_t g_fenv_state[RUSTAUTO_FENV_MAX_CORES];

static fenv_t *cur_fenv(void) {
  return &g_fenv_state[_rustauto_core_id() & (RUSTAUTO_FENV_MAX_CORES - 1u)];
}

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
