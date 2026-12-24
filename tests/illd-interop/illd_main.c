#include <stdint.h>

extern uint32_t illd_run_all(void);

volatile uint32_t *const g_mbox = (volatile uint32_t *)0x70030000u;

/* Entry stub called by start_ram.s (TC4D9XP) or start_qemu.s (tc37x). */
uint32_t rust_main(void) {
  uint32_t mask = illd_run_all();
  return mask;
}

uint32_t illd_hil_main(void) {
  uint32_t mask = illd_run_all();
  g_mbox[0] = 0x111D4D90u;
  g_mbox[1] = mask;
  g_mbox[2] = 0x3FFu;
  g_mbox[3] = (mask == 0x3FFu) ? 1u : 0u;
  return mask;
}
