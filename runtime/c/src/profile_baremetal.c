/* Freestanding LLVM Raw Profile v10 writer for TriCore & RH850 bare-metal.
 * Emits bit-exact raw profile buffers consumable by `llvm-profdata merge` and
 * `llvm-cov report/show --show-mcdc-summary`. */

#include "rustauto_profile.h"
#include <stddef.h>
#include <string.h>

#define RUSTAUTO_PROF_RAW_MAGIC_32                                             \
  (((uint64_t)255 << 56) | ((uint64_t)'l' << 48) | ((uint64_t)'p' << 40) |     \
   ((uint64_t)'r' << 32) | ((uint64_t)'o' << 24) | ((uint64_t)'f' << 16) |     \
   ((uint64_t)'R' << 8) | (uint64_t)129)

#define RUSTAUTO_PROF_RAW_VERSION 10u
#define RUSTAUTO_IPVK_LAST 2u /* IPVK_VTableTarget = 2 in LLVM 22 */
#define RUSTAUTO_DATA_ENTRY_SIZE 48u /* 32-bit IntPtrT, align 8 */

/* Anchor referenced by LLVM-instrumented translation units. */
int __llvm_profile_runtime = 0;

/* Linker-script section boundaries (0 bytes when uninstrumented). */
extern const uint8_t __start___llvm_prf_data[];
extern const uint8_t __stop___llvm_prf_data[];
extern uint8_t __start___llvm_prf_cnts[];
extern uint8_t __stop___llvm_prf_cnts[];
extern uint8_t __start___llvm_prf_bits[];
extern uint8_t __stop___llvm_prf_bits[];
extern const uint8_t __start___llvm_prf_names[];
extern const uint8_t __stop___llvm_prf_names[];

typedef struct {
  uint64_t Magic;
  uint64_t Version;
  uint64_t BinaryIdsSize;
  uint64_t NumData;
  uint64_t PaddingBytesBeforeCounters;
  uint64_t NumCounters;
  uint64_t PaddingBytesAfterCounters;
  uint64_t NumBitmapBytes;
  uint64_t PaddingBytesAfterBitmapBytes;
  uint64_t NamesSize;
  uint64_t CountersDelta;
  uint64_t BitmapDelta;
  uint64_t NamesDelta;
  uint64_t NumVTables;
  uint64_t VNamesSize;
  uint64_t ValueKindLast;
} rustauto_prof_header_t;

static uint64_t pad8(uint64_t size) {
  uint64_t rem = size & 7u;
  return rem ? (8u - rem) : 0u;
}

uint64_t __llvm_profile_get_magic(void) { return RUSTAUTO_PROF_RAW_MAGIC_32; }

uint64_t __llvm_profile_get_version(void) { return RUSTAUTO_PROF_RAW_VERSION; }

uint64_t __llvm_profile_get_size_for_buffer(void) {
  uint64_t data_sz =
      (uint64_t)(uintptr_t)(__stop___llvm_prf_data - __start___llvm_prf_data);
  uint64_t cnts_sz =
      (uint64_t)(uintptr_t)(__stop___llvm_prf_cnts - __start___llvm_prf_cnts);
  uint64_t bits_sz =
      (uint64_t)(uintptr_t)(__stop___llvm_prf_bits - __start___llvm_prf_bits);
  uint64_t names_sz =
      (uint64_t)(uintptr_t)(__stop___llvm_prf_names - __start___llvm_prf_names);

  uint64_t num_data =
      (data_sz + RUSTAUTO_DATA_ENTRY_SIZE - 1u) / RUSTAUTO_DATA_ENTRY_SIZE;
  uint64_t data_padded = num_data * RUSTAUTO_DATA_ENTRY_SIZE;
  uint64_t cnts_pad = pad8(cnts_sz);
  uint64_t bits_pad = pad8(bits_sz);
  uint64_t names_pad = pad8(names_sz);

  return (uint64_t)sizeof(rustauto_prof_header_t) + data_padded + cnts_sz +
         cnts_pad + bits_sz + bits_pad + names_sz + names_pad;
}

