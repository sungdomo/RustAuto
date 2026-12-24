#include <stddef.h>
#include <stdint.h>

#include "vendor_bench.h"

void *memset(void *dst, int c, size_t n) {
  unsigned char *p = (unsigned char *)dst;
  while (n-- > 0) {
    *p++ = (unsigned char)c;
  }
  return dst;
}

extern uint32_t __MAILBOX_BEGIN[];

struct BenchMailbox {
  uint32_t magic;
  uint32_t coremark_crc;
  uint32_t coremark_ccnt;
  uint32_t coremark_icnt;
  uint32_t crc32_crc;
  uint32_t crc32_ccnt;
  uint32_t crc32_icnt;
  uint32_t fir_crc;
  uint32_t fir_ccnt;
  uint32_t fir_icnt;
  uint32_t dfpu_crc;
  uint32_t dfpu_ccnt;
  uint32_t dfpu_icnt;
  uint32_t cctrl_active;
  uint32_t reserved0;
  uint32_t reserved1;
};

static inline uint32_t mfcr_cctrl(void) {
  uint32_t v;
  __asm__ volatile("mfcr %0, 0xFC00" : "=d"(v));
  return v;
}

static inline void mtcr_cctrl(uint32_t v) {
  __asm__ volatile("mtcr 0xFC00, %0\n\tisync" : : "d"(v) : "memory");
}

static inline uint32_t mfcr_ccnt(void) {
  uint32_t v;
  __asm__ volatile("mfcr %0, 0xFC04" : "=d"(v));
  return v;
}

static inline uint32_t mfcr_icnt(void) {
  uint32_t v;
  __asm__ volatile("mfcr %0, 0xFC08" : "=d"(v));
  return v;
}

static inline void reset_counters(void) {
  uint32_t z = 0u;
  __asm__ volatile("mtcr 0xFC04, %0\n\tmtcr 0xFC08, %0\n\tisync" : : "d"(z) : "memory");
}

static uint32_t run_one(uint32_t (*fn)(uint32_t), uint32_t iters, uint32_t *out_ccnt,
                        uint32_t *out_icnt) {
  volatile uint32_t arg = iters;
  reset_counters();
  uint32_t c0 = mfcr_ccnt();
  uint32_t i0 = mfcr_icnt();
  uint32_t crc = fn(arg);
  __asm__ volatile("isync" ::: "memory");
  uint32_t c1 = mfcr_ccnt();
  uint32_t i1 = mfcr_icnt();
  *out_ccnt = c1 - c0;
  *out_icnt = i1 - i0;
  return crc;
}

int rust_main(void) {
  volatile struct BenchMailbox *mb = (volatile struct BenchMailbox *)__MAILBOX_BEGIN;
  uint32_t orig_cctrl = mfcr_cctrl();
  mtcr_cctrl(orig_cctrl | 0x2u);
  uint32_t active = mfcr_cctrl();

  uint32_t cc = 0u, ic = 0u;
  mb->coremark_crc = run_one(bench_coremark, 8u, &cc, &ic);
  mb->coremark_ccnt = cc;
  mb->coremark_icnt = ic;

  mb->crc32_crc = run_one(bench_crc32, 16u, &cc, &ic);
  mb->crc32_ccnt = cc;
  mb->crc32_icnt = ic;

  mb->fir_crc = run_one(bench_fir, 16u, &cc, &ic);
  mb->fir_ccnt = cc;
  mb->fir_icnt = ic;

  mb->dfpu_crc = run_one(bench_dfpu, 32u, &cc, &ic);
  mb->dfpu_ccnt = cc;
  mb->dfpu_icnt = ic;

  mb->cctrl_active = active;
  mb->reserved0 = 0u;
  mb->reserved1 = 0u;
  mtcr_cctrl(orig_cctrl);
  __asm__ volatile("dsync" ::: "memory");
  mb->magic = 0xBE4C04D9u;
  return 0;
}
