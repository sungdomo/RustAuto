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
