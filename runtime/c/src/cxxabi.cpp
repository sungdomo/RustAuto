#include <cstdint>
#include <cstdlib>
#include <new>

namespace std {
const nothrow_t nothrow{};
}

void *operator new(size_t size) {
  void *p = std::malloc(size ? size : 1u);
  if (!p)
    std::abort();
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

extern "C" {

void __cxa_pure_virtual(void) { std::abort(); }

int __cxa_guard_acquire(uint64_t *guard) {
  uint8_t *flag = reinterpret_cast<uint8_t *>(guard);
  if (*flag != 0u)
    return 0;
  return 1;
}

void __cxa_guard_release(uint64_t *guard) {
  uint8_t *flag = reinterpret_cast<uint8_t *>(guard);
  *flag = 1u;
}

void __cxa_guard_abort(uint64_t *) {}

struct AtexitEntry {
  void (*fn)(void *);
  void *arg;
  void *dso;
};

static constexpr size_t kMaxAtexit = 64u;
static AtexitEntry g_atexit[kMaxAtexit];
static size_t g_atexit_count = 0u;

int __cxa_atexit(void (*fn)(void *), void *arg, void *dso) {
  if (!fn || g_atexit_count >= kMaxAtexit)
    return -1;
  g_atexit[g_atexit_count++] = AtexitEntry{fn, arg, dso};
  return 0;
}

void __cxa_finalize(void *dso) {
  for (size_t i = g_atexit_count; i > 0u; --i) {
    AtexitEntry &e = g_atexit[i - 1u];
    if (e.fn && (!dso || e.dso == dso)) {
      void (*fn)(void *) = e.fn;
      void *arg = e.arg;
      e.fn = nullptr;
      fn(arg);
    }
  }
}

} // extern "C"
