#ifndef _RUSTAUTO_DWARF_CURSOR_H
#define _RUSTAUTO_DWARF_CURSOR_H

#include <cstddef>
#include <cstdint>
#include <cstring>

static inline uint32_t dwarf_read_u32_unaligned(const uint8_t *p) {
  uint32_t v = 0;
  std::memcpy(&v, p, sizeof(v));
  return v;
}

static inline uint16_t dwarf_read_u16_unaligned(const uint8_t *p) {
  uint16_t v = 0;
  std::memcpy(&v, p, sizeof(v));
  return v;
}

static inline size_t dwarf_fixed_encoded_ptr_size(uint8_t enc) {
  switch (enc & 0x0Fu) {
  case 0x00u: /* absptr */
    return sizeof(uintptr_t);
  case 0x02u: /* udata2 */
  case 0x0Au: /* sdata2 */
    return 2u;
  case 0x03u: /* udata4 */
  case 0x0Bu: /* sdata4 */
    return 4u;
  default:
    return 0u;
  }
}

struct DwarfCursor {
  const uint8_t *cur;
  const uint8_t *end;

  size_t remaining() const {
    return (cur <= end) ? static_cast<size_t>(end - cur) : 0u;
  }

  bool has_bytes(size_t n) const {
    return cur <= end && static_cast<size_t>(end - cur) >= n;
  }

  bool read_u8(uint8_t &out) {
    if (!has_bytes(1u))
      return false;
    out = *cur++;
    return true;
  }

  bool read_u16(uint16_t &out) {
    if (!has_bytes(2u))
      return false;
    out = dwarf_read_u16_unaligned(cur);
    cur += 2u;
    return true;
  }

  bool read_u32(uint32_t &out) {
    if (!has_bytes(4u))
      return false;
    out = dwarf_read_u32_unaligned(cur);
    cur += 4u;
    return true;
  }

  bool read_uleb128(uint64_t &out) {
    uint64_t res = 0u;
    unsigned shift = 0u;
    for (;;) {
      if (shift >= 64u)
        return false;
      uint8_t b = 0u;
      if (!read_u8(b))
        return false;
      if (shift == 63u && b > 1u)
        return false;
      res |= static_cast<uint64_t>(b & 0x7Fu) << shift;
      if ((b & 0x80u) == 0u) {
        out = res;
        return true;
      }
      shift += 7u;
    }
  }

  bool read_sleb128(int64_t &out) {
    uint64_t res = 0u;
    unsigned shift = 0u;
    for (;;) {
      if (shift >= 64u)
        return false;
      uint8_t b = 0u;
      if (!read_u8(b))
        return false;
      if (shift == 63u && b != 0x00u && b != 0x7Fu)
        return false;
      uint8_t mask = (shift == 63u) ? 0x01u : 0x7Fu;
      res |= static_cast<uint64_t>(b & mask) << shift;
      shift += 7u;
      if ((b & 0x80u) == 0u) {
        if (shift < 64u && (b & 0x40u) != 0u)
          res |= (~static_cast<uint64_t>(0u)) << shift;
        out = static_cast<int64_t>(res);
        return true;
      }
    }
  }

  bool read_encoded_ptr(uint8_t enc, uintptr_t &out, bool apply_rel = true,
                        uintptr_t datarel_base = 0u) {
    if (enc == 0xFFu) { /* DW_EH_PE_omit */
      out = 0u;
      return true;
    }
    const uint8_t *field = cur;
    uintptr_t val = 0u;
    switch (enc & 0x0Fu) {
    case 0x00u: /* absptr (32-bit on TriCore/RH850) */
    case 0x03u: { /* udata4 */
      uint32_t v = 0u;
      if (!read_u32(v))
        return false;
      val = static_cast<uintptr_t>(v);
      break;
    }
    case 0x0Bu: { /* sdata4 */
      uint32_t v = 0u;
      if (!read_u32(v))
        return false;
      val = static_cast<uintptr_t>(static_cast<intptr_t>(static_cast<int32_t>(v)));
      break;
    }
    case 0x02u: { /* udata2 */
      uint16_t v = 0u;
      if (!read_u16(v))
        return false;
      val = static_cast<uintptr_t>(v);
      break;
    }
    case 0x0Au: { /* sdata2 */
      uint16_t v = 0u;
      if (!read_u16(v))
        return false;
      val = static_cast<uintptr_t>(static_cast<intptr_t>(static_cast<int16_t>(v)));
      break;
    }
    case 0x01u: { /* uleb128 */
      uint64_t v = 0u;
      if (!read_uleb128(v))
        return false;
      val = static_cast<uintptr_t>(v);
      break;
    }
    case 0x09u: { /* sleb128 */
      int64_t v = 0;
      if (!read_sleb128(v))
        return false;
      val = static_cast<uintptr_t>(v);
      break;
    }
    default:
      return false;
    }
    if (apply_rel) {
      uint8_t rel = enc & 0x70u;
      if (rel == 0x10u) /* DW_EH_PE_pcrel */
        val += reinterpret_cast<uintptr_t>(field);
      else if (rel == 0x30u) /* DW_EH_PE_datarel */
        val += datarel_base;
      if ((enc & 0x80u) != 0u && val != 0u) /* DW_EH_PE_indirect */
        val = dwarf_read_u32_unaligned(reinterpret_cast<const uint8_t *>(val));
    }
    out = val;
    return true;
  }
};

#endif /* _RUSTAUTO_DWARF_CURSOR_H */
