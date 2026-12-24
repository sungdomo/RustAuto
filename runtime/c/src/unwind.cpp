#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <exception>
#include <typeinfo>

extern "C" {
extern uint32_t _rustauto_core_id(void);
extern const void *__rustauto_catch_match(const std::type_info *thrown_ti,
                                          const std::type_info *catch_ti,
                                          void *thrown_obj) noexcept;
extern const uint8_t __eh_frame_start[] __attribute__((weak));
extern const uint8_t __eh_frame_end[] __attribute__((weak));
extern void _Unwind_RaiseException(void *exc);
}

static constexpr uint64_t kCxxExceptionClass = 0x434C4E47432B2B00ULL; /* "CLNGC++\0" */
static constexpr uint32_t kMaxCores = 8u;

/* Itanium _Unwind_Exception + __cxa_exception header placed directly before thrown object. */
struct UnwindException {
  uint64_t exception_class;
  void (*exception_cleanup)(int reason, UnwindException *exc);
  uint32_t private_1;
  uint32_t private_2;
};

struct CxaException {
  const std::type_info *exceptionType;
  void (*exceptionDestructor)(void *);
  std::terminate_handler terminateHandler;
  CxaException *nextException;
  int handlerCount;
  int handlerSwitchValue;
  const uint8_t *actionRecord;
  const uint8_t *languageSpecificData;
  uintptr_t catchTemp;
  void *adjustedPtr;
  uint32_t pad;
  UnwindException unwindHeader;
};

static inline CxaException *cxa_from_obj(void *obj) {
  return reinterpret_cast<CxaException *>(static_cast<uint8_t *>(obj) - sizeof(CxaException));
}

static inline void *obj_from_cxa(CxaException *cxa) {
  return static_cast<void *>(reinterpret_cast<uint8_t *>(cxa) + sizeof(CxaException));
}

static inline CxaException *cxa_from_unwind(UnwindException *ue) {
  return reinterpret_cast<CxaException *>(
      reinterpret_cast<uint8_t *>(ue) - __builtin_offsetof(CxaException, unwindHeader));
}

/* Per-core EH runtime state (safe across multi-core without locks). */
struct EhCoreState {
  CxaException *caught_stack;
  int uncaught_count;
};

static EhCoreState g_eh_state[kMaxCores];

static inline EhCoreState &cur_eh_state() {
  uint32_t id = _rustauto_core_id() & (kMaxCores - 1u);
  return g_eh_state[id];
}

namespace std {
int uncaught_exceptions() noexcept { return cur_eh_state().uncaught_count; }
} // namespace std

static void cxx_exception_cleanup(int, UnwindException *ue) {
  CxaException *cxa = cxa_from_unwind(ue);
  void *obj = obj_from_cxa(cxa);
  if (cxa->exceptionDestructor)
    cxa->exceptionDestructor(obj);
  std::free(cxa);
}

