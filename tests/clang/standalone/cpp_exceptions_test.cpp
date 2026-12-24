#include <cstdint>
#include <exception>

static int g_trace = 0;

struct ScopeLog {
  int delta;
  explicit ScopeLog(int d) : delta(d) {}
  ~ScopeLog() { g_trace += delta; }
};

struct ExBase {
  int base_val;
  explicit ExBase(int b) : base_val(b) {}
  virtual ~ExBase() = default;
  virtual int code() const { return base_val; }
};

struct ExMixin {
  int mix_val;
  explicit ExMixin(int m) : mix_val(m) {}
  virtual ~ExMixin() = default;
  virtual int mix() const { return mix_val * 2; }
};

struct ExDerived : ExBase, ExMixin {
  int d_val;
  ExDerived(int b, int m, int d) : ExBase(b), ExMixin(m), d_val(d) {}
  int code() const override { return base_val + d_val; }
  int mix() const override { return mix_val * 3 + d_val; }
};

static int g_dtor_count = 0;

struct CountedEx {
  int v;
  explicit CountedEx(int x) : v(x) {}
  CountedEx(const CountedEx &o) : v(o.v) {}
  ~CountedEx() { g_dtor_count++; }
};

__attribute__((noinline)) static void throw_int(int x) {
  ScopeLog s(1);
  if (x != 0)
    throw x;
}

__attribute__((noinline)) static void mid_cleanup(int x) {
  ScopeLog s(10);
  throw_int(x);
}

__attribute__((noinline)) static void outer_cleanup(int x) {
  ScopeLog s(100);
  mid_cleanup(x);
}

__attribute__((noinline)) static void throw_derived(int b, int m, int d) {
  ScopeLog s(3);
  throw ExDerived(b, m, d);
}

__attribute__((noinline)) static void rethrow_once(int x) {
  try {
    throw_int(x);
  } catch (...) {
    g_trace += 7;
    throw;
  }
}

__attribute__((noinline)) static void throw_counted(int v) {
  throw CountedEx(v);
}

int main() {
  uint32_t h = 2166136261u;

  /* 1. Simple throw/catch int */
  try {
    throw_int(42);
    return 1;
  } catch (int v) {
    h = (h ^ static_cast<uint32_t>(v + g_trace)) * 16777619u;
  }

  /* 2. Multi-frame RAII cleanup (_Unwind_Resume chain) */
  g_trace = 0;
  try {
    outer_cleanup(17);
    return 2;
  } catch (int v) {
    h = (h ^ static_cast<uint32_t>(v * 1000 + g_trace)) * 16777619u;
  }

  /* 3. Polymorphic catch by Base& and multiple-inheritance Mixin& */
  g_trace = 0;
  try {
    throw_derived(10, 20, 5);
    return 3;
  } catch (const ExBase &b) {
    h = (h ^ static_cast<uint32_t>(b.code() + g_trace)) * 16777619u;
  }
  try {
    throw_derived(10, 20, 5);
    return 4;
  } catch (const ExMixin &m) {
    h = (h ^ static_cast<uint32_t>(m.mix())) * 16777619u;
  }

  /* 4. catch (...) + rethrow (throw;) + nested try/catch */
  g_trace = 0;
  try {
    rethrow_once(99);
    return 5;
  } catch (int v) {
    int inner = 0;
    try {
      throw_int(5);
    } catch (int iv) {
      inner = iv;
    }
    h = (h ^ static_cast<uint32_t>(v + inner + g_trace)) * 16777619u;
  }

  /* 5. Exception destructor invocation + uncaught_exceptions() */
  int base_unc = std::uncaught_exceptions();
  int dtor_before = g_dtor_count;
  try {
    throw_counted(77);
    return 6;
  } catch (const CountedEx &e) {
    h = (h ^ static_cast<uint32_t>(e.v + base_unc)) * 16777619u;
  }
  h = (h ^ static_cast<uint32_t>(g_dtor_count - dtor_before)) * 16777619u;

  /* 6. 40-iteration throw/catch stress loop (> 32 CSAs proves zero leak) */
  volatile uint32_t loop_acc = 0u;
  for (volatile int i = 1; i <= 40; ++i) {
    try {
      int iv = i;
      throw_int(iv);
    } catch (int v) {
      uint32_t next = (loop_acc * 37u) ^ static_cast<uint32_t>(v);
      loop_acc = next;
    }
  }
  h ^= loop_acc;

  return static_cast<int>((h % 120u) + 7u);
}
