#include <algorithm>
#include <array>
#include <bitset>
#include <cmath>
#include <csetjmp>
#include <cstdint>
#include <cstdio>
#include <functional>
#include <iterator>
#include <memory>
#include <numeric>
#include <string_view>
#include <tuple>
#include <typeinfo>
#include <utility>
#include <variant>

struct Base {
  uint32_t bval;
  explicit Base(uint32_t b) : bval(b) {}
  virtual ~Base() = default;
  virtual uint32_t score() const { return bval; }
};

struct Mixin {
  uint32_t mval;
  explicit Mixin(uint32_t m) : mval(m) {}
  virtual ~Mixin() = default;
  virtual uint32_t mix() const { return mval * 3u; }
};

struct Derived : Base, Mixin {
  uint32_t dval;
  Derived(uint32_t b, uint32_t m, uint32_t d) : Base(b), Mixin(m), dval(d) {}
  uint32_t score() const override { return bval + dval; }
  uint32_t mix() const override { return mval * 5u + dval; }
};

struct Other : Base {
  explicit Other(uint32_t b) : Base(b) {}
};

static jmp_buf g_jmp;

__attribute__((noinline)) static void deep_jump(int depth, int code) {
  volatile int stop = 0;
  if (stop)
    return;
  if (depth <= 0)
    longjmp(g_jmp, code);
  volatile int pad = depth;
  deep_jump(depth - 1, code + (pad & 1));
}

static uint32_t hash_bytes(uint32_t h, const char *s, size_t n) {
  for (size_t i = 0; i < n; ++i)
    h = (h ^ static_cast<uint8_t>(s[i])) * 16777619u;
  return h;
}

int main() {
  uint32_t h = 2166136261u;

  /* 1. Real RTTI: typeid + single & multiple-inheritance dynamic_cast */
  Derived obj(10u, 20u, 30u);
  Base *bp = &obj;
  if (typeid(*bp) == typeid(Derived))
    h = (h * 31u) + 17u;
  if (typeid(*bp) != typeid(Other))
    h = (h * 31u) + 23u;
  Derived *dp = dynamic_cast<Derived *>(bp);
  if (dp)
    h = (h * 31u) + dp->score();
  Mixin *mp = dynamic_cast<Mixin *>(bp);
  if (mp)
    h = (h * 31u) + mp->mix();
  Other *op = dynamic_cast<Other *>(bp);
  if (!op)
    h = (h * 31u) + 99u;

  /* 2. setjmp/longjmp stress loop (40 iterations > 32 CSAs proves zero leak) */
  volatile uint32_t jmp_acc = 0;
  for (volatile int i = 1; i <= 40; ++i) {
    int rc = setjmp(g_jmp);
    if (rc == 0) {
      int iv = i;
      deep_jump(3, iv);
    } else {
      uint32_t next_acc = (jmp_acc * 37u) ^ static_cast<uint32_t>(rc);
      jmp_acc = next_acc;
    }
  }
  h ^= jmp_acc;

  /* 3. Expanded C++17 STL */
  auto up = std::make_unique<Derived>(5u, 7u, 11u);
  h = (h * 31u) + up->score() + up->mix();

  std::string_view sv = "RustAuto-CPP17-Full";
  auto pos = sv.find("CPP17");
  if (pos != std::string_view::npos)
    h = (h * 31u) + static_cast<uint32_t>(pos) + static_cast<uint32_t>(sv.substr(pos, 5u).size());

  std::array<int32_t, 8> nums{};
  std::iota(std::begin(nums), std::end(nums), 1);
  int32_t sum = std::accumulate(std::begin(nums), std::end(nums), 0);
  h = (h * 31u) + static_cast<uint32_t>(sum + std::gcd(84, 30));

  auto tup = std::make_tuple(13u, 29u, 41u);
  h = (h * 31u) + std::get<0>(tup) + std::get<1>(tup) * 3u + std::get<2>(tup) * 5u;

  std::variant<int32_t, uint32_t> var(int32_t{77});
  h = (h * 31u) + static_cast<uint32_t>(std::get<int32_t>(var));
  var = uint32_t{123u};
  uint32_t visited = std::visit([](auto v) -> uint32_t { return static_cast<uint32_t>(v) + 9u; }, var);
  h = (h * 31u) + visited;

  std::function<uint32_t(uint32_t)> fn = [sum](uint32_t x) { return x * 3u + static_cast<uint32_t>(sum); };
  h = (h * 31u) + fn(17u);

  std::bitset<16> bits(0xA55Au);
  bits.set(0u);
  bits.reset(15u);
  h = (h * 31u) + static_cast<uint32_t>(bits.count() * 13u + bits.to_ulong());

  /* 4. Expanded C11 stdio %f/%+ & math.h functions */
  char fbuf[64];
  int flen = std::snprintf(fbuf, sizeof(fbuf), "%.2f:%+.1f:%s", 3.25, 1.5, "OK");
  h = hash_bytes(h, fbuf, static_cast<size_t>(flen));
  int msum = static_cast<int>(std::expf(1.0f) * 100.0f)
           + static_cast<int>(std::logf(10.0f) * 100.0f)
           + static_cast<int>(std::powf(2.0f, 5.0f))
           + static_cast<int>(std::tanf(0.5f) * 100.0f)
           + static_cast<int>(std::atan2f(1.0f, 1.0f) * 100.0f)
           + static_cast<int>(std::fmodf(17.5f, 4.0f) * 10.0f);
  h = (h * 31u) + static_cast<uint32_t>(msum);

  return static_cast<int>((h % 120u) + 7u);
}
