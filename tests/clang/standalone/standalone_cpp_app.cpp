#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <new>
#include <optional>
#include <utility>

static uint32_t g_ctor_trace = 0x1357u;

struct GlobalInit {
  uint32_t val;
  explicit GlobalInit(uint32_t v) : val(v) {
    g_ctor_trace = (g_ctor_trace * 33u) ^ (v + 7u);
  }
  ~GlobalInit() { g_ctor_trace ^= 0xDEADu; }
};

/* Exercises .init_array before main() and __cxa_atexit destructor registration */
static GlobalInit g_init_a(0x21u);
static GlobalInit g_init_b(0x42u);

struct Widget {
  uint32_t base;
  explicit Widget(uint32_t b) : base(b) {}
  virtual ~Widget() = default;
  virtual uint32_t compute(uint32_t x) const { return x + base; }
};

struct ScaledWidget : Widget {
  uint32_t factor;
  ScaledWidget(uint32_t b, uint32_t f) : Widget(b), factor(f) {}
  uint32_t compute(uint32_t x) const override { return x * factor + base; }
};

static uint32_t get_static_token(uint32_t seed) {
  /* Exercises __cxa_guard_acquire / __cxa_guard_release */
  static Widget s_widget(seed ^ 0x5Au);
  return s_widget.compute(12u);
}

static std::optional<uint32_t> checked_mul(uint32_t a, uint32_t b) {
  if (a > 1000u || b > 1000u)
    return std::nullopt;
  return a * b;
}

