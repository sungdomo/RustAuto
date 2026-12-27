#include <stdint.h>
#include "IfxCpu_IntrinsicsRustAuto.h"

__near volatile uint32_t g_near_init = 0x1234u;
__attribute__((section(".zbss"))) volatile uint32_t g_near_bss;

uint32_t __rustauto_crt_start(void) {
  uint32_t mask = 0u;
  if (g_near_init == 0x1234u)
    mask |= 1u;
  if (g_near_bss == 0u)
    mask |= 2u;
  g_near_init += 0x100u;
  g_near_bss = 0x55u;
  if (g_near_init == 0x1334u && g_near_bss == 0x55u)
    mask |= 4u;
  return mask;
}
