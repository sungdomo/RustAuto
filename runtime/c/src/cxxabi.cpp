#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <exception>
#include <new>
#include <typeinfo>

#include "rustauto_lock.h"

namespace std {

const nothrow_t nothrow{};

type_info::~type_info() = default;

bad_cast::~bad_cast() noexcept = default;
const char *bad_cast::what() const noexcept { return "std::bad_cast"; }

exception::~exception() noexcept = default;
const char *exception::what() const noexcept { return "std::exception"; }

static RUSTAUTO_SHARED_BSS terminate_handler g_terminate = nullptr;
static RUSTAUTO_SHARED_BSS rustauto_spinlock_t g_term_lock = RUSTAUTO_SPINLOCK_INIT;

terminate_handler set_terminate(terminate_handler handler) noexcept {
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_term_lock);
  terminate_handler prev = g_terminate;
  g_terminate = handler;
  rustauto_spin_unlock_irqrestore(&g_term_lock, irq_state);
  return prev;
}

terminate_handler get_terminate() noexcept {
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_term_lock);
  terminate_handler h = g_terminate;
  rustauto_spin_unlock_irqrestore(&g_term_lock, irq_state);
  return h;
}

[[noreturn]] void terminate() noexcept {
  terminate_handler h = get_terminate();
  if (h)
    h();
  std::abort();
}

} // namespace std

void *operator new(size_t size) {
  void *p = std::malloc(size ? size : 1u);
  if (!p)
    std::terminate();
  return p;
}

void *operator new[](size_t size) { return ::operator new(size); }

void *operator new(size_t size, const std::nothrow_t &) noexcept {
  return std::malloc(size ? size : 1u);
}

void *operator new[](size_t size, const std::nothrow_t &) noexcept {
  return std::malloc(size ? size : 1u);
}

void operator delete(void *ptr) noexcept { std::free(ptr); }
void operator delete(void *ptr, size_t) noexcept { std::free(ptr); }
void operator delete[](void *ptr) noexcept { std::free(ptr); }
void operator delete[](void *ptr, size_t) noexcept { std::free(ptr); }
void operator delete(void *ptr, const std::nothrow_t &) noexcept { std::free(ptr); }
void operator delete[](void *ptr, const std::nothrow_t &) noexcept { std::free(ptr); }

static void *alloc_aligned_cxx(size_t size, std::align_val_t al) noexcept {
  size_t alignment = static_cast<size_t>(al);
  if (alignment == 0u || (alignment & (alignment - 1u)) != 0u)
    return nullptr;
  size_t req = size ? size : 1u;
  if (req > SIZE_MAX - (alignment - 1u))
    return nullptr;
  req = (req + (alignment - 1u)) & ~(alignment - 1u);
  return std::aligned_alloc(alignment, req);
}

void *operator new(size_t size, std::align_val_t al) {
  void *p = alloc_aligned_cxx(size, al);
  if (!p)
    std::terminate();
  return p;
}

void *operator new[](size_t size, std::align_val_t al) {
  return ::operator new(size, al);
}

void *operator new(size_t size, std::align_val_t al, const std::nothrow_t &) noexcept {
  return alloc_aligned_cxx(size, al);
}

void *operator new[](size_t size, std::align_val_t al, const std::nothrow_t &) noexcept {
  return alloc_aligned_cxx(size, al);
}

void operator delete(void *ptr, std::align_val_t) noexcept { std::free(ptr); }
void operator delete(void *ptr, size_t, std::align_val_t) noexcept { std::free(ptr); }
void operator delete[](void *ptr, std::align_val_t) noexcept { std::free(ptr); }
void operator delete[](void *ptr, size_t, std::align_val_t) noexcept { std::free(ptr); }
void operator delete(void *ptr, std::align_val_t, const std::nothrow_t &) noexcept {
  std::free(ptr);
}
void operator delete[](void *ptr, std::align_val_t, const std::nothrow_t &) noexcept {
  std::free(ptr);
}

