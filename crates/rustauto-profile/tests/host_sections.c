#include <stddef.h>
#include <stdint.h>

/* Synthetic LLVM Raw Profile v10 sections for host unit testing of
 * runtime/c/src/profile_baremetal.c through crates/rustauto-profile.
 * Sizes intentionally include non-8-byte-aligned bitmap and names lengths
 * to exercise 8-byte alignment padding in both single-buffer and streaming APIs. */

static const uint8_t g_prf_data_storage[96] __attribute__((used)) = {
    0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88,
    0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08,
    0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x10, 0x20,
    0x30, 0x40, 0x50, 0x60, 0x70, 0x80, 0x90, 0xa0,
    0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x1f,
    0x2f, 0x3f, 0x4f, 0x5f, 0x6f, 0x7f, 0x8f, 0x9f,
    0xde, 0xad, 0xbe, 0xef, 0xca, 0xfe, 0xba, 0xbe,
    0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0,
    0x01, 0x11, 0x21, 0x31, 0x41, 0x51, 0x61, 0x71,
    0x81, 0x91, 0xa1, 0xb1, 0xc1, 0xd1, 0xe1, 0xf1,
    0x02, 0x12, 0x22, 0x32, 0x42, 0x52, 0x62, 0x72,
    0x82, 0x92, 0xa2, 0xb2, 0xc2, 0xd2, 0xe2, 0xf2,
};

static uint64_t g_prf_cnts_storage[4] __attribute__((used)) = {1u, 2u, 3u, 4u};
static uint8_t g_prf_bits_storage[5] __attribute__((used)) = {0x0f, 0x55, 0xaa, 0x33, 0xc3};
static const uint8_t g_prf_names_storage[13] __attribute__((used)) = {
    'r', 'u', 's', 't', '_', 'm', 'c', 'd', 'c', '_', 'f', 'n', 0
};

/* Expose linker-style __start_* / __stop_* boundary symbols via asm labels. */
__asm__(
    ".globl __start___llvm_prf_data\n"
    ".set __start___llvm_prf_data, g_prf_data_storage\n"
    ".globl __stop___llvm_prf_data\n"
    ".set __stop___llvm_prf_data, g_prf_data_storage + 96\n"
    ".globl __start___llvm_prf_cnts\n"
    ".set __start___llvm_prf_cnts, g_prf_cnts_storage\n"
    ".globl __stop___llvm_prf_cnts\n"
    ".set __stop___llvm_prf_cnts, g_prf_cnts_storage + 32\n"
    ".globl __start___llvm_prf_bits\n"
    ".set __start___llvm_prf_bits, g_prf_bits_storage\n"
    ".globl __stop___llvm_prf_bits\n"
    ".set __stop___llvm_prf_bits, g_prf_bits_storage + 5\n"
    ".globl __start___llvm_prf_names\n"
    ".set __start___llvm_prf_names, g_prf_names_storage\n"
    ".globl __stop___llvm_prf_names\n"
    ".set __stop___llvm_prf_names, g_prf_names_storage + 13\n"
);

static _Thread_local uint32_t g_thread_prof_lock_held = 0u;
static uint64_t g_prof_lock_acquisitions = 0u;
static uint64_t g_prof_locked_copy_bytes = 0u;
static uint64_t g_prof_unlocked_copy_bytes = 0u;

void rustauto_test_on_prof_lock(void) {
  g_thread_prof_lock_held++;
  __atomic_fetch_add(&g_prof_lock_acquisitions, 1u, __ATOMIC_RELAXED);
}

void rustauto_test_on_prof_unlock(void) {
  if (g_thread_prof_lock_held > 0u) {
    g_thread_prof_lock_held--;
  }
}

void rustauto_test_on_prof_copy(size_t len) {
  if (g_thread_prof_lock_held > 0u) {
    __atomic_fetch_add(&g_prof_locked_copy_bytes, (uint64_t)len,
                       __ATOMIC_RELAXED);
  } else {
    __atomic_fetch_add(&g_prof_unlocked_copy_bytes, (uint64_t)len,
                       __ATOMIC_RELAXED);
  }
}

void rustauto_test_reset_lock_stats(void) {
  __atomic_store_n(&g_prof_lock_acquisitions, 0u, __ATOMIC_RELAXED);
  __atomic_store_n(&g_prof_locked_copy_bytes, 0u, __ATOMIC_RELAXED);
  __atomic_store_n(&g_prof_unlocked_copy_bytes, 0u, __ATOMIC_RELAXED);
}

uint64_t rustauto_test_get_lock_count(void) {
  return __atomic_load_n(&g_prof_lock_acquisitions, __ATOMIC_RELAXED);
}

uint64_t rustauto_test_get_locked_copy_bytes(void) {
  return __atomic_load_n(&g_prof_locked_copy_bytes, __ATOMIC_RELAXED);
}

uint64_t rustauto_test_get_unlocked_copy_bytes(void) {
  return __atomic_load_n(&g_prof_unlocked_copy_bytes, __ATOMIC_RELAXED);
}

uint32_t rustauto_test_is_prof_locked(void) { return g_thread_prof_lock_held; }

void rustauto_test_set_counter(size_t idx, uint64_t val) {
  if (idx < 4u) {
    __atomic_store_n(&g_prf_cnts_storage[idx], val, __ATOMIC_RELAXED);
  }
}

uint64_t rustauto_test_get_counter(size_t idx) {
  if (idx < 4u) {
    return __atomic_load_n(&g_prf_cnts_storage[idx], __ATOMIC_RELAXED);
  }
  return 0u;
}

void rustauto_test_set_bitmap(size_t idx, uint8_t val) {
  if (idx < 5u) {
    __atomic_store_n(&g_prf_bits_storage[idx], val, __ATOMIC_RELAXED);
  }
}

uint8_t rustauto_test_get_bitmap(size_t idx) {
  if (idx < 5u) {
    return __atomic_load_n(&g_prf_bits_storage[idx], __ATOMIC_RELAXED);
  }
  return 0u;
}