void __llvm_profile_reset_counters(void) {
  size_t cnts_sz =
      (size_t)(uintptr_t)(__stop___llvm_prf_cnts - __start___llvm_prf_cnts);
  size_t bits_sz =
      (size_t)(uintptr_t)(__stop___llvm_prf_bits - __start___llvm_prf_bits);
  if (cnts_sz)
    memset(__start___llvm_prf_cnts, 0, cnts_sz);
  if (bits_sz)
    memset(__start___llvm_prf_bits, 0, bits_sz);
}

int __llvm_profile_write_buffer(char *Buffer) {
  if (!Buffer)
    return -1;

  uint64_t data_sz =
      (uint64_t)(uintptr_t)(__stop___llvm_prf_data - __start___llvm_prf_data);
  uint64_t cnts_sz =
      (uint64_t)(uintptr_t)(__stop___llvm_prf_cnts - __start___llvm_prf_cnts);
  uint64_t bits_sz =
      (uint64_t)(uintptr_t)(__stop___llvm_prf_bits - __start___llvm_prf_bits);
  uint64_t names_sz =
      (uint64_t)(uintptr_t)(__stop___llvm_prf_names - __start___llvm_prf_names);

  uint64_t num_data =
      (data_sz + RUSTAUTO_DATA_ENTRY_SIZE - 1u) / RUSTAUTO_DATA_ENTRY_SIZE;
  uint64_t data_padded = num_data * RUSTAUTO_DATA_ENTRY_SIZE;
  uint64_t num_cnts = (cnts_sz + 7u) / 8u;
  uint64_t cnts_pad = pad8(cnts_sz);
  uint64_t bits_pad = pad8(bits_sz);
  uint64_t names_pad = pad8(names_sz);

  uintptr_t data_begin = (uintptr_t)__start___llvm_prf_data;
  uintptr_t cnts_begin = (uintptr_t)__start___llvm_prf_cnts;
  uintptr_t bits_begin = (uintptr_t)__start___llvm_prf_bits;
  uintptr_t names_begin = (uintptr_t)__start___llvm_prf_names;

  rustauto_prof_header_t hdr;
  memset(&hdr, 0, sizeof(hdr));
  hdr.Magic = RUSTAUTO_PROF_RAW_MAGIC_32;
  hdr.Version = RUSTAUTO_PROF_RAW_VERSION;
  hdr.BinaryIdsSize = 0u;
  hdr.NumData = num_data;
  hdr.PaddingBytesBeforeCounters = 0u;
  hdr.NumCounters = num_cnts;
  hdr.PaddingBytesAfterCounters = cnts_pad;
  hdr.NumBitmapBytes = bits_sz;
  hdr.PaddingBytesAfterBitmapBytes = bits_pad;
  hdr.NamesSize = names_sz;
  hdr.CountersDelta = (uint64_t)(int64_t)(int32_t)(cnts_begin - data_begin);
  hdr.BitmapDelta = (uint64_t)(int64_t)(int32_t)(bits_begin - data_begin);
  hdr.NamesDelta = (uint64_t)names_begin;
  hdr.NumVTables = 0u;
  hdr.VNamesSize = 0u;
  hdr.ValueKindLast = RUSTAUTO_IPVK_LAST;

  uint8_t *dst = (uint8_t *)Buffer;
  memcpy(dst, &hdr, sizeof(hdr));
  dst += sizeof(hdr);

  if (data_sz)
    memcpy(dst, __start___llvm_prf_data, (size_t)data_sz);
  if (data_padded > data_sz)
    memset(dst + data_sz, 0, (size_t)(data_padded - data_sz));
  dst += data_padded;

  if (cnts_sz)
    memcpy(dst, __start___llvm_prf_cnts, (size_t)cnts_sz);
  if (cnts_pad)
    memset(dst + cnts_sz, 0, (size_t)cnts_pad);
  dst += cnts_sz + cnts_pad;

  if (bits_sz)
    memcpy(dst, __start___llvm_prf_bits, (size_t)bits_sz);
  if (bits_pad)
    memset(dst + bits_sz, 0, (size_t)bits_pad);
  dst += bits_sz + bits_pad;

  if (names_sz)
    memcpy(dst, __start___llvm_prf_names, (size_t)names_sz);
  if (names_pad)
    memset(dst + names_sz, 0, (size_t)names_pad);

  return 0;
}
