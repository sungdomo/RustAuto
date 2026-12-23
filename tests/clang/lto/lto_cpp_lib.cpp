#include <array>
#include <cstdint>

struct LtoOp {
  virtual ~LtoOp() = default;
  virtual uint32_t apply(uint32_t x) const = 0;
};

struct MulAddOp final : public LtoOp {
  uint32_t m_;
  uint32_t b_;
  MulAddOp(uint32_t m, uint32_t b) : m_(m), b_(b) {}
  uint32_t apply(uint32_t x) const override { return x * m_ + b_; }
};

LtoOp *make_default_op(uint32_t m, uint32_t b) { return new MulAddOp(m, b); }

uint32_t run_op_table(const LtoOp &op, const std::array<uint32_t, 5> &vals) {
  uint32_t acc = 2166136261u;
  for (uint32_t v : vals)
    acc = (acc ^ op.apply(v)) * 16777619u;
  return acc;
}
