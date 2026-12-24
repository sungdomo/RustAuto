#ifndef RUSTAUTO_VENDOR_BENCH_H
#define RUSTAUTO_VENDOR_BENCH_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

uint32_t bench_coremark(uint32_t iters);
uint32_t bench_crc32(uint32_t iters);
uint32_t bench_fir(uint32_t iters);
uint32_t bench_dfpu(uint32_t iters);

#ifdef __cplusplus
}
#endif

#endif
