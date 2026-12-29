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
  if (typeid(Derived) == typeid(Derived) && !(typeid(Base) == typeid(Derived)))
    h = (h * 31u) + 29u;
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

  constexpr std::string_view kSv = "RustAuto-CPP17-Full";
  static_assert(kSv.compare("RustAuto-CPP17-Full") == 0);
  static_assert(kSv.compare("RustAuto-CPP17-Fulz") < 0);
  static_assert(kSv.find('C') == 9u);
  static_assert(kSv.find("CPP17") == 9u);
  static_assert(kSv.find("") == 0u);
  static_assert(kSv.find("", kSv.size()) == kSv.size());
  static_assert(kSv.find("missing") == std::string_view::npos);

  volatile size_t sv_len = kSv.size();
  std::string_view sv(kSv.data(), sv_len);
  auto pos = sv.find("CPP17");
  if (pos != std::string_view::npos)
    h = (h * 31u) + static_cast<uint32_t>(pos) + static_cast<uint32_t>(sv.substr(pos, 5u).size());
  if (sv.find('F') == 15u && sv.find('F', 16u) == std::string_view::npos)
    h = (h * 31u) + 41u;
  int cmp_lt = sv.compare("RustAuto-CPP17-Fulz");
  int cmp_gt = sv.compare("RustAuto-CPP17-Fula");
  if (sv.compare(kSv) == 0 && cmp_lt < 0 && cmp_gt > 0)
    h = (h * 31u) + 43u;

  static const char kNulHaystack[] = {'a', 'b', '\0', 'c', 'd', '\0', 'e', 'f'};
  static const char kNulNeedle[] = {'\0', 'c', 'd', '\0', 'e'};
  volatile size_t nul_hlen = sizeof(kNulHaystack);
  volatile size_t nul_nlen = sizeof(kNulNeedle);
  std::string_view nul_h(kNulHaystack, nul_hlen);
  std::string_view nul_n(kNulNeedle, nul_nlen);
  if (nul_h.find('\0') == 2u && nul_h.find('\0', 3u) == 5u &&
      nul_h.find(nul_n) == 2u && nul_h.compare(std::string_view("ab\0cd\0ef", 8u)) == 0 &&
      nul_h.compare(std::string_view("ab\0cd\0eg", 8u)) < 0)
    h = (h * 31u) + 47u;

  char rep_h[96];
  char rep_n[17];
  for (size_t i = 0u; i < 95u; ++i)
    rep_h[i] = 'a';
  rep_h[95] = 'b';
  for (size_t i = 0u; i < 16u; ++i)
    rep_n[i] = 'a';
  rep_n[16] = 'b';
  volatile size_t rep_hlen = sizeof(rep_h);
  volatile size_t rep_nlen = sizeof(rep_n);
  std::string_view rep_hv(rep_h, rep_hlen);
  std::string_view rep_nv(rep_n, rep_nlen);
  if (rep_hv.find(rep_nv) == 79u)
    h = (h * 31u) + 53u;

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
  int msum = static_cast<int>(std::exp(1.0f) * 100.0f)
           + static_cast<int>(std::log(10.0f) * 100.0f)
           + static_cast<int>(std::pow(2.0f, 5.0f))
           + static_cast<int>(std::tan(0.5f) * 100.0f)
           + static_cast<int>(std::atan2(1.0f, 1.0f) * 100.0f)
           + static_cast<int>(std::fmod(17.5f, 4.0f) * 10.0f);
  h = (h * 31u) + static_cast<uint32_t>(msum);

  return static_cast<int>((h % 120u) + 7u);
}