extern "C" {

void *__cxa_allocate_exception(size_t thrown_size) {
  size_t total = sizeof(CxaException) + thrown_size;
  void *mem = std::calloc(1u, total);
  if (!mem)
    std::terminate();
  return static_cast<uint8_t *>(mem) + sizeof(CxaException);
}

void __cxa_free_exception(void *thrown_exception) {
  if (!thrown_exception)
    return;
  std::free(cxa_from_obj(thrown_exception));
}

void __cxa_throw(void *thrown_exception, std::type_info *tinfo, void (*dest)(void *)) {
  if (!thrown_exception)
    std::terminate();
  CxaException *cxa = cxa_from_obj(thrown_exception);
  cxa->exceptionType = tinfo;
  cxa->exceptionDestructor = dest;
  cxa->terminateHandler = std::get_terminate();
  cxa->nextException = nullptr;
  cxa->handlerCount = 0;
  cxa->handlerSwitchValue = 0;
  cxa->actionRecord = nullptr;
  cxa->languageSpecificData = nullptr;
  cxa->catchTemp = 0;
  cxa->adjustedPtr = thrown_exception;
  cxa->unwindHeader.exception_class = kCxxExceptionClass;
  cxa->unwindHeader.exception_cleanup = cxx_exception_cleanup;
  cxa->unwindHeader.private_1 = 0;
  cxa->unwindHeader.private_2 = 0;

  cur_eh_state().uncaught_count++;
  _Unwind_RaiseException(&cxa->unwindHeader);
  std::terminate();
}

void *__cxa_begin_catch(void *unwind_exc) {
  UnwindException *ue = static_cast<UnwindException *>(unwind_exc);
  CxaException *cxa = cxa_from_unwind(ue);
  EhCoreState &st = cur_eh_state();
  if (st.uncaught_count > 0)
    st.uncaught_count--;
  if (cxa->handlerCount < 0) {
    /* Re-entering catch for a rethrown exception. */
    cxa->handlerCount = -cxa->handlerCount + 1;
  } else {
    cxa->handlerCount++;
  }
  if (st.caught_stack != cxa) {
    cxa->nextException = st.caught_stack;
    st.caught_stack = cxa;
  }
  return cxa->adjustedPtr ? cxa->adjustedPtr : obj_from_cxa(cxa);
}

void __cxa_end_catch(void) {
  EhCoreState &st = cur_eh_state();
  CxaException *cxa = st.caught_stack;
  if (!cxa)
    return;
  if (cxa->handlerCount < 0) {
    /* Rethrown: leave active for unwinding; decrement magnitude. */
    cxa->handlerCount++;
    if (cxa->handlerCount == 0)
      st.caught_stack = cxa->nextException;
    return;
  }
  cxa->handlerCount--;
  if (cxa->handlerCount == 0) {
    st.caught_stack = cxa->nextException;
    cxa->nextException = nullptr;
    if (cxa->unwindHeader.exception_cleanup)
      cxa->unwindHeader.exception_cleanup(0, &cxa->unwindHeader);
  }
}

void __cxa_rethrow(void) {
  EhCoreState &st = cur_eh_state();
  CxaException *cxa = st.caught_stack;
  if (!cxa)
    std::terminate();
  cxa->handlerCount = -cxa->handlerCount;
  st.uncaught_count++;
  _Unwind_RaiseException(&cxa->unwindHeader);
  std::terminate();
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

static size_t encoded_ptr_size(uint8_t enc) {
  switch (enc & 0x0Fu) {
  case 0x00u:
  case 0x03u:
  case 0x0Bu:
    return 4u;
  case 0x02u:
  case 0x0Au:
    return 2u;
  default:
    return 4u;
  }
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
/* Itanium LSDA Personality Function                                          */
/* -------------------------------------------------------------------------- */

enum EhMatchKind {
  EH_CONTINUE = 0,
  EH_FOUND_HANDLER = 1,
  EH_FOUND_CLEANUP = 2,
};

struct LsdsaResult {
  EhMatchKind kind;
  uintptr_t landing_pad;
  int32_t selector;
  void *adjusted_ptr;
};

static LsdsaResult run_lsda(const FdeInfo &fde, uintptr_t lookup_pc, UnwindException *ue,
                            bool search_only) {
  LsdsaResult res{EH_CONTINUE, 0u, 0, nullptr};
  if (!fde.lsda)
    return res;

  const uint8_t *p = reinterpret_cast<const uint8_t *>(fde.lsda);
  uint8_t lpstart_enc = *p++;
  uintptr_t lpstart = (lpstart_enc == 0xFFu) ? fde.pc_begin
                                             : read_encoded_ptr(p, lpstart_enc, true);
  uint8_t ttype_enc = *p++;
  const uint8_t *ttype_end = nullptr;
  if (ttype_enc != 0xFFu) {
    uint64_t off = read_uleb128(p);
    ttype_end = p + static_cast<size_t>(off);
  }
  uint8_t cs_enc = *p++;
  uint64_t cs_len = read_uleb128(p);
  const uint8_t *cs_end = p + static_cast<size_t>(cs_len);
  const uint8_t *action_table = cs_end;

  uintptr_t ip_rel = lookup_pc - fde.pc_begin;
  uintptr_t matched_lpad = 0u;
  uint64_t matched_action = 0u;
  while (p < cs_end) {
    uintptr_t cs_start = read_encoded_ptr(p, cs_enc, false);
    uintptr_t cs_size = read_encoded_ptr(p, cs_enc, false);
    uintptr_t cs_lpad = read_encoded_ptr(p, cs_enc, false);
    uint64_t cs_action = read_uleb128(p);
    if (ip_rel >= cs_start && ip_rel < cs_start + cs_size) {
      matched_lpad = cs_lpad;
      matched_action = cs_action;
      break;
    }
    if (ip_rel < cs_start)
      break;
  }

  if (matched_lpad == 0u)
    return res;

  uintptr_t lpad_addr = lpstart + matched_lpad;
  if (matched_action == 0u) {
    if (!search_only) {
      res.kind = EH_FOUND_CLEANUP;
      res.landing_pad = lpad_addr;
      res.selector = 0;
    }
    return res;
  }

  CxaException *cxa = cxa_from_unwind(ue);
  void *thrown_obj = obj_from_cxa(cxa);
  size_t ti_sz = encoded_ptr_size(ttype_enc);

  const uint8_t *act = action_table + static_cast<size_t>(matched_action - 1u);
  bool saw_cleanup = false;
  for (;;) {
    int64_t tfilter = read_sleb128(act);
    const uint8_t *next_pos = act;
    int64_t next_off = read_sleb128(act);
    if (tfilter == 0) {
      saw_cleanup = true;
    } else if (tfilter > 0 && ttype_end != nullptr) {
      const uint8_t *tp = ttype_end - static_cast<size_t>(tfilter) * ti_sz;
      uintptr_t ti_addr = read_encoded_ptr(tp, ttype_enc, true);
      const auto *catch_ti = reinterpret_cast<const std::type_info *>(ti_addr);
      if (const void *adj = __rustauto_catch_match(cxa->exceptionType, catch_ti, thrown_obj)) {
        res.kind = EH_FOUND_HANDLER;
        res.landing_pad = lpad_addr;
        res.selector = static_cast<int32_t>(tfilter);
        res.adjusted_ptr = const_cast<void *>(adj);
        return res;
      }
    }
    if (next_off == 0)
      break;
    act = next_pos + static_cast<ptrdiff_t>(next_off);
  }

  if (saw_cleanup && !search_only) {
    res.kind = EH_FOUND_CLEANUP;
    res.landing_pad = lpad_addr;
    res.selector = 0;
  }
  return res;
}

extern "C" int __gxx_personality_v0(int, int, uint64_t, void *, void *) {
  /* Personality dispatch is invoked directly by the bare-metal driver via run_lsda(). */
  return 0;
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

extern "C" void _rustauto_tc_unwind(UnwindException *ue, uint32_t cur_pcxi, uint32_t cur_a11,
                                    uint32_t is_resume, TcLandingPlan *plan) {
  constexpr uint32_t kMaxFrames = 128u;
  constexpr uint32_t kLinkMask = 0x000FFFFFu;

  /* Collect (caller_csa_link, return_pc) pairs walking PCXI. */
  struct FrameEntry {
    uint32_t csa_link;
    uintptr_t ret_pc;
  };
  FrameEntry frames[kMaxFrames];
  uint32_t nframes = 0u;

  uint32_t link = cur_pcxi & kLinkMask;
  uintptr_t pc = cur_a11;
  while (link != 0u && nframes < kMaxFrames) {
    uint32_t *csa = csa_ptr_from_link(link);
    frames[nframes++] = FrameEntry{link, pc};
    pc = csa[3];              /* caller A11 (return address into outer frame) */
    link = csa[0] & kLinkMask; /* caller PCXI */
  }

  uint32_t start = is_resume ? 1u : 0u;

  /* Phase 1: search for matching catch handler. */
  uint32_t handler_idx = nframes;
  LsdsaResult handler_res{EH_CONTINUE, 0u, 0, nullptr};
  for (uint32_t i = start; i < nframes; ++i) {
    if (frames[i].ret_pc == 0u)
      continue;
    FdeInfo fde{};
    uintptr_t lookup = frames[i].ret_pc - 1u;
    if (!find_fde(lookup, fde))
      continue;
    LsdsaResult r = run_lsda(fde, lookup, ue, true);
    if (r.kind == EH_FOUND_HANDLER) {
      handler_idx = i;
      handler_res = r;
      break;
    }
  }

  if (handler_idx == nframes)
    std::terminate();

  /* Phase 2: find first cleanup or the matched handler frame. */
  for (uint32_t i = start; i < handler_idx; ++i) {
    if (frames[i].ret_pc == 0u)
      continue;
    FdeInfo fde{};
    uintptr_t lookup = frames[i].ret_pc - 1u;
    if (!find_fde(lookup, fde))
      continue;
    LsdsaResult r = run_lsda(fde, lookup, ue, false);
    if (r.kind == EH_FOUND_CLEANUP) {
      plan->target_csa_link = frames[i].csa_link;
      plan->landing_pad = static_cast<uint32_t>(r.landing_pad);
      plan->exc_ptr = static_cast<uint32_t>(reinterpret_cast<uintptr_t>(ue));
      plan->selector = 0u;
      return;
    }
  }

  CxaException *cxa = cxa_from_unwind(ue);
  cxa->adjustedPtr = handler_res.adjusted_ptr;
  plan->target_csa_link = frames[handler_idx].csa_link;
  plan->landing_pad = static_cast<uint32_t>(handler_res.landing_pad);
  plan->exc_ptr = static_cast<uint32_t>(reinterpret_cast<uintptr_t>(ue));
  plan->selector = static_cast<uint32_t>(handler_res.selector);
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

extern "C" void _rustauto_rh850_unwind(UnwindException *ue, RH850UnwindRegs *entry_regs,
                                       uint32_t is_resume) {
  constexpr uint32_t kMaxFrames = 64u;
  RH850UnwindRegs cur = *entry_regs;
  bool skip = (is_resume != 0u);

  /* Phase 1: search for matching catch handler. */
  uint32_t handler_depth = kMaxFrames;
  LsdsaResult handler_res{EH_CONTINUE, 0u, 0, nullptr};
  for (uint32_t d = 0; d < kMaxFrames && cur.pc != 0u; ++d) {
    FdeInfo fde{};
    uintptr_t lookup = cur.pc - 1u;
    if (!find_fde(lookup, fde))
      break;
    if (!skip) {
      LsdsaResult r = run_lsda(fde, lookup, ue, true);
      if (r.kind == EH_FOUND_HANDLER) {
        handler_depth = d;
        handler_res = r;
        break;
      }
    }
    skip = false;
    if (!rh850_step_frame(fde, lookup, cur))
      break;
  }

  if (handler_depth == kMaxFrames)
    std::terminate();

  /* Phase 2: unwind to first cleanup or matched handler frame. */
  cur = *entry_regs;
  skip = (is_resume != 0u);
  for (uint32_t d = 0; d <= handler_depth && cur.pc != 0u; ++d) {
    FdeInfo fde{};
    uintptr_t lookup = cur.pc - 1u;
    if (!find_fde(lookup, fde))
      break;
    if (!skip) {
      if (d == handler_depth) {
        CxaException *cxa = cxa_from_unwind(ue);
        cxa->adjustedPtr = handler_res.adjusted_ptr;
        cur.pc = static_cast<uint32_t>(handler_res.landing_pad);
        cur.exc_ptr = static_cast<uint32_t>(reinterpret_cast<uintptr_t>(ue));
        cur.selector = static_cast<uint32_t>(handler_res.selector);
        *entry_regs = cur;
        return;
      }
      LsdsaResult r = run_lsda(fde, lookup, ue, false);
      if (r.kind == EH_FOUND_CLEANUP) {
        cur.pc = static_cast<uint32_t>(r.landing_pad);
        cur.exc_ptr = static_cast<uint32_t>(reinterpret_cast<uintptr_t>(ue));
        cur.selector = 0u;
        *entry_regs = cur;
        return;
      }
    }
    skip = false;
    if (!rh850_step_frame(fde, lookup, cur))
      break;
  }

  std::terminate();
}

#endif /* __RH850__ */
