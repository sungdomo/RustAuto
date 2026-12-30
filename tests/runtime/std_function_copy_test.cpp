#include <cstdint>
#include <functional>

extern "C" {
void *malloc(size_t);
void free(void *);
}

static size_t g_last_alloc_size = 0;

void *operator new(size_t sz) {
  g_last_alloc_size = sz;
  return malloc(sz);
}

void operator delete(void *p) noexcept { free(p); }
void operator delete(void *p, size_t) noexcept { free(p); }

struct BigCallable {
  uint64_t data[8];

  int operator()(int x) const {
    uint64_t acc = static_cast<uint64_t>(x);
    for (int i = 0; i < 8; ++i)
      acc += data[i];
    return static_cast<int>(acc);
  }
};

int main() {
  BigCallable c{{1, 2, 3, 4, 5, 6, 7, 8}};
  static_assert(sizeof(BigCallable) == 64u);

  g_last_alloc_size = 0;
  std::function<int(int)> f1(c);
  if (g_last_alloc_size < sizeof(BigCallable) || f1(10) != 46)
    return 1;

  // Copy-construct heap-allocated (> 24B) callable without heap overflow.
  g_last_alloc_size = 0;
  std::function<int(int)> f2(f1);
  if (g_last_alloc_size < sizeof(BigCallable))
    return 2;
  if (f2(20) != 56 || f1(30) != 66)
    return 3;

  // Copy-assign heap-allocated callable over existing callable.
  BigCallable c2{{10, 20, 30, 40, 50, 60, 70, 80}};
  std::function<int(int)> f3(c2);
  g_last_alloc_size = 0;
  f2 = f3;
  if (g_last_alloc_size < sizeof(BigCallable))
    return 4;
  if (f2(5) != 365 || f3(1) != 361)
    return 5;

  // Move-only callable stored inline (<= 24B) must compile and move cleanly.
  struct MoveOnly {
    int val;
    MoveOnly(int v) : val(v) {}
    MoveOnly(const MoveOnly &) = delete;
    MoveOnly &operator=(const MoveOnly &) = delete;
    MoveOnly(MoveOnly &&o) noexcept : val(o.val) { o.val = -1; }
    int operator()(int x) const { return val + x; }
  };
  std::function<int(int)> fm1(MoveOnly(100));
  std::function<int(int)> fm2;
  fm2 = static_cast<std::function<int(int)> &&>(fm1);
  if (fm1 || !fm2 || fm2(23) != 123)
    return 6;

  return 0;
}
