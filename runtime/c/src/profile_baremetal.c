/* Freestanding LLVM Raw Profile v10 writer for TriCore & RH850 bare-metal.
 * Emits bit-exact raw profile buffers consumable by `llvm-profdata merge` and
 * `llvm-cov report/show --show-mcdc-summary`.
 *
 * Hardened for ISO 26262-6 ASIL D:
 *  - Zero heap allocation.
 *  - Length-checked buffer serialization (`rustauto_profile_write_buffer`).
 *  - Chunked streaming (`rustauto_profile_stream`) for RAM-constrained MCUs.
 *  - Interrupt masking + SMP spinlock (`rustauto_lock.h`) to prevent torn
 *    snapshots and recursive ISR lock deadlocks. */

#include "rustauto_profile.h"
#include "rustauto_lock.h"
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#define RUSTAUTO_PROF_RAW_MAGIC_32                                             \
  (((uint64_t)255 << 56) | ((uint64_t)'l' << 48) | ((uint64_t)'p' << 40) |     \
   ((uint64_t)'r' << 32) | ((uint64_t)'o' << 24) | ((uint64_t)'f' << 16) |     \
   ((uint64_t)'R' << 8) | (uint64_t)129)

#define RUSTAUTO_PROF_RAW_VERSION 10u
#define RUSTAUTO_IPVK_LAST 2u        /* IPVK_VTableTarget = 2 in LLVM 22 */
#define RUSTAUTO_DATA_ENTRY_SIZE 48u /* 32-bit IntPtrT, align 8 */

/* Anchor referenced by LLVM-instrumented translation units.
 * Marked weak so linking alongside `libprofiler_builtins.rlib` does not collide. */
int __llvm_profile_runtime __attribute__((weak)) = 0;

/* SMP synchronization lock protecting counter resets and profile snapshots. */
static rustauto_spinlock_t g_profile_lock = RUSTAUTO_SPINLOCK_INIT;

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

typedef struct {
  uint64_t data_sz;
  uint64_t data_padded;
  uint64_t num_data;
  uint64_t cnts_sz;
  uint64_t num_cnts;
  uint64_t cnts_pad;
  uint64_t bits_sz;
  uint64_t bits_pad;
  uint64_t names_sz;
  uint64_t names_pad;
  uint64_t total_size;
} rustauto_prof_layout_t;

typedef struct {
  const uint8_t *src; /* NULL means emit zero padding bytes */
  size_t len;
} rustauto_prof_segment_t;

/* Local interrupt masking to avoid recursive spinlock deadlocks if an ISR fires
 * while a core holds g_profile_lock. */
static inline uint32_t rustauto_prof_irq_save(void) {
#if defined(__TRICORE__)
  uint32_t prev;
  __asm__ volatile("disable %0" : "=d"(prev) : : "memory");
  return prev;
#elif defined(__RH850__)
  uint32_t psw;
  __asm__ volatile("stsr 5, %0, 0" : "=r"(psw) : : "memory");
  __asm__ volatile("di" ::: "memory");
  return psw;
#else
  return 0u;
#endif
}

static inline void rustauto_prof_irq_restore(uint32_t state) {
#if defined(__TRICORE__)
  __asm__ volatile("restore %0" : : "d"(state) : "memory");
#elif defined(__RH850__)
  if ((state & (1u << 5)) == 0u) {
    __asm__ volatile("ei" ::: "memory");
  }
#else
  (void)state;
#endif
}

static inline uint32_t rustauto_prof_lock(void) {
  uint32_t irq_state = rustauto_prof_irq_save();
  rustauto_spin_lock(&g_profile_lock);
  return irq_state;
}

static inline void rustauto_prof_unlock(uint32_t irq_state) {
  rustauto_spin_unlock(&g_profile_lock);
  rustauto_prof_irq_restore(irq_state);
}

#if defined(__TRICORE__) || defined(__RH850__)
/* Weak 64-bit atomic fetch-add fallback for 32-bit targets where LLVM
 * `-C instrument-coverage` lowers 64-bit profile counter increments to
 * `__atomic_fetch_add_8`. Marked weak so `librustauto_atomic64` overrides it
 * cleanly when linked. */
__attribute__((weak)) uint64_t
__atomic_fetch_add_8(volatile uint64_t *ptr, uint64_t val, int memorder) {
  (void)memorder;
  uint32_t irq = rustauto_prof_irq_save();
  rustauto_spin_lock(&g_profile_lock);
  uint64_t old = *ptr;
  *ptr = old + val;
  rustauto_spin_unlock(&g_profile_lock);
  rustauto_prof_irq_restore(irq);
  return old;
}
#endif