namespace __cxxabiv1 {

class __fundamental_type_info : public std::type_info {
public:
  explicit __fundamental_type_info(const char *n) noexcept : std::type_info(n) {}
  ~__fundamental_type_info() override;
};
__fundamental_type_info::~__fundamental_type_info() = default;

class __pointer_type_info : public std::type_info {
public:
  unsigned int __flags;
  const std::type_info *__pointee;
  explicit __pointer_type_info(const char *n) noexcept : std::type_info(n) {}
  ~__pointer_type_info() override;
};
__pointer_type_info::~__pointer_type_info() = default;

class __class_type_info : public std::type_info {
public:
  explicit __class_type_info(const char *n) noexcept : std::type_info(n) {}
  ~__class_type_info() override;
};
__class_type_info::~__class_type_info() = default;

class __si_class_type_info : public __class_type_info {
public:
  const __class_type_info *__base_type;
  explicit __si_class_type_info(const char *n, const __class_type_info *b) noexcept
      : __class_type_info(n), __base_type(b) {}
  ~__si_class_type_info() override;
};
__si_class_type_info::~__si_class_type_info() = default;

struct __base_class_type_info {
  const __class_type_info *__base_type;
  long __offset_flags;
  static constexpr long __virtual_mask = 0x1;
  static constexpr long __public_mask = 0x2;
  static constexpr int __offset_shift = 8;
  bool is_virtual() const noexcept { return (__offset_flags & __virtual_mask) != 0; }
  bool is_public() const noexcept { return (__offset_flags & __public_mask) != 0; }
  ptrdiff_t offset() const noexcept {
    return static_cast<ptrdiff_t>(__offset_flags >> __offset_shift);
  }
};

class __vmi_class_type_info : public __class_type_info {
public:
  unsigned int __flags;
  unsigned int __base_count;
  __base_class_type_info __base_info[1];
  explicit __vmi_class_type_info(const char *n) noexcept : __class_type_info(n) {}
  ~__vmi_class_type_info() override;
};
__vmi_class_type_info::~__vmi_class_type_info() = default;

static bool type_eq(const std::type_info *a, const std::type_info *b) noexcept {
  if (a == b)
    return true;
  if (!a || !b)
    return false;
  return *a == *b;
}

static bool is_si_type(const std::type_info *ti) noexcept {
  const void *v1 = *reinterpret_cast<const void *const *>(ti);
  const __si_class_type_info dummy("", nullptr);
  const void *v2 = *reinterpret_cast<const void *const *>(&dummy);
  return v1 == v2;
}

static bool is_vmi_type(const std::type_info *ti) noexcept {
  const void *v1 = *reinterpret_cast<const void *const *>(ti);
  const __vmi_class_type_info dummy("");
  const void *v2 = *reinterpret_cast<const void *const *>(&dummy);
  return v1 == v2;
}

struct PublicBaseSearch {
  const void *match = nullptr;
  bool ambiguous = false;

