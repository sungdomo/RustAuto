#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>

extern uintptr_t ra_stack_chk_guard;
extern void ra_stack_chk_fail(void) __attribute__((noreturn));

static jmp_buf g_abort_jmp;
static volatile int g_abort_calls = 0;

/* Strong override of ra_abort() to verify weak __stack_chk_fail delegates to abort(). */
__attribute__((noreturn)) void ra_abort(void) {
  g_abort_calls++;
  longjmp(g_abort_jmp, 134);
}

int main(void) {
  if (ra_stack_chk_guard != (uintptr_t)0x000A0DFFu) {
    fprintf(stderr, "unexpected default canary: 0x%lx\n",
            (unsigned long)ra_stack_chk_guard);
    return 1;
  }

  int code = setjmp(g_abort_jmp);
  if (code == 0) {
    ra_stack_chk_fail();
  }

  if (code != 134 || g_abort_calls != 1) {
    fprintf(stderr, "expected ra_stack_chk_fail -> ra_abort (code=%d calls=%d)\n",
            code, g_abort_calls);
    return 2;
  }

  return 0;
}