int main() {
  uint32_t h = g_ctor_trace;
  h = (h * 31u) ^ get_static_token(17u);
  h = (h * 31u) ^ get_static_token(99u); /* must reuse initialized static */

  /* std::array + std::sort + std::clamp */
  std::array<int32_t, 6> arr = {31, -5, 14, 2, 88, 9};
  std::sort(arr.begin(), arr.end());
  for (int32_t v : arr)
    h = (h * 37u) ^ static_cast<uint32_t>(std::clamp(v, -3, 50) + 100);

  /* Empty and single-element std::sort */
  std::array<int32_t, 1> single = {42};
  std::sort(single.begin(), single.begin());
  std::sort(single.begin(), single.end());
  if (single[0] != 42)
    return 4;
  h = (h * 31u) ^ static_cast<uint32_t>(single[0]);

  /* Duplicates and all-equal std::sort */
  std::array<int32_t, 8> dup = {5, 1, 5, 3, 1, 5, 3, 1};
  std::sort(dup.begin(), dup.end());
  for (size_t i = 0; i < dup.size(); ++i) {
    if (i > 0u && dup[i - 1u] > dup[i])
      return 5;
    h = (h * 31u) ^ static_cast<uint32_t>(dup[i] + 10);
  }
  std::array<int32_t, 5> eq = {7, 7, 7, 7, 7};
  std::sort(eq.begin(), eq.end());
  for (int32_t v : eq) {
    if (v != 7)
      return 6;
    h = (h * 31u) ^ static_cast<uint32_t>(v);
  }

  /* Reverse-sorted std::sort */
  std::array<int32_t, 12> rev = {12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1};
  std::sort(rev.begin(), rev.end());
  for (size_t i = 0; i < rev.size(); ++i) {
    if (rev[i] != static_cast<int32_t>(i + 1u))
      return 7;
    h = (h * 31u) ^ static_cast<uint32_t>(rev[i]);
  }

  /* Unaligned (1-byte aligned, 5-byte size) struct std::sort */
  struct Pack5 {
    uint8_t bytes[5];
  };
  static_assert(sizeof(Pack5) == 5u);
  std::array<Pack5, 6> p5 = {{{{5, 1, 2, 3, 4}},
                              {{1, 9, 8, 7, 6}},
                              {{4, 2, 3, 4, 5}},
                              {{2, 6, 5, 4, 3}},
                              {{6, 0, 1, 2, 3}},
                              {{3, 4, 5, 6, 7}}}};
  std::sort(p5.begin(), p5.end(), [](const Pack5 &a, const Pack5 &b) {
    return a.bytes[0] < b.bytes[0];
  });
  for (size_t i = 0; i < p5.size(); ++i) {
    if (p5[i].bytes[0] != static_cast<uint8_t>(i + 1u))
      return 8;
    for (uint8_t b : p5[i].bytes)
      h = (h ^ b) * 16777619u;
  }

  /* 64-byte struct std::sort */
  struct Record64 {
    int32_t key;
    uint32_t payload[15];
  };
  static_assert(sizeof(Record64) == 64u);
  std::array<Record64, 12> recs{};
  const int32_t rec_keys[12] = {9, -3, 42, 0, 17, -11, 5, 88, 1, 23, -1, 14};
  for (size_t i = 0; i < recs.size(); ++i) {
    recs[i].key = rec_keys[i];
    for (size_t j = 0; j < 15u; ++j)
      recs[i].payload[j] = static_cast<uint32_t>(rec_keys[i] * 17 + static_cast<int32_t>(j));
  }
  std::sort(recs.begin(), recs.end(), [](const Record64 &a, const Record64 &b) {
    return a.key < b.key;
  });
  for (size_t i = 0; i < recs.size(); ++i) {
    if (i > 0u && recs[i - 1u].key > recs[i].key)
      return 9;
    for (size_t j = 0; j < 15u; ++j) {
      if (recs[i].payload[j] != static_cast<uint32_t>(recs[i].key * 17 + static_cast<int32_t>(j)))
        return 10;
    }
    h = (h * 31u) ^ static_cast<uint32_t>(recs[i].key + 100);
  }

  /* Move-only type std::sort */
  struct MoveOnly {
    int32_t key;
    uint32_t tag;
    explicit MoveOnly(int32_t k = 0, uint32_t t = 0) : key(k), tag(t) {}
    MoveOnly(const MoveOnly &) = delete;
    MoveOnly &operator=(const MoveOnly &) = delete;
    MoveOnly(MoveOnly &&o) noexcept : key(o.key), tag(o.tag) {
      o.key = -9999;
      o.tag = 0u;
    }
    MoveOnly &operator=(MoveOnly &&o) noexcept {
      if (this != &o) {
        key = o.key;
        tag = o.tag;
        o.key = -9999;
        o.tag = 0u;
      }
      return *this;
    }
  };
  std::array<MoveOnly, 6> mo = {MoveOnly(30, 300u), MoveOnly(-4, 40u),
                                MoveOnly(12, 120u), MoveOnly(0, 10u),
                                MoveOnly(7, 70u),   MoveOnly(-1, 15u)};
  std::sort(mo.begin(), mo.end(), [](const MoveOnly &a, const MoveOnly &b) {
    return a.key < b.key;
  });
  for (size_t i = 0; i < mo.size(); ++i) {
    if (i > 0u && mo[i - 1u].key > mo[i].key)
      return 11;
    h = (h * 31u) ^ static_cast<uint32_t>(mo[i].key + 100) ^ mo[i].tag;
  }

  /* std::optional */
  auto ok = checked_mul(12u, 34u);
  auto bad = checked_mul(2000u, 3u);
  h = (h * 31u) + ok.value_or(0u) + bad.value_or(77u);

  /* Heap operator new / delete + virtual dispatch */
  Widget *w = new ScaledWidget(11u, 5u);
  h = (h * 31u) ^ w->compute(20u);
  delete w;

  uint32_t *dyn = new uint32_t[4];
  for (uint32_t i = 0; i < 4u; ++i)
    dyn[i] = (i + 1u) * 17u;
  h ^= dyn[0] + dyn[1] + dyn[2] + dyn[3];
  delete[] dyn;

  /* std::snprintf + std::sqrt(float) */
  char out[32];
  int len = std::snprintf(out, sizeof(out), "CPP:%u", static_cast<unsigned>(std::sqrt(81.0f)));
  for (int i = 0; i < len; ++i)
    h = (h ^ static_cast<uint8_t>(out[i])) * 16777619u;

  /* Return 7-bit exit status so POSIX host exit code == bare-metal d2/r10 */
  return static_cast<int>((h % 120u) + 7u);
}