  void record(const void *hit) noexcept {
    if (!hit)
      return;
    if (!match) {
      match = hit;
    } else if (match != hit) {
      ambiguous = true;
    }
  }
};

static const void *adjust_base_ptr(const void *obj,
                                   const __base_class_type_info &bi) noexcept {
  const auto *bytes = static_cast<const uint8_t *>(obj);
  if (bi.is_virtual()) {
    const uintptr_t *vptr = *reinterpret_cast<const uintptr_t *const *>(obj);
    const ptrdiff_t vbase_off =
        *reinterpret_cast<const ptrdiff_t *>(reinterpret_cast<const uint8_t *>(vptr) + bi.offset());
    return bytes + vbase_off;
  }
  return bytes + bi.offset();
}

template <typename Visitor>
static bool walk_public_bases(const void *obj,
                              const __class_type_info *cur_ti,
                              Visitor &&visit) noexcept {
  if (!cur_ti)
    return false;
  if (visit(obj, cur_ti))
    return true;

  if (is_si_type(cur_ti)) {
    const auto *si = static_cast<const __si_class_type_info *>(cur_ti);
    return walk_public_bases(obj, si->__base_type, visit);
  }

  if (is_vmi_type(cur_ti)) {
    const auto *vmi = static_cast<const __vmi_class_type_info *>(cur_ti);
    for (unsigned int i = 0; i < vmi->__base_count; ++i) {
      const __base_class_type_info &bi = vmi->__base_info[i];
      if (!bi.is_public())
        continue;
      const void *base_ptr = obj ? adjust_base_ptr(obj, bi) : nullptr;
      if (walk_public_bases(base_ptr, bi.__base_type, visit))
        return true;
    }
  }
  return false;
}

static void search_public_base(const void *obj,
                               const __class_type_info *cur_ti,
                               const __class_type_info *dst_ti,
                               PublicBaseSearch &out) noexcept {
  if (!obj || !cur_ti || !dst_ti || out.ambiguous)
    return;
  walk_public_bases(
      obj, cur_ti, [&](const void *sub_obj, const __class_type_info *sub_ti) noexcept {
        if (type_eq(sub_ti, dst_ti)) {
          out.record(sub_obj);
          return out.ambiguous;
        }
        return false;
      });
}

static const void *find_unique_public_base(const void *obj,
                                           const __class_type_info *cur_ti,
                                           const __class_type_info *dst_ti) noexcept {
  PublicBaseSearch res;
  search_public_base(obj, cur_ti, dst_ti, res);
  return res.ambiguous ? nullptr : res.match;
}

static bool is_public_subobject(const void *obj,
                                const __class_type_info *cur_ti,
                                const __class_type_info *target_ti,
                                const void *target_addr) noexcept {
  if (!obj || !cur_ti || !target_ti || !target_addr)
    return false;
  return walk_public_bases(
      obj, cur_ti, [&](const void *sub_obj, const __class_type_info *sub_ti) noexcept {
        return sub_obj == target_addr && type_eq(sub_ti, target_ti);
      });
}

static const void *find_public_base(const void *obj,
                                    const __class_type_info *cur_ti,
                                    const __class_type_info *dst_ti) noexcept {
  if (!obj || !cur_ti || !dst_ti)
    return nullptr;
  const void *hit = nullptr;
  walk_public_bases(
      obj, cur_ti, [&](const void *sub_obj, const __class_type_info *sub_ti) noexcept {
        if (type_eq(sub_ti, dst_ti)) {
          hit = sub_obj;
          return true;
        }
        return false;
      });
  return hit;
}

static bool is_ptr_type(const std::type_info *ti) noexcept {
  const void *v1 = *reinterpret_cast<const void *const *>(ti);
  const __pointer_type_info dummy("");
  const void *v2 = *reinterpret_cast<const void *const *>(&dummy);
  return v1 == v2;
}

static bool is_public_base_type(const __class_type_info *src_ti,
                                const __class_type_info *dst_ti) noexcept {
  if (!src_ti || !dst_ti)
    return false;
  return walk_public_bases(
      nullptr, src_ti, [&](const void *, const __class_type_info *sub_ti) noexcept {
        return type_eq(sub_ti, dst_ti);
      });
}

extern "C" bool __rustauto_catch_match(const std::type_info *thrown_ti,
                                       const std::type_info *catch_ti,
                                       void *thrown_obj,
                                       void **out_adjusted) noexcept {
  if (!catch_ti) {
    *out_adjusted = thrown_obj;
    return true;
  }
  if (!thrown_ti)
    return false;
  if (is_ptr_type(thrown_ti)) {
    if (!is_ptr_type(catch_ti))
      return false;
    const auto *tp = static_cast<const __pointer_type_info *>(thrown_ti);
    const auto *cp = static_cast<const __pointer_type_info *>(catch_ti);
    if (!tp->__pointee || !cp->__pointee)
      return false;
    /* Require catch to be at least as cv-qualified as thrown (bit 0 = const, bit 1 = volatile). */
    if ((tp->__flags & ~cp->__flags) != 0u)
      return false;
    void *inner = *reinterpret_cast<void *const *>(thrown_obj);
    if (type_eq(tp->__pointee, cp->__pointee) || type_eq(cp->__pointee, &typeid(void))) {
      *out_adjusted = inner;
      return true;
    }
    if (is_si_type(tp->__pointee) || is_vmi_type(tp->__pointee)) {
      if (!inner) {
        if (is_public_base_type(static_cast<const __class_type_info *>(tp->__pointee),
                                static_cast<const __class_type_info *>(cp->__pointee))) {
          *out_adjusted = nullptr;
          return true;
        }
        return false;
      }
      if (const void *adj = find_public_base(
              inner,
              static_cast<const __class_type_info *>(tp->__pointee),
              static_cast<const __class_type_info *>(cp->__pointee))) {
        *out_adjusted = const_cast<void *>(adj);
        return true;
      }
    }
    return false;
  }
  if (type_eq(thrown_ti, catch_ti)) {
    *out_adjusted = thrown_obj;
    return true;
  }
  if (is_si_type(thrown_ti) || is_vmi_type(thrown_ti)) {
    if (const void *adj = find_public_base(
            thrown_obj,
            static_cast<const __class_type_info *>(thrown_ti),
            static_cast<const __class_type_info *>(catch_ti))) {
      *out_adjusted = const_cast<void *>(adj);
      return true;
    }
  }
  return false;
}

} // namespace __cxxabiv1

