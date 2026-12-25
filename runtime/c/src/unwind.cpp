#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <exception>
#include <typeinfo>

struct _Unwind_Context;

extern "C" {
extern uint32_t _rustauto_core_id(void);
extern const void *__rustauto_catch_match(const std::type_info *thrown_ti,
                                          const std::type_info *catch_ti,
                                          void *thrown_obj) noexcept;
extern int _Unwind_RaiseException(void *exc);
extern void *_Unwind_GetLanguageSpecificData(_Unwind_Context *ctx);
extern void *_Unwind_GetRegionStart(_Unwind_Context *ctx);
extern void *_Unwind_GetIPInfo(_Unwind_Context *ctx, int *ip_before_insn);
extern void _Unwind_SetIP(_Unwind_Context *ctx, void *val);
extern void _Unwind_SetGR(_Unwind_Context *ctx, int reg, void *val);
}

static constexpr uint64_t kCxxExceptionClass = 0x434C4E47432B2B00ULL; /* "CLNGC++\0" */
static constexpr uint32_t kMaxCores = 8u;

static constexpr int kUrcFatalPhase1Error = 3;
static constexpr int kUrcHandlerFound = 6;
static constexpr int kUrcInstallContext = 7;
static constexpr int kUrcContinueUnwind = 8;

static constexpr int kUaSearchPhase = 1;
static constexpr int kUaHandlerFrame = 4;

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
  cxa->handlerSwitchValue = 0;
  cxa->actionRecord = nullptr;
  cxa->languageSpecificData = nullptr;
  cxa->catchTemp = 0;
  cxa->adjustedPtr = obj_from_cxa(cxa);
  st.uncaught_count++;
  _Unwind_RaiseException(&cxa->unwindHeader);
  std::terminate();
}

} // extern "C"

