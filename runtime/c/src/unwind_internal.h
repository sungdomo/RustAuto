#ifndef _RUSTAUTO_UNWIND_INTERNAL_H
#define _RUSTAUTO_UNWIND_INTERNAL_H

#include <cstdint>
#include <cstring>

/* Standard Itanium C++ ABI / _Unwind reason and action codes. */
static constexpr int kUrcNoReason = 0;
static constexpr int kUrcForeignExceptionCaught = 1;
static constexpr int kUrcFatalPhase1Error = 3;
static constexpr int kUrcEndOfStack = 5;
static constexpr int kUrcHandlerFound = 6;
static constexpr int kUrcInstallContext = 7;
static constexpr int kUrcContinueUnwind = 8;

static constexpr int kUaSearchPhase = 1;
static constexpr int kUaCleanupPhase = 2;
static constexpr int kUaHandlerFrame = 4;

/* Target-specific exception pointer and selector register IDs. */
#ifdef __TRICORE__
static constexpr int kExcPtrReg = 4;
static constexpr int kExcSelReg = 5;
#elif defined(__RH850__)
static constexpr int kExcPtrReg = 6;
static constexpr int kExcSelReg = 7;
#else
static constexpr int kExcPtrReg = 0;
static constexpr int kExcSelReg = 1;
#endif

/* Itanium _Unwind_Exception header (offsets: class @0, cleanup @8, private @12/16). */
struct UnwindException {
  uint64_t exception_class;
  void (*exception_cleanup)(int reason, UnwindException *exc);
  uint32_t private_1;
  uint32_t private_2;
};

/* -------------------------------------------------------------------------- */
/* DWARF ULEB128/SLEB128 & Pointer Encoding Helpers                           */
/* -------------------------------------------------------------------------- */

static inline uint32_t read_u32_unaligned(const uint8_t *p) {
  uint32_t v = 0;
  std::memcpy(&v, p, sizeof(v));
  return v;
}

static inline uint16_t read_u16_unaligned(const uint8_t *p) {
  uint16_t v = 0;
  std::memcpy(&v, p, sizeof(v));
  return v;
}

static inline uint64_t read_uleb128(const uint8_t *&p) {
  uint64_t res = 0;
  unsigned shift = 0;
  for (;;) {
    uint8_t b = *p++;
    res |= static_cast<uint64_t>(b & 0x7Fu) << shift;
    if ((b & 0x80u) == 0u)
      break;
    shift += 7u;
  }
  return res;
}

static inline int64_t read_sleb128(const uint8_t *&p) {
  int64_t res = 0;
  unsigned shift = 0;
  uint8_t b = 0;
  do {
    b = *p++;
    res |= static_cast<int64_t>(b & 0x7Fu) << shift;
    shift += 7u;
  } while ((b & 0x80u) != 0u);
  if (shift < 64u && (b & 0x40u) != 0u)
    res |= -(1LL << shift);
  return res;
}

static inline uintptr_t read_encoded_ptr(const uint8_t *&p, uint8_t enc, bool apply_rel = true) {
  if (enc == 0xFFu) /* DW_EH_PE_omit */
    return 0;
  const uint8_t *field = p;
  uintptr_t val = 0;
  switch (enc & 0x0Fu) {
  case 0x00u: /* absptr (32-bit on TriCore/RH850) */
  case 0x03u: /* udata4 */
    val = read_u32_unaligned(p);
    p += 4;
    break;
  case 0x0Bu: /* sdata4 */
    val = static_cast<uintptr_t>(static_cast<int32_t>(read_u32_unaligned(p)));
    p += 4;
    break;
  case 0x02u: /* udata2 */
    val = read_u16_unaligned(p);
    p += 2;
    break;
  case 0x0Au: /* sdata2 */
    val = static_cast<uintptr_t>(static_cast<int16_t>(read_u16_unaligned(p)));
    p += 2;
    break;
  case 0x01u: /* uleb128 */
    val = static_cast<uintptr_t>(read_uleb128(p));
    break;
  case 0x09u: /* sleb128 */
    val = static_cast<uintptr_t>(read_sleb128(p));
    break;
  default:
    return 0;
  }
  if (apply_rel) {
    if ((enc & 0x70u) == 0x10u) /* DW_EH_PE_pcrel */
      val += reinterpret_cast<uintptr_t>(field);
    if ((enc & 0x80u) != 0u && val != 0u) /* DW_EH_PE_indirect */
      val = read_u32_unaligned(reinterpret_cast<const uint8_t *>(val));
  }
  return val;
}

#endif
