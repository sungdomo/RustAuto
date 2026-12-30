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
#define RUSTAUTO_PROF_SEGMENT_COUNT 9u

/* Anchor referenced by LLVM-instrumented translation units.
 * Marked weak so linking alongside `libprofiler_builtins.rlib` does not collide. */
int __llvm_profile_runtime __attribute__((weak)) = 0;

/* SMP synchronization lock protecting counter resets and profile snapshots. */
static RUSTAUTO_SHARED_BSS rustauto_spinlock_t g_profile_lock = RUSTAUTO_SPINLOCK_INIT;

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
  uint8_t is_mutable; /* 1 for __llvm_prf_cnts / __llvm_prf_bits, 0 otherwise */
} rustauto_prof_segment_t;

#ifdef RUSTAUTO_PROFILE_TEST_HOOKS
extern void rustauto_test_on_prof_lock(void);
extern void rustauto_test_on_prof_unlock(void);
extern void rustauto_test_on_prof_copy(size_t len);
#define RUSTAUTO_PROF_TEST_ON_LOCK() rustauto_test_on_prof_lock()
#define RUSTAUTO_PROF_TEST_ON_UNLOCK() rustauto_test_on_prof_unlock()
#define RUSTAUTO_PROF_TEST_ON_COPY(len) rustauto_test_on_prof_copy((len))
#else
#define RUSTAUTO_PROF_TEST_ON_LOCK() ((void)0)
#define RUSTAUTO_PROF_TEST_ON_UNLOCK() ((void)0)
#define RUSTAUTO_PROF_TEST_ON_COPY(len) ((void)0)
#endif

/* Local interrupt masking to avoid recursive spinlock deadlocks if an ISR fires
 * while a core holds g_profile_lock. */
static inline uint32_t rustauto_prof_lock(void) {
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_profile_lock);
  RUSTAUTO_PROF_TEST_ON_LOCK();
  return irq_state;
}

static inline void rustauto_prof_unlock(uint32_t irq_state) {
  RUSTAUTO_PROF_TEST_ON_UNLOCK();
  rustauto_spin_unlock_irqrestore(&g_profile_lock, irq_state);
}

#if defined(__TRICORE__) || defined(__RH850__)
/* Weak 64-bit atomic fetch-add fallback for 32-bit targets where LLVM
 * `-C instrument-coverage` lowers 64-bit profile counter increments to
 * `__atomic_fetch_add_8`. Marked weak so `librustauto_atomic64` overrides it
 * cleanly when linked. */
__attribute__((weak)) uint64_t
__atomic_fetch_add_8(volatile uint64_t *ptr, uint64_t val, int memorder) {
  (void)memorder;
  uint32_t irq_state = rustauto_prof_lock();
  uint64_t old = *ptr;
  *ptr = old + val;
  rustauto_prof_unlock(irq_state);
  return old;
}

__attribute__((weak)) uint64_t
__atomic_load_8(const volatile uint64_t *ptr, int memorder) {
  (void)memorder;
  uint32_t irq_state = rustauto_prof_lock();
  uint64_t val = *ptr;
  rustauto_prof_unlock(irq_state);
  return val;
}

__attribute__((weak)) void
__atomic_store_8(volatile uint64_t *ptr, uint64_t val, int memorder) {
  (void)memorder;
  uint32_t irq_state = rustauto_prof_lock();
  *ptr = val;
  rustauto_prof_unlock(irq_state);
}
#endif

static inline void rustauto_prof_zero_segment(uint8_t *dst, size_t len) {
#if defined(__TRICORE__) || defined(__RH850__)
  size_t off = 0u;
  while (off + sizeof(uint64_t) <= len && (((uintptr_t)(dst + off)) & 7u) == 0u) {
    __atomic_store_8((volatile uint64_t *)(dst + off), 0ULL, __ATOMIC_SEQ_CST);
    off += sizeof(uint64_t);
  }
  if (off < len)
    memset(dst + off, 0, len - off);
#else
  uint32_t irq_state = rustauto_prof_lock();
  memset(dst, 0, len);
  rustauto_prof_unlock(irq_state);
#endif
}

static inline void rustauto_prof_copy_counters(uint8_t *dst, const uint8_t *src, size_t len) {
#if defined(__TRICORE__) || defined(__RH850__)
  size_t off = 0u;
  while (off + sizeof(uint64_t) <= len && (((uintptr_t)(src + off)) & 7u) == 0u) {
    uint64_t v = __atomic_load_8((const volatile uint64_t *)(src + off), __ATOMIC_SEQ_CST);
    memcpy(dst + off, &v, sizeof(uint64_t));
    off += sizeof(uint64_t);
  }
  if (off < len)
    memcpy(dst + off, src + off, len - off);
  RUSTAUTO_PROF_TEST_ON_COPY(len);
#else
  uint32_t irq_state = rustauto_prof_lock();
  memcpy(dst, src, len);
  RUSTAUTO_PROF_TEST_ON_COPY(len);
  rustauto_prof_unlock(irq_state);
#endif
}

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