/* -------------------------------------------------------------------------- */
/* DWARF LSDA Helpers for __gxx_personality_v0                                */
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
  case 0x00u:
  case 0x03u:
    val = read_u32_unaligned(p);
    p += 4;
    break;
  case 0x0Bu:
    val = static_cast<uintptr_t>(static_cast<int32_t>(read_u32_unaligned(p)));
    p += 4;
    break;
  case 0x02u:
    val = read_u16_unaligned(p);
    p += 2;
    break;
  case 0x0Au:
    val = static_cast<uintptr_t>(static_cast<int16_t>(read_u16_unaligned(p)));
    p += 2;
    break;
  case 0x01u:
    val = static_cast<uintptr_t>(read_uleb128(p));
    break;
  case 0x09u:
    val = static_cast<uintptr_t>(read_sleb128(p));
    break;
  default:
    return 0;
  }
  if (apply_rel) {
    if ((enc & 0x70u) == 0x10u)
      val += reinterpret_cast<uintptr_t>(field);
    if ((enc & 0x80u) != 0u && val != 0u)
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

enum EhMatchKind {
  EH_CONTINUE = 0,
  EH_FOUND_HANDLER = 1,
  EH_FOUND_CLEANUP = 2,
};

struct LsdaResult {
  EhMatchKind kind;
  uintptr_t landing_pad;
  int32_t selector;
  void *adjusted_ptr;
};

static LsdaResult run_lsda(uintptr_t lsda, uintptr_t region_start, uintptr_t lookup_pc,
                           uint64_t exc_class, UnwindException *ue, bool search_only) {
  LsdaResult res{EH_CONTINUE, 0u, 0, nullptr};
  if (!lsda)
    return res;

  const uint8_t *p = reinterpret_cast<const uint8_t *>(lsda);
  uint8_t lpstart_enc = *p++;
  uintptr_t lpstart = (lpstart_enc == 0xFFu) ? region_start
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

  uintptr_t ip_rel = lookup_pc - region_start;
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

  bool is_cxx = (exc_class == kCxxExceptionClass);
  CxaException *cxa = is_cxx ? cxa_from_unwind(ue) : nullptr;
  void *thrown_obj = cxa ? obj_from_cxa(cxa) : nullptr;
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
      if (is_cxx) {
        if (const void *adj = __rustauto_catch_match(cxa->exceptionType, catch_ti, thrown_obj)) {
          res.kind = EH_FOUND_HANDLER;
          res.landing_pad = lpad_addr;
          res.selector = static_cast<int32_t>(tfilter);
          res.adjusted_ptr = const_cast<void *>(adj);
          return res;
        }
      } else if (catch_ti == nullptr) {
        res.kind = EH_FOUND_HANDLER;
        res.landing_pad = lpad_addr;
        res.selector = static_cast<int32_t>(tfilter);
        res.adjusted_ptr = ue;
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

extern "C" int __gxx_personality_v0(int version, int actions, uint64_t exc_class,
                                    UnwindException *ue, _Unwind_Context *ctx) {
  if (version != 1 || !ctx)
    return kUrcFatalPhase1Error;

  uintptr_t lsda = reinterpret_cast<uintptr_t>(_Unwind_GetLanguageSpecificData(ctx));
  if (!lsda)
    return kUrcContinueUnwind;

  const bool is_cxx = (exc_class == kCxxExceptionClass);
  const bool search_only = (actions & kUaSearchPhase) != 0;

  /* Phase 2 fast path: reuse Phase 1 cached handler state for native C++ exceptions. */
  if (!search_only && (actions & kUaHandlerFrame) != 0 && is_cxx) {
    CxaException *cxa = cxa_from_unwind(ue);
    if (cxa->catchTemp != 0u &&
        cxa->languageSpecificData == reinterpret_cast<const uint8_t *>(lsda)) {
      _Unwind_SetGR(ctx, kExcPtrReg, reinterpret_cast<void *>(ue));
      _Unwind_SetGR(ctx, kExcSelReg,
                    reinterpret_cast<void *>(static_cast<uintptr_t>(cxa->handlerSwitchValue)));
      _Unwind_SetIP(ctx, reinterpret_cast<void *>(cxa->catchTemp));
      return kUrcInstallContext;
    }
  }

  int ip_before_insn = 0;
  uintptr_t ip = reinterpret_cast<uintptr_t>(_Unwind_GetIPInfo(ctx, &ip_before_insn));
  uintptr_t lookup_pc = ip_before_insn ? ip : (ip - 1u);
  uintptr_t region_start = reinterpret_cast<uintptr_t>(_Unwind_GetRegionStart(ctx));

  LsdaResult r = run_lsda(lsda, region_start, lookup_pc, exc_class, ue, search_only);
  if (search_only) {
    if (r.kind == EH_FOUND_HANDLER) {
      if (is_cxx) {
        CxaException *cxa = cxa_from_unwind(ue);
        cxa->languageSpecificData = reinterpret_cast<const uint8_t *>(lsda);
        cxa->catchTemp = r.landing_pad;
        cxa->handlerSwitchValue = r.selector;
        cxa->adjustedPtr = r.adjusted_ptr;
      }
      return kUrcHandlerFound;
    }
    return kUrcContinueUnwind;
  }

  if (r.kind == EH_FOUND_HANDLER) {
    if (is_cxx)
      cxa_from_unwind(ue)->adjustedPtr = r.adjusted_ptr;
    _Unwind_SetGR(ctx, kExcPtrReg, reinterpret_cast<void *>(ue));
    _Unwind_SetGR(ctx, kExcSelReg, reinterpret_cast<void *>(static_cast<uintptr_t>(r.selector)));
    _Unwind_SetIP(ctx, reinterpret_cast<void *>(r.landing_pad));
    return kUrcInstallContext;
  }
  if (r.kind == EH_FOUND_CLEANUP) {
    _Unwind_SetGR(ctx, kExcPtrReg, reinterpret_cast<void *>(ue));
    _Unwind_SetGR(ctx, kExcSelReg, nullptr);
    _Unwind_SetIP(ctx, reinterpret_cast<void *>(r.landing_pad));
    return kUrcInstallContext;
  }
  return kUrcContinueUnwind;
}
