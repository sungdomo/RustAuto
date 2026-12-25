#include <cstdint>
#include <cstdlib>
#include <cstring>

extern "C" {
extern const uint8_t __eh_frame_start[] __attribute__((weak));
extern const uint8_t __eh_frame_end[] __attribute__((weak));
extern const uint8_t __eh_frame_hdr_start[] __attribute__((weak));
extern const uint8_t __eh_frame_hdr_end[] __attribute__((weak));
}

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

/* Itanium _Unwind_Exception header (offsets: class @0, cleanup @8, private @12/16). */
struct UnwindException {
  uint64_t exception_class;
  void (*exception_cleanup)(int reason, UnwindException *exc);
  uint32_t private_1;
  uint32_t private_2;
};

struct _Unwind_Context {
  uintptr_t ip;
  uintptr_t region_start;
  uintptr_t lsda;
  uintptr_t landing_pad;
  uintptr_t gr_exc;
  uintptr_t gr_sel;
  bool installed;
};

typedef int (*PersonalityFn)(int version, int actions, uint64_t exc_class,
                             UnwindException *exc, _Unwind_Context *ctx);

/* -------------------------------------------------------------------------- */
/* Standard Itanium _Unwind_* APIs                                            */
/* -------------------------------------------------------------------------- */

extern "C" {

void _Unwind_DeleteException(UnwindException *exc) {
  if (exc && exc->exception_cleanup)
    exc->exception_cleanup(kUrcForeignExceptionCaught, exc);
}

void *_Unwind_GetLanguageSpecificData(_Unwind_Context *ctx) {
  return ctx ? reinterpret_cast<void *>(ctx->lsda) : nullptr;
}

void *_Unwind_GetRegionStart(_Unwind_Context *ctx) {
  return ctx ? reinterpret_cast<void *>(ctx->region_start) : nullptr;
}

void *_Unwind_GetTextRelBase(_Unwind_Context *) { return nullptr; }

void *_Unwind_GetDataRelBase(_Unwind_Context *) { return nullptr; }

void *_Unwind_GetIP(_Unwind_Context *ctx) {
  return ctx ? reinterpret_cast<void *>(ctx->ip) : nullptr;
}

void *_Unwind_GetIPInfo(_Unwind_Context *ctx, int *ip_before_insn) {
  if (ip_before_insn)
    *ip_before_insn = 0;
  return ctx ? reinterpret_cast<void *>(ctx->ip) : nullptr;
}

void _Unwind_SetIP(_Unwind_Context *ctx, void *val) {
  if (!ctx)
    return;
  ctx->landing_pad = reinterpret_cast<uintptr_t>(val);
  ctx->installed = true;
}

void _Unwind_SetGR(_Unwind_Context *ctx, int reg, void *val) {
  if (!ctx)
    return;
  uintptr_t v = reinterpret_cast<uintptr_t>(val);
#ifdef __TRICORE__
  if (reg == 4)
    ctx->gr_exc = v;
  else if (reg == 5)
    ctx->gr_sel = v;
#elif defined(__RH850__)
  if (reg == 6)
    ctx->gr_exc = v;
  else if (reg == 7)
    ctx->gr_sel = v;
#else
  (void)reg;
  (void)v;
#endif
}

void *_Unwind_GetGR(_Unwind_Context *ctx, int reg) {
  if (!ctx)
    return nullptr;
#ifdef __TRICORE__
  if (reg == 4)
    return reinterpret_cast<void *>(ctx->gr_exc);
  if (reg == 5)
    return reinterpret_cast<void *>(ctx->gr_sel);
#elif defined(__RH850__)
  if (reg == 6)
    return reinterpret_cast<void *>(ctx->gr_exc);
  if (reg == 7)
    return reinterpret_cast<void *>(ctx->gr_sel);
#else
  (void)reg;
#endif
  return nullptr;
}

} // extern "C"

/* -------------------------------------------------------------------------- */
/* DWARF ULEB128/SLEB128 & Pointer Encoding Helpers                           */
/* -------------------------------------------------------------------------- */

static uint32_t read_u32_unaligned(const uint8_t *p) {
  uint32_t v = 0;
  std::memcpy(&v, p, sizeof(v));
  return v;
}

static uint16_t read_u16_unaligned(const uint8_t *p) {
  uint16_t v = 0;
  std::memcpy(&v, p, sizeof(v));
  return v;
}

