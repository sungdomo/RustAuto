#include <array>
#include <cstdint>
#include <memory>

struct LtoOp {
  virtual ~LtoOp() = default;
  virtual uint32_t apply(uint32_t x) const = 0;
};

extern LtoOp *make_default_op(uint32_t m, uint32_t b);
extern uint32_t run_op_table(const LtoOp &op, const std::array<uint32_t, 5> &vals);

template <typename T> static T fold_xor(T a, T b, T c) { return (a ^ b) + c; }

int main() {
  std::unique_ptr<LtoOp> op(make_default_op(5u, 17u));
  std::array<uint32_t, 5> vals{3u, 8u, 13u, 21u, 34u};
  uint32_t h = run_op_table(*op, vals);
  uint32_t f = fold_xor<uint32_t>(h, 0x1234u, 99u);
  return static_cast<int>((f % 120u) + 5u);
}
