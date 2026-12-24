#include <stdint.h>

namespace {

struct CppErr {
  int code;
  volatile uint32_t *dtor_flag;
  explicit CppErr(int c, volatile uint32_t *f) : code(c), dtor_flag(f) {}
};

struct RaiiGuard {
  volatile uint32_t *flag;
  uint32_t tag;
  RaiiGuard(volatile uint32_t *f, uint32_t t) : flag(f), tag(t) {}
  ~RaiiGuard() {
    if (flag) {
      *flag = tag;
    }
  }
};

} // namespace

extern "C" int cpp_throw_and_catch(int x) {
  volatile uint32_t guard_flag = 0;
  try {
    RaiiGuard g(&guard_flag, 0x1111u);
    throw CppErr(x + 30, &guard_flag);
  } catch (const CppErr &e) {
    if (guard_flag != 0x1111u) {
      return -1;
    }
    return e.code;
  } catch (...) {
    return -2;
  }
}

extern "C" void cpp_call_rust_with_raii(void (*cb)(void),
                                        volatile uint32_t *cleanup_flag) {
  RaiiGuard g(cleanup_flag, 0xC0DEu);
  cb();
}
