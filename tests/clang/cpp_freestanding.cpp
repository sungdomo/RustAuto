#include <stdint.h>

enum class Mode : uint32_t {
  Add = 1,
  Xor = 2,
};

template <typename T>
constexpr T clamp_val(T v, T lo, T hi) {
  return (v < lo) ? lo : ((v > hi) ? hi : v);
}

class Accumulator {
  uint32_t &target_;
  uint32_t local_;

public:
  explicit Accumulator(uint32_t &target, uint32_t init)
      : target_(target), local_(init) {}
  void step(Mode m, uint32_t x) {
    if (m == Mode::Add)
      local_ += x;
    else
      local_ ^= x;
  }
  ~Accumulator() { target_ = local_; }
};

extern "C" uint32_t cpp_entry(uint32_t seed) {
  uint32_t out = 0;
  {
    Accumulator acc(out, clamp_val<uint32_t>(seed, 10u, 100u));
    acc.step(Mode::Add, 15u);
    acc.step(Mode::Xor, 0x0Fu);
    acc.step(Mode::Add, 7u);
  }
  return out;
}