extern "C" {

void *__dynamic_cast(const void *sub,
                     const __cxxabiv1::__class_type_info *src,
                     const __cxxabiv1::__class_type_info *dst,
                     ptrdiff_t) {
  if (!sub || !dst)
    return nullptr;
  const ptrdiff_t *vptr = *reinterpret_cast<const ptrdiff_t *const *>(sub);
  ptrdiff_t offset_to_top = vptr[-2];
  const auto *whole_ti = reinterpret_cast<const __cxxabiv1::__class_type_info *>(vptr[-1]);
  const void *whole_obj = static_cast<const uint8_t *>(sub) + offset_to_top;
  if (src && !__cxxabiv1::is_public_subobject(whole_obj, whole_ti, src, sub)) {
    return const_cast<void *>(__cxxabiv1::find_unique_public_base(sub, src, dst));
  }
  return const_cast<void *>(__cxxabiv1::find_unique_public_base(whole_obj, whole_ti, dst));
}

void __cxa_pure_virtual(void) { std::terminate(); }

static RUSTAUTO_SHARED_BSS rustauto_spinlock_t g_guard_lock = RUSTAUTO_SPINLOCK_INIT;

int __cxa_guard_acquire(uint64_t *guard) {
  uint8_t *flag = reinterpret_cast<uint8_t *>(guard);
  if (__atomic_load_n(&flag[0], __ATOMIC_ACQUIRE) != 0u)
    return 0;
  for (;;) {
    uint32_t irq_state = rustauto_spin_lock_irqsave(&g_guard_lock);
    if (__atomic_load_n(&flag[0], __ATOMIC_ACQUIRE) != 0u) {
      rustauto_spin_unlock_irqrestore(&g_guard_lock, irq_state);
      return 0;
    }
    if (flag[1] == 0u) {
      flag[1] = 1u;
      rustauto_spin_unlock_irqrestore(&g_guard_lock, irq_state);
      return 1;
    }
    rustauto_spin_unlock_irqrestore(&g_guard_lock, irq_state);
    __asm__ volatile("" ::: "memory");
  }
}

void __cxa_guard_release(uint64_t *guard) {
  uint8_t *flag = reinterpret_cast<uint8_t *>(guard);
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_guard_lock);
  flag[1] = 0u;
  __atomic_store_n(&flag[0], 1u, __ATOMIC_RELEASE);
  rustauto_spin_unlock_irqrestore(&g_guard_lock, irq_state);
}

void __cxa_guard_abort(uint64_t *guard) {
  uint8_t *flag = reinterpret_cast<uint8_t *>(guard);
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_guard_lock);
  flag[1] = 0u;
  rustauto_spin_unlock_irqrestore(&g_guard_lock, irq_state);
}

struct AtexitEntry {
  void (*fn)(void *);
  void *arg;
  void *dso;
};

static constexpr size_t kMaxAtexit = 64u;
static RUSTAUTO_SHARED_BSS AtexitEntry g_atexit[kMaxAtexit];
static RUSTAUTO_SHARED_BSS size_t g_atexit_count = 0u;
static RUSTAUTO_SHARED_BSS rustauto_spinlock_t g_atexit_lock = RUSTAUTO_SPINLOCK_INIT;

int __cxa_atexit(void (*fn)(void *), void *arg, void *dso) {
  if (!fn)
    return -1;
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_atexit_lock);
  if (g_atexit_count >= kMaxAtexit) {
    rustauto_spin_unlock_irqrestore(&g_atexit_lock, irq_state);
    return -1;
  }
  g_atexit[g_atexit_count++] = AtexitEntry{fn, arg, dso};
  rustauto_spin_unlock_irqrestore(&g_atexit_lock, irq_state);
  return 0;
}

void __cxa_finalize(void *dso) {
  for (;;) {
    void (*fn)(void *) = nullptr;
    void *arg = nullptr;
    uint32_t irq_state = rustauto_spin_lock_irqsave(&g_atexit_lock);
    for (size_t i = g_atexit_count; i > 0u; --i) {
      AtexitEntry &e = g_atexit[i - 1u];
      if (e.fn && (!dso || e.dso == dso)) {
        fn = e.fn;
        arg = e.arg;
        e.fn = nullptr;
        break;
      }
    }
    rustauto_spin_unlock_irqrestore(&g_atexit_lock, irq_state);
    if (!fn)
      break;
    fn(arg);
  }
}

} // extern "C"
