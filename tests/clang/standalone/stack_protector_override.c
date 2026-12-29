#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>

/* Strong BSP/user override of weak __stack_chk_fail in libc.a. */
__attribute__((noreturn)) void __stack_chk_fail(void) {
  _Exit(77);
}

__attribute__((noinline)) static void corrupt_stack(volatile uint32_t *p,
                                                    size_t count) {
  for (size_t i = 0; i < count; ++i) {
    p[i] = 0xCAFEBABEu;
  }
}

__attribute__((noinline)) static int trigger_overflow(void) {
  volatile uint32_t buf[4] = {1u, 2u, 3u, 4u};
  /* Overwrite past buf into the adjacent stack-protector canary slot. */
  corrupt_stack(buf, 8u);
  return (int)buf[0];
}

int main(void) {
  return trigger_overflow();
}
