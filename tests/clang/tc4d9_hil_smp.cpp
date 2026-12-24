#include <cstdint>
#include <cstdlib>
#include <errno.h>

#include "rustauto_lock.h"

extern "C" {
extern uint32_t __MAILBOX_BEGIN[];
extern int __rustauto_crt_start(void);
extern int rust_main(void) { return __rustauto_crt_start(); }
extern uint64_t __atomic_fetch_add_8(volatile uint64_t *ptr, uint64_t val, int model);
extern void __tc4d9_cpu1_entry(void);
extern void cpu1_main(void);
}

extern "C" uint32_t _rustauto_core_id(void) {
  uint32_t id = 0;
  __asm__ volatile("mfcr %0, $core_id" : "=d"(id));
  return id & 0x7u;
}

__asm__(
    ".section .text.cpu1_entry,\"ax\",@progbits\n"
    ".globl __tc4d9_cpu1_entry\n"
    ".p2align 2\n"
    ".type __tc4d9_cpu1_entry,@function\n"
    "__tc4d9_cpu1_entry:\n"
    "  disable\n"
    "  movh d9, 0x6000\n"
    "  mov d0, 0\n"
    "  mov d5, d9\n"
    "  addi d6, d9, 0x4000\n"
    ".Lcpu1_zero:\n"
    "  jge.u d5, d6, .Lcpu1_zero_done\n"
    "  mov.a a2, d5\n"
    "  st.w [a2]0, d0\n"
    "  addi d5, d5, 4\n"
    "  j .Lcpu1_zero\n"
    ".Lcpu1_zero_done:\n"
    "  addi d1, d9, 0x2000\n"
    "  mov.a a10, d1\n"
    "  mtcr 0xFE28, d1\n"
    "  isync\n"
    "  addi d1, d9, 0x2000\n"
    "  addi d2, d9, 0x4000\n"
    "  mov d8, 16\n"
    "  extr.u d3, d1, 28, 4\n"
    "  sh d4, d3, d8\n"
    "  extr.u d5, d1, 6, 16\n"
    "  or d6, d4, d5\n"
    "  mtcr 0xFE00, d0\n"
    "  mtcr 0xFE38, d6\n"
    ".Lcpu1_csa:\n"
    "  addi d7, d1, 64\n"
    "  jge.u d7, d2, .Lcpu1_csa_last\n"
    "  extr.u d3, d7, 28, 4\n"
    "  sh d4, d3, d8\n"
    "  extr.u d5, d7, 6, 16\n"
    "  or d6, d4, d5\n"
    "  mov.a a2, d1\n"
    "  st.w [a2]0, d6\n"
    "  mov d1, d7\n"
    "  j .Lcpu1_csa\n"
    ".Lcpu1_csa_last:\n"
    "  mov.a a2, d1\n"
    "  st.w [a2]0, d0\n"
    "  addi d1, d1, -128\n"
    "  extr.u d3, d1, 28, 4\n"
    "  sh d4, d3, d8\n"
    "  extr.u d5, d1, 6, 16\n"
    "  or d6, d4, d5\n"
    "  mtcr 0xFE3C, d6\n"
    "  dsync\n"
    "  isync\n"
    "  movh d1, hi:_SMALL_DATA_\n"
    "  addi d1, d1, lo:_SMALL_DATA_\n"
    "  mov.a a0, d1\n"
    "  movh d1, hi:_SMALL_DATA2_\n"
    "  addi d1, d1, lo:_SMALL_DATA2_\n"
    "  mov.a a1, d1\n"
    "  movh d1, hi:_SMALL_DATA3_\n"
    "  addi d1, d1, lo:_SMALL_DATA3_\n"
    "  mov.a a8, d1\n"
    "  movh d1, hi:_SMALL_DATA4_\n"
    "  addi d1, d1, lo:_SMALL_DATA4_\n"
    "  mov.a a9, d1\n"
    "  call cpu1_main\n"
    ".Lcpu1_park:\n"
    "  wait\n"
    "  j .Lcpu1_park\n");