static uint64_t pad8(uint64_t size) {
  uint64_t rem = size & 7u;
  return rem ? (8u - rem) : 0u;
}

static void rustauto_prof_compute_layout(rustauto_prof_layout_t *out) {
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

  out->data_sz = data_sz;
  out->data_padded = data_padded;
  out->num_data = num_data;
  out->cnts_sz = cnts_sz;
  out->num_cnts = num_cnts;
  out->cnts_pad = cnts_pad;
  out->bits_sz = bits_sz;
  out->bits_pad = bits_pad;
  out->names_sz = names_sz;
  out->names_pad = names_pad;
  out->total_size = (uint64_t)sizeof(rustauto_prof_header_t) + data_padded +
                    cnts_sz + cnts_pad + bits_sz + bits_pad + names_sz +
                    names_pad;
}

static void rustauto_prof_build_header(const rustauto_prof_layout_t *layout,
                                       rustauto_prof_header_t *hdr) {
  uintptr_t data_begin = (uintptr_t)__start___llvm_prf_data;
  uintptr_t cnts_begin = (uintptr_t)__start___llvm_prf_cnts;
  uintptr_t bits_begin = (uintptr_t)__start___llvm_prf_bits;
  uintptr_t names_begin = (uintptr_t)__start___llvm_prf_names;

  memset(hdr, 0, sizeof(*hdr));
  hdr->Magic = RUSTAUTO_PROF_RAW_MAGIC_32;
  hdr->Version = RUSTAUTO_PROF_RAW_VERSION;
  hdr->BinaryIdsSize = 0u;
  hdr->NumData = layout->num_data;
  hdr->PaddingBytesBeforeCounters = 0u;
  hdr->NumCounters = layout->num_cnts;
  hdr->PaddingBytesAfterCounters = layout->cnts_pad;
  hdr->NumBitmapBytes = layout->bits_sz;
  hdr->PaddingBytesAfterBitmapBytes = layout->bits_pad;
  hdr->NamesSize = layout->names_sz;
  hdr->CountersDelta = (uint64_t)(int64_t)(int32_t)(cnts_begin - data_begin);
  hdr->BitmapDelta = (uint64_t)(int64_t)(int32_t)(bits_begin - data_begin);
  hdr->NamesDelta = (uint64_t)names_begin;
  hdr->NumVTables = 0u;
  hdr->VNamesSize = 0u;
  hdr->ValueKindLast = RUSTAUTO_IPVK_LAST;
}

uint64_t __llvm_profile_get_magic(void) { return RUSTAUTO_PROF_RAW_MAGIC_32; }

uint64_t __llvm_profile_get_version(void) { return RUSTAUTO_PROF_RAW_VERSION; }

uint64_t __llvm_profile_get_size_for_buffer(void) {
  rustauto_prof_layout_t layout;
  rustauto_prof_compute_layout(&layout);
  return layout.total_size;
}

void rustauto_profile_reset_counters(void) {
  size_t cnts_sz =
      (size_t)(uintptr_t)(__stop___llvm_prf_cnts - __start___llvm_prf_cnts);
  size_t bits_sz =
      (size_t)(uintptr_t)(__stop___llvm_prf_bits - __start___llvm_prf_bits);

  uint32_t irq_state = rustauto_prof_lock();
  if (cnts_sz)
    memset(__start___llvm_prf_cnts, 0, cnts_sz);
  if (bits_sz)
    memset(__start___llvm_prf_bits, 0, bits_sz);
  rustauto_prof_unlock(irq_state);
}

void __llvm_profile_reset_counters(void) { rustauto_profile_reset_counters(); }

