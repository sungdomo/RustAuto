#include <stdint.h>

typedef uint32_t (*fn0_t)(void);
typedef uint32_t (*fn2_t)(uint32_t, uint32_t);
typedef uint32_t (*fn6_t)(uint32_t, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t);

__attribute__((noinline)) static uint32_t op_const(void) { return 0x2468ACE0u; }
__attribute__((noinline)) static uint32_t op_add(uint32_t a, uint32_t b) { return a + b; }
__attribute__((noinline)) static uint32_t op_xor(uint32_t a, uint32_t b) { return (a ^ b) * 3u; }
__attribute__((noinline)) static uint32_t op_mix(uint32_t a, uint32_t b) { return (a << 5) ^ (b >> 3); }
__attribute__((noinline)) static uint32_t op_mul(uint32_t a, uint32_t b) { return a * (b | 1u); }

__attribute__((noinline)) static uint32_t op6_a(
    uint32_t a, uint32_t b, uint32_t c, uint32_t d, uint32_t e, uint32_t f) {
  return (a + b) ^ (c * (d | 1u)) ^ (e + (f << 2));
}
__attribute__((noinline)) static uint32_t op6_b(
    uint32_t a, uint32_t b, uint32_t c, uint32_t d, uint32_t e, uint32_t f) {
  return (a ^ c ^ e) + (b * 7u) + (d * 13u) + f;
}

__attribute__((noinline)) static uint32_t apply_chain(fn2_t cb, uint32_t x, uint32_t n) {
  for (uint32_t i = 0; i < n; ++i) x = cb(x, i * 19u + 7u);
  return x;
}

struct VTable {
  fn0_t f0;
  fn2_t f2;
  fn6_t f6;
};

static const struct VTable vtbl[2] = {
  { op_const, op_add, op6_a },
  { op_const, op_xor, op6_b },
};

unsigned rust_main(void) {
  static fn2_t const ops[4] = { op_add, op_xor, op_mix, op_mul };
  volatile unsigned idx = 0;
  uint32_t acc = vtbl[idx].f0();
  for (unsigned i = 0; i < 8u; ++i) {
    acc = ops[i & 3u](acc, i * 31u + 5u);
    acc ^= apply_chain(vtbl[i & 1u].f2, acc + i, 3u);
    acc += vtbl[i & 1u].f6(acc, i, acc ^ 5u, i + 7u, acc >> 3, i * 11u);
  }
  return acc;
}