static volatile uint32_t g_cpu1_ready = 0u;
static volatile uint32_t g_go = 0u;
static volatile uint32_t g_errno_barrier = 0u;
static volatile uint32_t g_cpu1_done = 0u;

static rustauto_spinlock_t g_test_lock = RUSTAUTO_SPINLOCK_INIT;
static volatile uint32_t g_shared_lock_sum = 0u;
static volatile uint64_t g_shared_atomic64 = 0x00000001FFFFFFE0ULL;

static volatile uint32_t g_cpu1_id = 0xFFFFFFFFu;
static volatile uint32_t g_cpu1_errno = 0u;
static volatile uint32_t g_cpu1_heap_ok = 0u;
static volatile uint32_t g_cpu1_eh_sum = 0u;

struct SmpMailbox {
  uint32_t magic;
  uint32_t cpu0_id;
  uint32_t cpu1_id;
  uint32_t shared_lock_sum;
  uint32_t cpu0_errno;
  uint32_t cpu1_errno;
  uint32_t cpu0_heap_ok;
  uint32_t cpu1_heap_ok;
  uint32_t cpu0_eh_sum;
  uint32_t cpu1_eh_sum;
  uint32_t atomic64_lo;
  uint32_t atomic64_hi;
};

__attribute__((noinline)) static void raise_val(uint32_t v) { throw v; }

static uint32_t run_heap_stress(uint32_t seed) {
  uint32_t ok = 0u;
  for (uint32_t i = 0u; i < 64u; ++i) {
    uint32_t *p = static_cast<uint32_t *>(std::malloc(16u));
    if (!p)
      continue;
    uint32_t pat = seed ^ (i * 0x1020304u);
    p[0] = pat;
    p[3] = ~pat;
    if (p[0] == pat && p[3] == ~pat)
      ok++;
    std::free(p);
  }
  return ok;
}

static uint32_t run_eh_stress(uint32_t scale) {
  uint32_t sum = 0u;
  for (volatile uint32_t i = 1u; i <= 20u; ++i) {
    try {
      uint32_t iv = i * scale;
      raise_val(iv);
    } catch (uint32_t v) {
      sum += v;
    }
  }
  return sum;
}

static void run_shared_stress() {
  for (uint32_t i = 0u; i < 2000u; ++i) {
    rustauto_spin_lock(&g_test_lock);
    g_shared_lock_sum = g_shared_lock_sum + 1u;
    rustauto_spin_unlock(&g_test_lock);
  }
  for (uint32_t i = 0u; i < 1000u; ++i)
    (void)__atomic_fetch_add_8(&g_shared_atomic64, 1ULL, __ATOMIC_SEQ_CST);
}

extern "C" void cpu1_main(void) {
  g_cpu1_id = _rustauto_core_id();
  __atomic_store_n(&g_cpu1_ready, 1u, __ATOMIC_RELEASE);
  while (__atomic_load_n(&g_go, __ATOMIC_ACQUIRE) == 0u)
    __asm__ volatile("" ::: "memory");

  errno = 202;
  __atomic_fetch_add(&g_errno_barrier, 1u, __ATOMIC_ACQ_REL);
  while (__atomic_load_n(&g_errno_barrier, __ATOMIC_ACQUIRE) < 2u)
    __asm__ volatile("" ::: "memory");
  g_cpu1_errno = static_cast<uint32_t>(errno);

  run_shared_stress();
  g_cpu1_heap_ok = run_heap_stress(0xC1000000u);
  g_cpu1_eh_sum = run_eh_stress(10u);

  __asm__ volatile("dsync" ::: "memory");
  __atomic_store_n(&g_cpu1_done, 0xC1D04E01u, __ATOMIC_RELEASE);
}

