#include <stdint.h>

extern uint32_t illd_run_all(void);
extern uint32_t illd_driver_sim_run(void);

volatile uint32_t *const g_mbox = (volatile uint32_t *)0x70030000u;

/* Entry stub called by start_ram.s (TC4D9XP) or start_qemu.s (tc37x). */
uint32_t rust_main(void) {
  uint32_t mask = illd_run_all();
  uint32_t drv = illd_driver_sim_run();
  return (drv == 0x7u) ? mask : 0u;
}

uint32_t illd_hil_main(void) {
  uint32_t mask = illd_run_all();
  uint32_t drv = illd_driver_sim_run();
  uint32_t ok = (mask == 0x3FFu && drv == 0x7u) ? 1u : 0u;
  g_mbox[0] = 0x111D4D90u;
  g_mbox[1] = mask;
  g_mbox[2] = 0x3FFu;
  g_mbox[3] = ok;
  return ok ? mask : 0u;
}
