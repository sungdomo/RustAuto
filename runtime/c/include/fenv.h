#ifndef _RUSTAUTO_FENV_H
#define _RUSTAUTO_FENV_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef uint32_t fexcept_t;

typedef struct {
  uint32_t excepts;
  int round_mode;
} fenv_t;

#define FE_INVALID    0x01u
#define FE_DIVBYZERO  0x04u
#define FE_OVERFLOW   0x08u
#define FE_UNDERFLOW  0x10u
#define FE_INEXACT    0x20u
#define FE_ALL_EXCEPT (FE_INVALID | FE_DIVBYZERO | FE_OVERFLOW | FE_UNDERFLOW | FE_INEXACT)

#define FE_TONEAREST  0
#define FE_DOWNWARD   1
#define FE_UPWARD     2
#define FE_TOWARDZERO 3

extern const fenv_t _rustauto_fe_dfl_env;
#define FE_DFL_ENV (&_rustauto_fe_dfl_env)

/* Weak overridable bare-metal FPU hooks. */
int _rustauto_fegetround(void);
int _rustauto_fesetround(int round);
int _rustauto_fetestexcept(int excepts);
int _rustauto_feclearexcept(int excepts);
int _rustauto_feraiseexcept(int excepts);

int feclearexcept(int excepts);
int fegetexceptflag(fexcept_t *flagp, int excepts);
int feraiseexcept(int excepts);
int fesetexceptflag(const fexcept_t *flagp, int excepts);
int fetestexcept(int excepts);

int fegetround(void);
int fesetround(int round);

int fegetenv(fenv_t *envp);
int feholdexcept(fenv_t *envp);
int fesetenv(const fenv_t *envp);
int feupdateenv(const fenv_t *envp);

#ifdef __cplusplus
}
#endif

#endif
