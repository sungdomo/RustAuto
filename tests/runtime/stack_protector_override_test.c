#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>

static jmp_buf g_override_jmp;
static volatile int g_custom_fail_calls = 0;

/* Strong definitions overriding weak runtime symbols without duplicate-symbol errors. */
uintptr_t ra_stack_chk_guard = (uintptr_t)0x5A3C96E1u;

__attribute__((noreturn)) void ra_stack_chk_fail(void) {
  g_custom_fail_calls++;
  longjmp(g_override_jmp, 77);
}

/* Strong stub for ra_abort() that must NOT be called when ra_stack_chk_fail is overridden. */
__attribute__((noreturn)) void ra_abort(void) {
  longjmp(g_override_jmp, 134);
}

int main(void) {
  if (ra_stack_chk_guard != (uintptr_t)0x5A3C96E1u) {
    fprintf(stderr, "expected overridden canary 0x5A3C96E1, got 0x%lx\n",
            (unsigned long)ra_stack_chk_guard);
    return 1;
  }

  int code = setjmp(g_override_jmp);
  if (code == 0) {
    ra_stack_chk_fail();
  }

  if (code != 77 || g_custom_fail_calls != 1) {
    fprintf(stderr, "expected strong ra_stack_chk_fail override (code=%d calls=%d)\n",
            code, g_custom_fail_calls);
    return 2;
  }

  return 0;
}