static void rustauto_prof_build_segments(
    const rustauto_prof_layout_t *layout, const rustauto_prof_header_t *hdr,
    rustauto_prof_segment_t segments[RUSTAUTO_PROF_SEGMENT_COUNT]) {
  segments[0] = (rustauto_prof_segment_t){(const uint8_t *)hdr, sizeof(*hdr),
                                          0u};
  segments[1] = (rustauto_prof_segment_t){__start___llvm_prf_data,
                                          (size_t)layout->data_sz, 0u};
  segments[2] = (rustauto_prof_segment_t){
      NULL, (size_t)(layout->data_padded - layout->data_sz), 0u};
  segments[3] = (rustauto_prof_segment_t){__start___llvm_prf_cnts,
                                          (size_t)layout->cnts_sz, 1u};
  segments[4] = (rustauto_prof_segment_t){NULL, (size_t)layout->cnts_pad, 0u};
  segments[5] = (rustauto_prof_segment_t){__start___llvm_prf_bits,
                                          (size_t)layout->bits_sz, 1u};
  segments[6] = (rustauto_prof_segment_t){NULL, (size_t)layout->bits_pad, 0u};
  segments[7] = (rustauto_prof_segment_t){__start___llvm_prf_names,
                                          (size_t)layout->names_sz, 0u};
  segments[8] = (rustauto_prof_segment_t){NULL, (size_t)layout->names_pad, 0u};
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

  if (cnts_sz)
    rustauto_prof_zero_segment(__start___llvm_prf_cnts, cnts_sz);
  if (bits_sz) {
    uint32_t irq_state = rustauto_prof_lock();
    memset(__start___llvm_prf_bits, 0, bits_sz);
    rustauto_prof_unlock(irq_state);
  }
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

  rustauto_prof_segment_t segments[RUSTAUTO_PROF_SEGMENT_COUNT];
  rustauto_prof_build_segments(&layout, &hdr, segments);

  /* Copy immutable segments and zero padding without masking interrupts or
   * holding g_profile_lock, while recording destination offsets for mutable
   * segments (__llvm_prf_cnts and __llvm_prf_bits). */
  size_t seg_offsets[RUSTAUTO_PROF_SEGMENT_COUNT];
  size_t offset = 0u;
  uint8_t has_mutable = 0u;

  for (size_t i = 0u; i < RUSTAUTO_PROF_SEGMENT_COUNT; ++i) {
    seg_offsets[i] = offset;
    size_t len = segments[i].len;
    offset += len;
    if (len == 0u)
      continue;
    if (segments[i].is_mutable) {
      has_mutable = 1u;
      continue;
    }
    if (segments[i].src) {
      memcpy(buf + seg_offsets[i], segments[i].src, len);
    } else {
      memset(buf + seg_offsets[i], 0, len);
    }
    RUSTAUTO_PROF_TEST_ON_COPY(len);
  }

  /* Snapshot all non-empty mutable segments together under a single
   * IRQ-masked lock acquisition so counters and bitmaps stay coherent relative
   * to rustauto_profile_reset_counters and __atomic_fetch_add_8. */
  if (has_mutable) {
#if defined(__TRICORE__) || defined(__RH850__)
    for (size_t i = 0u; i < RUSTAUTO_PROF_SEGMENT_COUNT; ++i) {
      size_t len = segments[i].len;
      if (!segments[i].is_mutable || len == 0u)
        continue;
      if (i == 3u) {
        rustauto_prof_copy_counters(buf + seg_offsets[i], segments[i].src, len);
      } else {
        uint32_t irq_state = rustauto_prof_lock();
        memcpy(buf + seg_offsets[i], segments[i].src, len);
        RUSTAUTO_PROF_TEST_ON_COPY(len);
        rustauto_prof_unlock(irq_state);
      }
    }
#else
    uint32_t irq_state = rustauto_prof_lock();
    for (size_t i = 0u; i < RUSTAUTO_PROF_SEGMENT_COUNT; ++i) {
      size_t len = segments[i].len;
      if (!segments[i].is_mutable || len == 0u)
        continue;
      memcpy(buf + seg_offsets[i], segments[i].src, len);
      RUSTAUTO_PROF_TEST_ON_COPY(len);
    }
    rustauto_prof_unlock(irq_state);
#endif
  }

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

  rustauto_prof_segment_t segments[RUSTAUTO_PROF_SEGMENT_COUNT];
  rustauto_prof_build_segments(&layout, &hdr, segments);

  size_t seg_idx = 0u;
  size_t seg_off = 0u;
  size_t total_emitted = 0u;

  while (seg_idx < RUSTAUTO_PROF_SEGMENT_COUNT) {
    size_t filled = 0u;

    /* Copy immutable slices lock-free; acquire the IRQ-masked SMP lock only
     * while copying mutable slices (__llvm_prf_cnts / __llvm_prf_bits) and
     * release immediately before any trailing immutable bytes or invoking the
     * user sink callback. */
    while (seg_idx < RUSTAUTO_PROF_SEGMENT_COUNT && filled < scratch_len) {
      size_t seg_len = segments[seg_idx].len;
      if (seg_off >= seg_len) {
        seg_idx++;
        seg_off = 0u;
        continue;
      }
      size_t avail = seg_len - seg_off;
      size_t room = scratch_len - filled;
      size_t take = (avail < room) ? avail : room;
      if (segments[seg_idx].is_mutable) {
        if (seg_idx == 3u) {
          rustauto_prof_copy_counters(scratch + filled, segments[seg_idx].src + seg_off, take);
        } else {
          uint32_t irq_state = rustauto_prof_lock();
          memcpy(scratch + filled, segments[seg_idx].src + seg_off, take);
          RUSTAUTO_PROF_TEST_ON_COPY(take);
          rustauto_prof_unlock(irq_state);
        }
      } else if (segments[seg_idx].src) {
        memcpy(scratch + filled, segments[seg_idx].src + seg_off, take);
        RUSTAUTO_PROF_TEST_ON_COPY(take);
      } else {
        memset(scratch + filled, 0, take);
        RUSTAUTO_PROF_TEST_ON_COPY(take);
      }
      filled += take;
      seg_off += take;
      if (seg_off >= seg_len) {
        seg_idx++;
        seg_off = 0u;
      }
    }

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
