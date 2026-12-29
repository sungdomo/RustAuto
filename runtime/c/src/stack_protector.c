#include <stdint.h>
#include <stdlib.h>

/*
 * Default terminator stack canary (little-endian bytes: 0xFF, 0x0D, 0x0A, 0x00).
 * Non-zero so accidental zero-initialized memory cannot match, with a NUL high
 * byte to terminate string over-reads and a non-NUL low byte so off-by-one NUL
 * writes are detected. Weak linkage allows BSP startup code to override the
 * symbol or initialize it at boot before calling stack-protected functions.
 */
__attribute__((weak)) uintptr_t __stack_chk_guard = (uintptr_t)0x000A0DFFu;

__attribute__((weak, noreturn)) void __stack_chk_fail(void) {
  abort();
}
