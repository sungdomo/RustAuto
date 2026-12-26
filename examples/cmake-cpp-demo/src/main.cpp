#include "dsp_c.h"
#ifdef RUSTAUTO_WITH_RUST_STATICLIB
#include "rust_dsp.h"
#endif

#include <algorithm>
#include <array>
#include <cstdint>
#include <memory>
#include <optional>

static std::optional<int32_t> bounded_bias(int32_t x) {
  if (x < -100 || x > 100)
    return std::nullopt;
  return std::clamp(x, -50, 50);
}

int main() {
  std::array<int16_t, 6> samples{4, -8, 12, 7, -3, 19};
  DspState st{0, 0};
  dsp_update(&st, samples.data(), samples.size(), 1.5f);

  std::unique_ptr<int32_t> extra(new int32_t(bounded_bias(72).value_or(0)));
#ifdef RUSTAUTO_WITH_RUST_STATICLIB
  RustDspInput rust_in{st.acc, st.crc};
  uint32_t h = rust_dsp_mix(rust_in, *extra);
#else
  uint32_t h = st.crc ^ static_cast<uint32_t>(st.acc + *extra);
#endif
  return static_cast<int>((h % 120u) + 5u);
}
