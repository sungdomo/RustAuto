#include <cstdint>
#include <cstdlib>
#include <cstring>

extern "C" {
extern const uint8_t __eh_frame_start[] __attribute__((weak));
extern const uint8_t __eh_frame_end[] __attribute__((weak));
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

static uintptr_t read_encoded_ptr(const uint8_t *&p, uint8_t enc, bool apply_rel = true) {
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

/* -------------------------------------------------------------------------- */
/* .eh_frame CIE / FDE Lookup                                                 */
/* -------------------------------------------------------------------------- */

struct CieInfo {
  uint32_t code_align;
  int32_t data_align;
  uint32_t ret_addr_reg;
  uint8_t fde_enc;
  uint8_t lsda_enc;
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
  out.personality = 0u;

  if (aug[0] == 'z') {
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

static bool find_fde(uintptr_t lookup_pc, FdeInfo &out) {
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
    uint32_t cie_ptr_off = read_u32_unaligned(id_ptr);
    if (cie_ptr_off != 0u) {
      const uint8_t *cie_start = id_ptr - cie_ptr_off;
      CieInfo cie{};
      if (parse_cie(cie_start, cie)) {
        const uint8_t *fp = id_ptr + 4u;
        uintptr_t pc_begin = read_encoded_ptr(fp, cie.fde_enc, true);
        uintptr_t pc_range = read_encoded_ptr(fp, cie.fde_enc, false);
        if (lookup_pc >= pc_begin && lookup_pc < pc_begin + pc_range) {
          uintptr_t lsda = 0u;
          if (cie.init_insns) {
            const uint8_t *aug_check = cie_start + 9u;
            if (*aug_check == 'z') {
              uint64_t aug_len = read_uleb128(fp);
              const uint8_t *aug_end = fp + static_cast<size_t>(aug_len);
              if (cie.lsda_enc != 0xFFu && fp < aug_end)
                lsda = read_encoded_ptr(fp, cie.lsda_enc, true);
              fp = aug_end;
            }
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
      }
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
  return reinterpret_cast<uint32_t *>((seg << 28) | (idx << 6));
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
  };
  FrameEntry frames[kMaxFrames];
  uint32_t nframes = 0u;

  uint32_t raw_pcxi = cur_pcxi;
  uintptr_t pc = cur_a11;
  while ((raw_pcxi & kLinkMask) != 0u && (raw_pcxi & kPcxiUlBit) != 0u &&
         nframes < kMaxFrames) {
    uint32_t link = raw_pcxi & kLinkMask;
    uint32_t *csa = csa_ptr_from_link(link);
    frames[nframes++] = FrameEntry{link, pc};
    pc = csa[3];       /* caller A11 (return address into outer frame) */
    raw_pcxi = csa[0]; /* caller PCXI */
  }

  uint32_t start = is_resume ? 1u : 0u;

  /* Phase 1: search for matching handler via each frame's personality function. */
  uint32_t handler_idx = nframes;
  for (uint32_t i = start; i < nframes; ++i) {
    if (frames[i].ret_pc == 0u)
      continue;
    FdeInfo fde{};
    uintptr_t lookup = frames[i].ret_pc - 1u;
    if (!find_fde(lookup, fde) || fde.personality == 0u)
      continue;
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

  /* Phase 2: invoke personality for cleanups and the matched handler frame. */
  for (uint32_t i = start; i <= handler_idx; ++i) {
    if (frames[i].ret_pc == 0u)
      continue;
    FdeInfo fde{};
    uintptr_t lookup = frames[i].ret_pc - 1u;
    if (!find_fde(lookup, fde) || fde.personality == 0u)
      continue;
    auto pers = reinterpret_cast<PersonalityFn>(fde.personality);
    int actions = kUaCleanupPhase | (i == handler_idx ? kUaHandlerFrame : 0);
    _Unwind_Context ctx{frames[i].ret_pc, fde.pc_begin, fde.lsda, 0u, 0u, 0u, false};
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
      const uint8_t *slot = reinterpret_cast<const uint8_t *>(cfa + st.regs[r].off);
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
  RH850UnwindRegs cur = *entry_regs;
  bool skip = (is_resume != 0u);

  /* Phase 1: search for matching handler via each frame's personality function. */
  uint32_t handler_depth = kMaxFrames;
  for (uint32_t d = 0; d < kMaxFrames && cur.pc != 0u; ++d) {
    FdeInfo fde{};
    uintptr_t lookup = cur.pc - 1u;
    if (!find_fde(lookup, fde))
      break;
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

  /* Phase 2: unwind to first cleanup or matched handler frame. */
  cur = *entry_regs;
  skip = (is_resume != 0u);
  for (uint32_t d = 0; d <= handler_depth && cur.pc != 0u; ++d) {
    FdeInfo fde{};
    uintptr_t lookup = cur.pc - 1u;
    if (!find_fde(lookup, fde))
      break;
    if (!skip && fde.personality != 0u) {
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
    skip = false;
    if (!rh850_step_frame(fde, lookup, cur))
      break;
  }

  std::abort();
}

#endif /* __RH850__ */