static uint64_t read_uleb128(const uint8_t *&p) {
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

static int64_t read_sleb128(const uint8_t *&p) {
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

static uintptr_t read_encoded_ptr(const uint8_t *&p, uint8_t enc, bool apply_rel = true,
                                  uintptr_t datarel_base = 0u) {
  if (enc == 0xFFu) /* DW_EH_PE_omit */
    return 0;
  const uint8_t *field = p;
  uintptr_t val = 0;
  switch (enc & 0x0Fu) {
  case 0x00u: /* absptr (32-bit on TriCore/RH850) */
    std::memcpy(&val, p, sizeof(uintptr_t));
    p += sizeof(uintptr_t);
    break;
  case 0x03u: /* udata4 */
    val = read_u32_unaligned(p);
    p += 4;
    break;
  case 0x0Bu: /* sdata4 */
    val = static_cast<uintptr_t>(static_cast<intptr_t>(static_cast<int32_t>(read_u32_unaligned(p))));
    p += 4;
    break;
  case 0x02u: /* udata2 */
    val = read_u16_unaligned(p);
    p += 2;
    break;
  case 0x0Au: /* sdata2 */
    val = static_cast<uintptr_t>(static_cast<intptr_t>(static_cast<int16_t>(read_u16_unaligned(p))));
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
    uint8_t rel = enc & 0x70u;
    if (rel == 0x10u) /* DW_EH_PE_pcrel */
      val += reinterpret_cast<uintptr_t>(field);
    else if (rel == 0x30u) /* DW_EH_PE_datarel */
      val += datarel_base;
    if ((enc & 0x80u) != 0u && val != 0u) /* DW_EH_PE_indirect */
      std::memcpy(&val, reinterpret_cast<const uint8_t *>(val), sizeof(uintptr_t));
  }
  return val;
}

static size_t fixed_encoded_ptr_size(uint8_t enc) {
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

static size_t encoded_value_min_size(uint8_t enc) {
  if (enc == 0xFFu)
    return 0u;
  size_t fixed = fixed_encoded_ptr_size(enc);
  if (fixed != 0u)
    return fixed;
  if ((enc & 0x0Fu) == 0x01u || (enc & 0x0Fu) == 0x09u)
    return 1u;
  return 0u;
}

/* -------------------------------------------------------------------------- */
/* .eh_frame / .eh_frame_hdr CIE & FDE Lookup                                 */
/* -------------------------------------------------------------------------- */

struct CieInfo {
  uint32_t code_align;
  int32_t data_align;
  uint32_t ret_addr_reg;
  uint8_t fde_enc;
  uint8_t lsda_enc;
  bool has_aug_z;
  uintptr_t personality;
  const uint8_t *init_insns;
  const uint8_t *init_end;
};

struct FdeInfo {
  uintptr_t pc_begin;
  uintptr_t pc_end;
  uintptr_t lsda;
  uintptr_t personality;
  CieInfo cie;
  const uint8_t *cfi_insns;
  const uint8_t *cfi_end;
};

struct CieCacheEntry {
  const uint8_t *cie_start;
  CieInfo cie;
};

struct CieCache {
  static constexpr uint32_t kCapacity = 8u;
  CieCacheEntry entries[kCapacity];
  uint32_t count = 0u;
  uint32_t next_slot = 0u;
};

static bool parse_cie(const uint8_t *cie_start, CieInfo &out) {
  uint32_t len = read_u32_unaligned(cie_start);
  if (len == 0u || len == 0xFFFFFFFFu)
    return false;
  const uint8_t *end = cie_start + 4u + len;
  const uint8_t *p = cie_start + 4u;
  if (read_u32_unaligned(p) != 0u) /* CIE ID must be 0 */
    return false;
  p += 4u;

  uint8_t ver = *p++;
  if (ver != 1u && ver != 3u)
    return false;
  const char *aug = reinterpret_cast<const char *>(p);
  while (p < end && *p != '\0')
    ++p;
  if (p >= end)
    return false;
  ++p; /* skip NUL */

  out.code_align = static_cast<uint32_t>(read_uleb128(p));
  out.data_align = static_cast<int32_t>(read_sleb128(p));
  out.ret_addr_reg = (ver == 1u) ? static_cast<uint32_t>(*p++)
                                 : static_cast<uint32_t>(read_uleb128(p));
  out.fde_enc = 0x00u;
  out.lsda_enc = 0xFFu;
  out.has_aug_z = (aug[0] == 'z');
  out.personality = 0u;

  if (out.has_aug_z) {
    uint64_t aug_len = read_uleb128(p);
    const uint8_t *aug_end = p + static_cast<size_t>(aug_len);
    for (const char *a = aug + 1; *a && p < aug_end; ++a) {
      if (*a == 'L') {
        out.lsda_enc = *p++;
      } else if (*a == 'P') {
        uint8_t penc = *p++;
        out.personality = read_encoded_ptr(p, penc, true);
      } else if (*a == 'R') {
        out.fde_enc = *p++;
      }
    }
    p = aug_end;
  }
  out.init_insns = p;
  out.init_end = end;
  return true;
}

static bool get_cie(const uint8_t *cie_start, CieCache &cache, CieInfo &out) {
  for (uint32_t i = 0u; i < cache.count; ++i) {
    if (cache.entries[i].cie_start == cie_start) {
      out = cache.entries[i].cie;
      return true;
    }
  }
  if (!parse_cie(cie_start, out))
    return false;
  uint32_t slot = (cache.count < CieCache::kCapacity) ? cache.count++ : cache.next_slot;
  cache.entries[slot].cie_start = cie_start;
  cache.entries[slot].cie = out;
  cache.next_slot = (slot + 1u) & (CieCache::kCapacity - 1u);
  return true;
}

static bool parse_fde_at(const uint8_t *fde_ptr, const uint8_t *eh_end, uintptr_t lookup_pc,
                         CieCache &cie_cache, FdeInfo &out) {
  if (!fde_ptr)
    return false;
  if (eh_end && fde_ptr + 8u > eh_end)
    return false;
  uint32_t len = read_u32_unaligned(fde_ptr);
  if (len == 0u || len == 0xFFFFFFFFu)
    return false;
  const uint8_t *end = fde_ptr + 4u + len;
  if (eh_end && end > eh_end)
    return false;
  const uint8_t *id_ptr = fde_ptr + 4u;
  uint32_t cie_ptr_off = read_u32_unaligned(id_ptr);
  if (cie_ptr_off == 0u)
    return false;
  const uint8_t *cie_start = id_ptr - cie_ptr_off;
  CieInfo cie{};
  if (!get_cie(cie_start, cie_cache, cie))
    return false;
  const uint8_t *fp = id_ptr + 4u;
  uintptr_t pc_begin = read_encoded_ptr(fp, cie.fde_enc, true);
  uintptr_t pc_range = read_encoded_ptr(fp, cie.fde_enc, false);
  if (lookup_pc < pc_begin || (lookup_pc - pc_begin) >= pc_range)
    return false;
  uintptr_t lsda = 0u;
  if (cie.has_aug_z) {
    uint64_t aug_len = read_uleb128(fp);
    const uint8_t *aug_end = fp + static_cast<size_t>(aug_len);
    if (cie.lsda_enc != 0xFFu && fp < aug_end)
      lsda = read_encoded_ptr(fp, cie.lsda_enc, true);
    fp = aug_end;
  }
  out.pc_begin = pc_begin;
  out.pc_end = pc_begin + pc_range;
  out.lsda = lsda;
  out.personality = cie.personality;
  out.cie = cie;
  out.cfi_insns = fp;
  out.cfi_end = end;
  return true;
}

enum class HdrLookup {
  kNoHeader = 0,
  kFound = 1,
  kNotFound = 2,
};

static HdrLookup find_fde_hdr(uintptr_t lookup_pc, CieCache &cie_cache, FdeInfo &out) {
  const uint8_t *hdr = __eh_frame_hdr_start;
  const uint8_t *hdr_end = __eh_frame_hdr_end;
  if (!hdr || !hdr_end || hdr_end <= hdr)
    return HdrLookup::kNoHeader;
  if (static_cast<size_t>(hdr_end - hdr) < 4u)
    return HdrLookup::kNoHeader;

  uint8_t version = hdr[0];
  uint8_t eh_frame_ptr_enc = hdr[1];
  uint8_t fde_count_enc = hdr[2];
  uint8_t table_enc = hdr[3];
  if (version != 1u || fde_count_enc == 0xFFu || table_enc == 0xFFu)
    return HdrLookup::kNoHeader;

  uintptr_t datarel_base = reinterpret_cast<uintptr_t>(hdr);
  const uint8_t *p = hdr + 4u;

  if (eh_frame_ptr_enc != 0xFFu) {
    size_t min_sz = encoded_value_min_size(eh_frame_ptr_enc);
    if (min_sz == 0u || static_cast<size_t>(hdr_end - p) < min_sz)
      return HdrLookup::kNoHeader;
    (void)read_encoded_ptr(p, eh_frame_ptr_enc, true, datarel_base);
    if (p > hdr_end)
      return HdrLookup::kNoHeader;
  }

  size_t cnt_min_sz = encoded_value_min_size(fde_count_enc);
  if (cnt_min_sz == 0u || static_cast<size_t>(hdr_end - p) < cnt_min_sz)
    return HdrLookup::kNoHeader;
  size_t fde_count = static_cast<size_t>(read_encoded_ptr(p, fde_count_enc, false, datarel_base));
  if (p > hdr_end || fde_count == 0u)
    return HdrLookup::kNoHeader;

  size_t field_size = fixed_encoded_ptr_size(table_enc);
  if (field_size == 0u)
    return HdrLookup::kNoHeader;
  size_t entry_size = field_size * 2u;
  if (static_cast<size_t>(hdr_end - p) / entry_size < fde_count)
    return HdrLookup::kNoHeader;

  const uint8_t *table_start = p;
  size_t lo = 0u;
  size_t hi = fde_count;
  while (lo < hi) {
    size_t mid = lo + (hi - lo) / 2u;
    const uint8_t *ep = table_start + mid * entry_size;
    uintptr_t init_loc = read_encoded_ptr(ep, table_enc, true, datarel_base);
    if (init_loc <= lookup_pc)
      lo = mid + 1u;
    else
      hi = mid;
  }
  if (lo == 0u)
    return HdrLookup::kNotFound;

  const uint8_t *ep = table_start + (lo - 1u) * entry_size;
  (void)read_encoded_ptr(ep, table_enc, true, datarel_base);
  uintptr_t fde_addr = read_encoded_ptr(ep, table_enc, true, datarel_base);
  if (fde_addr == 0u)
    return HdrLookup::kNotFound;

  const uint8_t *fde_ptr = reinterpret_cast<const uint8_t *>(fde_addr);
  const uint8_t *eh_start = __eh_frame_start;
  const uint8_t *eh_end = __eh_frame_end;
  const uint8_t *eh_limit = (eh_start && eh_end && eh_end > eh_start) ? eh_end : nullptr;
  if (eh_limit && (fde_ptr < eh_start || fde_ptr >= eh_limit))
    return HdrLookup::kNotFound;

  return parse_fde_at(fde_ptr, eh_limit, lookup_pc, cie_cache, out) ? HdrLookup::kFound
                                                                    : HdrLookup::kNotFound;
}

static bool find_fde(uintptr_t lookup_pc, FdeInfo &out, CieCache *cie_cache = nullptr) {
  CieCache local_cache{};
  CieCache &cache = cie_cache ? *cie_cache : local_cache;

  HdrLookup hdr_rc = find_fde_hdr(lookup_pc, cache, out);
  if (hdr_rc == HdrLookup::kFound)
    return true;
  if (hdr_rc == HdrLookup::kNotFound)
    return false;

  if (!__eh_frame_start || !__eh_frame_end)
    return false;
  const uint8_t *p = __eh_frame_start;
  while (p + 8u <= __eh_frame_end) {
    uint32_t len = read_u32_unaligned(p);
    if (len == 0u || len == 0xFFFFFFFFu)
      break;
    const uint8_t *end = p + 4u + len;
    if (end > __eh_frame_end)
      break;
    const uint8_t *id_ptr = p + 4u;
    if (read_u32_unaligned(id_ptr) != 0u) {
      if (parse_fde_at(p, __eh_frame_end, lookup_pc, cache, out))
        return true;
    }
    p = end;
  }
  return false;
}

/* -------------------------------------------------------------------------- */
/* TriCore Hardware CSA-Chain Unwind Driver                                   */
/* -------------------------------------------------------------------------- */

#ifdef __TRICORE__

struct TcLandingPlan {
  uint32_t target_csa_link;
  uint32_t landing_pad;
  uint32_t exc_ptr;
  uint32_t selector;
};

static inline uint32_t *csa_ptr_from_link(uint32_t link) {
  uint32_t seg = (link >> 16) & 0xFu;
  uint32_t idx = link & 0xFFFFu;
  return reinterpret_cast<uint32_t *>(static_cast<uintptr_t>((seg << 28) | (idx << 6)));
}

extern "C" uint32_t _rustauto_tc_unwind(UnwindException *ue, uint32_t cur_pcxi,
                                        uint32_t cur_a11, uint32_t is_resume,
                                        TcLandingPlan *plan) {
  constexpr uint32_t kMaxFrames = 128u;
  constexpr uint32_t kLinkMask = 0x000FFFFFu;
#ifdef __TC18__
  /* TriCore TC1.8 (AURIX TC4xx): PCXI.UL moved from bit 22 to bit 20. */
  constexpr uint32_t kPcxiUlBit = 0x00100000u;
#else
  /* TriCore TC1.6 / TC1.6.2 (AURIX TC2xx/TC3xx): PCXI.UL is bit 22. */
  constexpr uint32_t kPcxiUlBit = 0x00400000u;
#endif

  struct FrameEntry {
    uint32_t csa_link;
    uintptr_t ret_pc;
    uintptr_t pc_begin;
    uintptr_t lsda;
    uintptr_t personality;
  };
  FrameEntry frames[kMaxFrames];
  uint32_t nframes = 0u;

  uint32_t raw_pcxi = cur_pcxi;
  uintptr_t pc = cur_a11;
  while ((raw_pcxi & kLinkMask) != 0u && (raw_pcxi & kPcxiUlBit) != 0u &&
         nframes < kMaxFrames) {
    uint32_t link = raw_pcxi & kLinkMask;
    uint32_t *csa = csa_ptr_from_link(link);
    frames[nframes++] = FrameEntry{link, pc, 0u, 0u, 0u};
    pc = csa[3];       /* caller A11 (return address into outer frame) */
    raw_pcxi = csa[0]; /* caller PCXI */
  }

  uint32_t start = is_resume ? 1u : 0u;
  CieCache cie_cache{};

  /* Phase 1: search for matching handler via each frame's personality function. */
  uint32_t handler_idx = nframes;
  for (uint32_t i = start; i < nframes; ++i) {
    if (frames[i].ret_pc == 0u)
      continue;
    FdeInfo fde{};
    uintptr_t lookup = frames[i].ret_pc - 1u;
    if (!find_fde(lookup, fde, &cie_cache) || fde.personality == 0u)
      continue;
    frames[i].pc_begin = fde.pc_begin;
    frames[i].lsda = fde.lsda;
    frames[i].personality = fde.personality;
    auto pers = reinterpret_cast<PersonalityFn>(fde.personality);
    _Unwind_Context ctx{frames[i].ret_pc, fde.pc_begin, fde.lsda, 0u, 0u, 0u, false};
    int rc = pers(1, kUaSearchPhase, ue->exception_class, ue, &ctx);
    if (rc == kUrcHandlerFound) {
      handler_idx = i;
      break;
    }
    if (rc != kUrcContinueUnwind)
      return is_resume ? (std::abort(), static_cast<uint32_t>(kUrcFatalPhase1Error))
                       : static_cast<uint32_t>(rc);
  }

  if (handler_idx == nframes) {
    if (is_resume)
      std::abort();
    return static_cast<uint32_t>(kUrcEndOfStack);
  }

  /* Phase 2: invoke personality for cleanups and the matched handler frame using cached metadata. */
  for (uint32_t i = start; i <= handler_idx; ++i) {
    if (frames[i].ret_pc == 0u || frames[i].personality == 0u)
      continue;
    auto pers = reinterpret_cast<PersonalityFn>(frames[i].personality);
    int actions = kUaCleanupPhase | (i == handler_idx ? kUaHandlerFrame : 0);
    _Unwind_Context ctx{frames[i].ret_pc, frames[i].pc_begin, frames[i].lsda, 0u, 0u, 0u, false};
    int rc = pers(1, actions, ue->exception_class, ue, &ctx);
    if (rc == kUrcInstallContext) {
      if (!ctx.installed)
        std::abort();
      plan->target_csa_link = frames[i].csa_link;
      plan->landing_pad = static_cast<uint32_t>(ctx.landing_pad);
      plan->exc_ptr = static_cast<uint32_t>(ctx.gr_exc);
      plan->selector = static_cast<uint32_t>(ctx.gr_sel);
      return static_cast<uint32_t>(kUrcNoReason);
    }
    if (rc != kUrcContinueUnwind)
      std::abort();
  }

  std::abort();
}

#endif /* __TRICORE__ */

/* -------------------------------------------------------------------------- */
/* RH850 DWARF CFI Unwind Driver                                              */
/* -------------------------------------------------------------------------- */

#ifdef __RH850__

struct RH850UnwindRegs {
  uint32_t gpr[32];
  uint32_t pc;
  uint32_t exc_ptr;
  uint32_t selector;
};

static constexpr uint32_t kCfiMaxRegs = 32u;

enum CfiRuleKind : uint8_t {
  RULE_UNDEF = 0,
  RULE_SAME = 1,
  RULE_OFFSET = 2,
  RULE_REG = 3,
};

struct CfiRegRule {
  CfiRuleKind kind;
  uint8_t reg;
  int32_t off;
};

struct CfiState {
  uint32_t cfa_reg;
  int32_t cfa_off;
  CfiRegRule regs[kCfiMaxRegs];
};

static void exec_cfi_program(const uint8_t *p, const uint8_t *end, uintptr_t loc,
                             uintptr_t target_pc, const CieInfo &cie, CfiState &st,
                             const CfiState &init_st) {
  CfiState stack[4];
  int sp = 0;

  while (p < end && loc <= target_pc) {
    uint8_t op = *p++;
    uint8_t hi = op & 0xC0u;
    uint8_t lo = op & 0x3Fu;
    if (hi == 0x40u) { /* DW_CFA_advance_loc */
      loc += static_cast<uintptr_t>(lo) * cie.code_align;
    } else if (hi == 0x80u) { /* DW_CFA_offset */
      uint64_t uoff = read_uleb128(p);
      if (lo < kCfiMaxRegs) {
        st.regs[lo].kind = RULE_OFFSET;
        st.regs[lo].off = static_cast<int32_t>(static_cast<int64_t>(uoff) * cie.data_align);
      }
    } else if (hi == 0xC0u) { /* DW_CFA_restore */
      if (lo < kCfiMaxRegs)
        st.regs[lo] = init_st.regs[lo];
    } else {
      switch (op) {
      case 0x00u: /* DW_CFA_nop */
        break;
      case 0x02u: /* DW_CFA_advance_loc1 */
        loc += static_cast<uintptr_t>(*p++) * cie.code_align;
        break;
      case 0x03u: /* DW_CFA_advance_loc2 */
        loc += static_cast<uintptr_t>(read_u16_unaligned(p)) * cie.code_align;
        p += 2;
        break;
      case 0x04u: /* DW_CFA_advance_loc4 */
        loc += static_cast<uintptr_t>(read_u32_unaligned(p)) * cie.code_align;
        p += 4;
        break;
      case 0x05u: { /* DW_CFA_offset_extended */
        uint64_t r = read_uleb128(p);
        uint64_t uoff = read_uleb128(p);
        if (r < kCfiMaxRegs) {
          st.regs[r].kind = RULE_OFFSET;
          st.regs[r].off = static_cast<int32_t>(static_cast<int64_t>(uoff) * cie.data_align);
        }
        break;
      }
      case 0x06u: { /* DW_CFA_restore_extended */
        uint64_t r = read_uleb128(p);
        if (r < kCfiMaxRegs)
          st.regs[r] = init_st.regs[r];
        break;
      }
      case 0x07u: { /* DW_CFA_undefined */
        uint64_t r = read_uleb128(p);
        if (r < kCfiMaxRegs)
          st.regs[r].kind = RULE_UNDEF;
        break;
      }
      case 0x08u: { /* DW_CFA_same_value */
        uint64_t r = read_uleb128(p);
        if (r < kCfiMaxRegs)
          st.regs[r].kind = RULE_SAME;
        break;
      }
      case 0x09u: { /* DW_CFA_register */
        uint64_t r1 = read_uleb128(p);
        uint64_t r2 = read_uleb128(p);
        if (r1 < kCfiMaxRegs && r2 < kCfiMaxRegs) {
          st.regs[r1].kind = RULE_REG;
          st.regs[r1].reg = static_cast<uint8_t>(r2);
        }
        break;
      }
      case 0x0Au: /* DW_CFA_remember_state */
        if (sp < 4)
          stack[sp++] = st;
        break;
      case 0x0Bu: /* DW_CFA_restore_state */
        if (sp > 0)
          st = stack[--sp];
        break;
      case 0x0Cu: /* DW_CFA_def_cfa */
        st.cfa_reg = static_cast<uint32_t>(read_uleb128(p));
        st.cfa_off = static_cast<int32_t>(read_uleb128(p));
        break;
      case 0x0Du: /* DW_CFA_def_cfa_register */
        st.cfa_reg = static_cast<uint32_t>(read_uleb128(p));
        break;
      case 0x0Eu: /* DW_CFA_def_cfa_offset */
        st.cfa_off = static_cast<int32_t>(read_uleb128(p));
        break;
      case 0x11u: { /* DW_CFA_offset_extended_sf */
        uint64_t r = read_uleb128(p);
        int64_t soff = read_sleb128(p);
        if (r < kCfiMaxRegs) {
          st.regs[r].kind = RULE_OFFSET;
          st.regs[r].off = static_cast<int32_t>(soff * cie.data_align);
        }
        break;
      }
      case 0x12u: /* DW_CFA_def_cfa_sf */
        st.cfa_reg = static_cast<uint32_t>(read_uleb128(p));
        st.cfa_off = static_cast<int32_t>(read_sleb128(p) * cie.data_align);
        break;
      case 0x13u: /* DW_CFA_def_cfa_offset_sf */
        st.cfa_off = static_cast<int32_t>(read_sleb128(p) * cie.data_align);
        break;
      default:
        return;
      }
    }
  }
}

static bool rh850_step_frame(const FdeInfo &fde, uintptr_t lookup_pc, RH850UnwindRegs &regs) {
  CfiState init_st{};
  for (uint32_t r = 0; r < kCfiMaxRegs; ++r)
    init_st.regs[r].kind = RULE_SAME;

  exec_cfi_program(fde.cie.init_insns, fde.cie.init_end, 0u, ~uintptr_t{0}, fde.cie, init_st,
                   init_st);
  CfiState st = init_st;
  exec_cfi_program(fde.cfi_insns, fde.cfi_end, fde.pc_begin, lookup_pc, fde.cie, st, init_st);

  if (st.cfa_reg >= kCfiMaxRegs)
    return false;
  uint32_t cfa = regs.gpr[st.cfa_reg] + static_cast<uint32_t>(st.cfa_off);

  RH850UnwindRegs next = regs;
  next.gpr[3] = cfa;
  for (uint32_t r = 0; r < kCfiMaxRegs; ++r) {
    if (st.regs[r].kind == RULE_OFFSET) {
      const uint8_t *slot = reinterpret_cast<const uint8_t *>(
          static_cast<uintptr_t>(cfa + static_cast<uint32_t>(st.regs[r].off)));
      next.gpr[r] = read_u32_unaligned(slot);
    } else if (st.regs[r].kind == RULE_REG) {
      next.gpr[r] = regs.gpr[st.regs[r].reg];
    }
  }
  uint32_t ret_reg = fde.cie.ret_addr_reg;
  next.pc = (ret_reg < kCfiMaxRegs) ? next.gpr[ret_reg] : 0u;
  regs = next;
  return regs.pc != 0u;
}

extern "C" uint32_t _rustauto_rh850_unwind(UnwindException *ue, RH850UnwindRegs *entry_regs,
                                           uint32_t is_resume) {
  constexpr uint32_t kMaxFrames = 64u;
  constexpr uint32_t kCacheFrames = 32u;

  struct RH850CachedFrame {
    uint32_t pc;
    uint32_t sp;
    uint32_t callee_saved[12]; /* r20..r31 */
    uintptr_t pc_begin;
    uintptr_t lsda;
    uintptr_t personality;
  };

  RH850CachedFrame cache[kCacheFrames];
  CieCache cie_cache{};
  RH850UnwindRegs cur = *entry_regs;
  bool skip = (is_resume != 0u);

  /* Phase 1: search for matching handler and cache frame metadata + callee-saved regs. */
  uint32_t handler_depth = kMaxFrames;
  for (uint32_t d = 0; d < kMaxFrames && cur.pc != 0u; ++d) {
    FdeInfo fde{};
    uintptr_t lookup = cur.pc - 1u;
    if (!find_fde(lookup, fde, &cie_cache))
      break;
    if (d < kCacheFrames) {
      RH850CachedFrame &cf = cache[d];
      cf.pc = cur.pc;
      cf.sp = cur.gpr[3];
      for (uint32_t r = 0u; r < 12u; ++r)
        cf.callee_saved[r] = cur.gpr[20u + r];
      cf.pc_begin = fde.pc_begin;
      cf.lsda = fde.lsda;
      cf.personality = fde.personality;
    }
    if (!skip && fde.personality != 0u) {
      auto pers = reinterpret_cast<PersonalityFn>(fde.personality);
      _Unwind_Context ctx{cur.pc, fde.pc_begin, fde.lsda, 0u, 0u, 0u, false};
      int rc = pers(1, kUaSearchPhase, ue->exception_class, ue, &ctx);
      if (rc == kUrcHandlerFound) {
        handler_depth = d;
        break;
      }
      if (rc != kUrcContinueUnwind)
        return is_resume ? (std::abort(), static_cast<uint32_t>(kUrcFatalPhase1Error))
                         : static_cast<uint32_t>(rc);
    }
    skip = false;
    if (!rh850_step_frame(fde, lookup, cur))
      break;
  }

  if (handler_depth == kMaxFrames) {
    if (is_resume)
      std::abort();
    return static_cast<uint32_t>(kUrcEndOfStack);
  }

  /* Phase 2: unwind to first cleanup or matched handler frame using cached snapshots. */
  uint32_t start = is_resume ? 1u : 0u;
  uint32_t cached_end = (handler_depth < kCacheFrames) ? (handler_depth + 1u) : kCacheFrames;
  for (uint32_t d = start; d < cached_end; ++d) {
    const RH850CachedFrame &cf = cache[d];
    if (cf.personality == 0u)
      continue;
    auto pers = reinterpret_cast<PersonalityFn>(cf.personality);
    int actions = kUaCleanupPhase | (d == handler_depth ? kUaHandlerFrame : 0);
    _Unwind_Context ctx{cf.pc, cf.pc_begin, cf.lsda, 0u, 0u, 0u, false};
    int rc = pers(1, actions, ue->exception_class, ue, &ctx);
    if (rc == kUrcInstallContext) {
      if (!ctx.installed)
        std::abort();
      entry_regs->gpr[3] = cf.sp;
      for (uint32_t r = 0u; r < 12u; ++r)
        entry_regs->gpr[20u + r] = cf.callee_saved[r];
      entry_regs->pc = static_cast<uint32_t>(ctx.landing_pad);
      entry_regs->exc_ptr = static_cast<uint32_t>(ctx.gr_exc);
      entry_regs->selector = static_cast<uint32_t>(ctx.gr_sel);
      return static_cast<uint32_t>(kUrcNoReason);
    }
    if (rc != kUrcContinueUnwind)
      std::abort();
  }

  /* Fallback if stack depth exceeded bounded cache capacity: resume stepping from last cached frame. */
  if (handler_depth >= kCacheFrames) {
    const RH850CachedFrame &last = cache[kCacheFrames - 1u];
    cur = *entry_regs;
    cur.pc = last.pc;
    cur.gpr[3] = last.sp;
    for (uint32_t r = 0u; r < 12u; ++r)
      cur.gpr[20u + r] = last.callee_saved[r];

    FdeInfo step_fde{};
    uintptr_t step_lookup = cur.pc - 1u;
    if (find_fde(step_lookup, step_fde, &cie_cache) &&
        rh850_step_frame(step_fde, step_lookup, cur)) {
      for (uint32_t d = kCacheFrames; d <= handler_depth && cur.pc != 0u; ++d) {
        FdeInfo fde{};
        uintptr_t lookup = cur.pc - 1u;
        if (!find_fde(lookup, fde, &cie_cache))
          break;
        if (fde.personality != 0u) {
          auto pers = reinterpret_cast<PersonalityFn>(fde.personality);
          int actions = kUaCleanupPhase | (d == handler_depth ? kUaHandlerFrame : 0);
          _Unwind_Context ctx{cur.pc, fde.pc_begin, fde.lsda, 0u, 0u, 0u, false};
          int rc = pers(1, actions, ue->exception_class, ue, &ctx);
          if (rc == kUrcInstallContext) {
            if (!ctx.installed)
              std::abort();
            cur.pc = static_cast<uint32_t>(ctx.landing_pad);
            cur.exc_ptr = static_cast<uint32_t>(ctx.gr_exc);
            cur.selector = static_cast<uint32_t>(ctx.gr_sel);
            *entry_regs = cur;
            return static_cast<uint32_t>(kUrcNoReason);
          }
          if (rc != kUrcContinueUnwind)
            std::abort();
        }
        if (!rh850_step_frame(fde, lookup, cur))
          break;
      }
    }
  }

  std::abort();
}

#endif /* __RH850__ */