static void unlock_if_default(uint32_t addr) {
  volatile uint32_t *r = reinterpret_cast<volatile uint32_t *>(addr);
  if (*r == 0x10000003u)
    *r = 0x1000003Fu;
}

static void unlock_cpu0_cpu1_apus() {
  for (uint32_t cpu = 0u; cpu < 2u; ++cpu) {
    uint32_t base = 0xF8800000u + cpu * 0x40000u;
    unlock_if_default(base + 0xE020u);
    unlock_if_default(base + 0xE060u);
    unlock_if_default(base + 0xE0A0u);
    unlock_if_default(base + 0xE0E0u);
    for (uint32_t i = 0u; i <= 32u; ++i)
      unlock_if_default(base + 0xE200u + i * 0x20u);
  }
  __asm__ volatile("dsync\n\tisync" ::: "memory");
}

int main() {
  volatile SmpMailbox *mb = reinterpret_cast<volatile SmpMailbox *>(__MAILBOX_BEGIN);
  uint32_t cpu0_id = _rustauto_core_id();

  unlock_cpu0_cpu1_apus();

  /* Wake CPU1 directly at __tc4d9_cpu1_entry (PSPR0). */
  *reinterpret_cast<volatile uint32_t *>(0xF885FE08u) =
      static_cast<uint32_t>(reinterpret_cast<uintptr_t>(&__tc4d9_cpu1_entry));
  __asm__ volatile("dsync\n\tisync" ::: "memory");
  *reinterpret_cast<volatile uint32_t *>(0xF885FE60u) = 0u;
  __asm__ volatile("dsync\n\tisync" ::: "memory");

  uint32_t wait_loops = 0u;
  while (__atomic_load_n(&g_cpu1_ready, __ATOMIC_ACQUIRE) == 0u && wait_loops < 2000000u)
    wait_loops++;

  if (__atomic_load_n(&g_cpu1_ready, __ATOMIC_ACQUIRE) == 0u) {
    mb->cpu0_id = cpu0_id;
    mb->cpu1_id = 0xDEAD0001u;
    __asm__ volatile("dsync" ::: "memory");
    mb->magic = 0xFA11C101u;
    return 1;
  }

  __atomic_store_n(&g_go, 1u, __ATOMIC_RELEASE);

  errno = 101;
  __atomic_fetch_add(&g_errno_barrier, 1u, __ATOMIC_ACQ_REL);
  while (__atomic_load_n(&g_errno_barrier, __ATOMIC_ACQUIRE) < 2u)
    __asm__ volatile("" ::: "memory");
  uint32_t cpu0_errno = static_cast<uint32_t>(errno);

  run_shared_stress();
  uint32_t cpu0_heap_ok = run_heap_stress(0xC0000000u);
  uint32_t cpu0_eh_sum = run_eh_stress(1u);

  while (__atomic_load_n(&g_cpu1_done, __ATOMIC_ACQUIRE) != 0xC1D04E01u)
    __asm__ volatile("" ::: "memory");

  uint64_t final_a64 = g_shared_atomic64;
  mb->cpu0_id = cpu0_id;
  mb->cpu1_id = g_cpu1_id;
  mb->shared_lock_sum = g_shared_lock_sum;
  mb->cpu0_errno = cpu0_errno;
  mb->cpu1_errno = g_cpu1_errno;
  mb->cpu0_heap_ok = cpu0_heap_ok;
  mb->cpu1_heap_ok = g_cpu1_heap_ok;
  mb->cpu0_eh_sum = cpu0_eh_sum;
  mb->cpu1_eh_sum = g_cpu1_eh_sum;
  mb->atomic64_lo = static_cast<uint32_t>(final_a64 & 0xFFFFFFFFu);
  mb->atomic64_hi = static_cast<uint32_t>(final_a64 >> 32);
  __asm__ volatile("dsync" ::: "memory");
  mb->magic = 0x534D5031u; /* "SMP1" */
  return 0;
}