int rustauto_profile_write_buffer(uint8_t *buf, size_t buf_len,
                                  size_t *written_out) {
  if (written_out)
    *written_out = 0u;
  if (!buf)
    return RUSTAUTO_PROF_ERR_NULL;

  rustauto_prof_layout_t layout;
  rustauto_prof_compute_layout(&layout);

  if ((uint64_t)buf_len < layout.total_size)
    return RUSTAUTO_PROF_ERR_TOO_SMALL;

  rustauto_prof_header_t hdr;
  rustauto_prof_build_header(&layout, &hdr);

  uint32_t irq_state = rustauto_prof_lock();

  uint8_t *dst = buf;
  memcpy(dst, &hdr, sizeof(hdr));
  dst += sizeof(hdr);

  if (layout.data_sz)
    memcpy(dst, __start___llvm_prf_data, (size_t)layout.data_sz);
  if (layout.data_padded > layout.data_sz)
    memset(dst + layout.data_sz, 0,
           (size_t)(layout.data_padded - layout.data_sz));
  dst += layout.data_padded;

  if (layout.cnts_sz)
    memcpy(dst, __start___llvm_prf_cnts, (size_t)layout.cnts_sz);
  if (layout.cnts_pad)
    memset(dst + layout.cnts_sz, 0, (size_t)layout.cnts_pad);
  dst += layout.cnts_sz + layout.cnts_pad;

  if (layout.bits_sz)
    memcpy(dst, __start___llvm_prf_bits, (size_t)layout.bits_sz);
  if (layout.bits_pad)
    memset(dst + layout.bits_sz, 0, (size_t)layout.bits_pad);
  dst += layout.bits_sz + layout.bits_pad;

  if (layout.names_sz)
    memcpy(dst, __start___llvm_prf_names, (size_t)layout.names_sz);
  if (layout.names_pad)
    memset(dst + layout.names_sz, 0, (size_t)layout.names_pad);

  rustauto_prof_unlock(irq_state);

  if (written_out)
    *written_out = (size_t)layout.total_size;
  return RUSTAUTO_PROF_OK;
}

int __llvm_profile_write_buffer(char *Buffer) {
  if (!Buffer)
    return RUSTAUTO_PROF_ERR_NULL;
  uint64_t sz = __llvm_profile_get_size_for_buffer();
  return rustauto_profile_write_buffer((uint8_t *)Buffer, (size_t)sz, NULL);
}

int rustauto_profile_stream(uint8_t *scratch, size_t scratch_len,
                            rustauto_profile_sink_fn sink, void *ctx,
                            size_t *total_written_out) {
  if (total_written_out)
    *total_written_out = 0u;
  if (!scratch || !sink)
    return RUSTAUTO_PROF_ERR_NULL;
  if (scratch_len == 0u)
    return RUSTAUTO_PROF_ERR_INVALID;

  rustauto_prof_layout_t layout;
  rustauto_prof_compute_layout(&layout);

  rustauto_prof_header_t hdr;
  rustauto_prof_build_header(&layout, &hdr);

  const rustauto_prof_segment_t segments[9] = {
      {(const uint8_t *)&hdr, sizeof(hdr)},
      {__start___llvm_prf_data, (size_t)layout.data_sz},
      {NULL, (size_t)(layout.data_padded - layout.data_sz)},
      {__start___llvm_prf_cnts, (size_t)layout.cnts_sz},
      {NULL, (size_t)layout.cnts_pad},
      {__start___llvm_prf_bits, (size_t)layout.bits_sz},
      {NULL, (size_t)layout.bits_pad},
      {__start___llvm_prf_names, (size_t)layout.names_sz},
      {NULL, (size_t)layout.names_pad},
  };

  size_t seg_idx = 0u;
  size_t seg_off = 0u;
  size_t total_emitted = 0u;

  while (seg_idx < 9u) {
    size_t filled = 0u;

    /* Copy up to scratch_len bytes under IRQ-masked SMP lock, then release the
     * lock before invoking the user sink callback so ISRs or instrumented sink
     * code can never recursively deadlock on g_profile_lock. */
    uint32_t irq_state = rustauto_prof_lock();
    while (seg_idx < 9u && filled < scratch_len) {
      size_t seg_len = segments[seg_idx].len;
      if (seg_off >= seg_len) {
        seg_idx++;
        seg_off = 0u;
        continue;
      }
      size_t avail = seg_len - seg_off;
      size_t room = scratch_len - filled;
      size_t take = (avail < room) ? avail : room;
      if (segments[seg_idx].src) {
        memcpy(scratch + filled, segments[seg_idx].src + seg_off, take);
      } else {
        memset(scratch + filled, 0, take);
      }
      filled += take;
      seg_off += take;
      if (seg_off >= seg_len) {
        seg_idx++;
        seg_off = 0u;
      }
    }
    rustauto_prof_unlock(irq_state);

    if (filled > 0u) {
      if (sink(scratch, filled, ctx) != 0) {
        if (total_written_out)
          *total_written_out = total_emitted;
        return RUSTAUTO_PROF_ERR_SINK;
      }
      total_emitted += filled;
    }
  }

  if (total_written_out)
    *total_written_out = total_emitted;
  return RUSTAUTO_PROF_OK;
}
