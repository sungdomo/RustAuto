/* Realistic multi-module Infineon AURIX iLLD-style driver fixture compiled
 * with -std=c11 -Wall -Werror -ffreestanding -fno-builtin. */
#include <stdint.h>
#include "IfxCpu_IntrinsicsRustAuto.h"

typedef struct {
  Ifx_UReg_32Bit P0 : 1;
  Ifx_UReg_32Bit P1 : 1;
  Ifx_UReg_32Bit P2 : 1;
  Ifx_UReg_32Bit P3 : 1;
  Ifx_UReg_32Bit reserved : 28;
} Ifx_P_OUT_Bits;

typedef union {
  Ifx_UReg_32Bit U;
  Ifx_SReg_32Bit I;
  Ifx_P_OUT_Bits B;
} Ifx_P_OUT;

typedef struct {
  Ifx_UReg_32Bit EN : 1;
  Ifx_UReg_32Bit DIV : 7;
  Ifx_UReg_32Bit CMP : 24;
} Ifx_STM_CMP_Bits;

typedef union {
  Ifx_UReg_32Bit U;
  Ifx_STM_CMP_Bits B;
} Ifx_STM_CMP;

__a0 volatile Ifx_P_OUT g_sim_port_out = {.U = 0u};
__a1 IFX_CONST Ifx_UReg_32Bit g_sim_cal_div = 5u;
IFX_ALIGN(64) volatile Ifx_UReg_8Bit g_sim_dma_buf[64];

IFX_NOINLINE uint32_t illd_driver_sim_run(void) {
  uint32_t ok = 0u;

  /* 1. Port OUT bitfield manipulation + STM compare config */
  g_sim_port_out.U = 0u;
  g_sim_port_out.B.P0 = 1u;
  g_sim_port_out.B.P2 = 1u;
  Ifx_STM_CMP cmp;
  cmp.U = 0u;
  cmp.B.EN = 1u;
  cmp.B.DIV = g_sim_cal_div;
  cmp.B.CMP = 0x1234u;
  if (g_sim_port_out.U == 0x5u && cmp.U == ((0x1234u << 8) | (5u << 1) | 1u))
    ok |= (1u << 0);

  /* 2. IFX_ALIGN(64) DMA buffer check */
  if ((((uintptr_t)g_sim_dma_buf) & 63u) == 0u) {
    g_sim_dma_buf[0] = 0xA5u;
    g_sim_dma_buf[63] = 0x5Au;
    if (g_sim_dma_buf[0] == 0xA5u && g_sim_dma_buf[63] == 0x5Au)
      ok |= (1u << 1);
  }

  /* 3. Extended iLLD intrinsics */
  if (__absdif(10, 25) == 15 && __abss(-12) == 12 &&
      __abss((int32_t)0x80000000u) == 0x7FFFFFFF &&
      __parity(0x7u) == 1u && __parity(0x3u) == 0u &&
      __rol(0x80000001u, 1u) == 0x00000003u &&
      __ror(0x80000001u, 1u) == 0xC0000000u &&
      __clo(0xF0000000u) == 4u && __cls(-1) == 31u)
    ok |= (1u << 2);

  return ok;
}
