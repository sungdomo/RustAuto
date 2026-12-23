#include <stdint.h>

enum class Mode : uint32_t { Add = 1, Xor = 2, Mix = 3 };

template <typename T>
constexpr T rotl_val(T x, unsigned s) {
  return (x << s) | (x >> (32u - s));
}

template <Mode M>
struct Accumulator {
  uint32_t state;
  constexpr explicit Accumulator(uint32_t s) : state(s) {}
  constexpr uint32_t step(uint32_t v) {
    if constexpr (M == Mode::Add) {
      state = state + v * 3u;
    } else if constexpr (M == Mode::Xor) {
      state = (state ^ v) * 5u;
    } else {
      state = rotl_val(state ^ v, 7u) + 0x9E3779B9u;
    }
    return state;
  }
};

extern "C" unsigned rust_main(void) {
  constexpr uint32_t kSeed = rotl_val(0x13579BDFu, 5u);
  Accumulator<Mode::Add> a(kSeed);
  Accumulator<Mode::Xor> b(kSeed ^ 0x55AA55AAu);
  Accumulator<Mode::Mix> c(kSeed + 17u);

  auto apply = [](auto &acc, uint32_t base) {
    uint32_t sum = 0;
    for (uint32_t i = 0; i < 6u; ++i) {
      sum ^= acc.step(base + i * 19u);
    }
    return sum;
  };

  return apply(a, 11u) ^ apply(b, 23u) ^ apply(c, 37u);
}
