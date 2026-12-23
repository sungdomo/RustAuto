#include <stddef.h>
#include <stdint.h>

inline void *operator new(size_t, void *p) noexcept { return p; }

struct Base {
  uint32_t bias;
  explicit Base(uint32_t b) : bias(b) {}
  virtual uint32_t eval(uint32_t x) const { return x + bias; }
  virtual uint32_t tag() const { return 1u; }
};

struct DerivedA : Base {
  uint32_t mul;
  DerivedA(uint32_t b, uint32_t m) : Base(b), mul(m) {}
  uint32_t eval(uint32_t x) const override { return (x * mul) + bias; }
  uint32_t tag() const override { return 2u; }
};

struct DerivedB : DerivedA {
  uint32_t mask;
  DerivedB(uint32_t b, uint32_t m, uint32_t k) : DerivedA(b, m), mask(k) {}
  uint32_t eval(uint32_t x) const override {
    return (DerivedA::eval(x) ^ mask) + (x >> 2);
  }
  uint32_t tag() const override { return 3u; }
};

__attribute__((noinline)) static uint32_t dispatch(const Base *obj, uint32_t x) {
  return obj->eval(x) ^ (obj->tag() * 0x1111u);
}

extern "C" unsigned rust_main(void) {
  alignas(Base) unsigned char s0[sizeof(Base)];
  alignas(DerivedA) unsigned char s1[sizeof(DerivedA)];
  alignas(DerivedB) unsigned char s2[sizeof(DerivedB)];

  Base *objs[3] = {
    new (s0) Base(7u),
    new (s1) DerivedA(13u, 5u),
    new (s2) DerivedB(19u, 3u, 0xA5A5u),
  };

  uint32_t acc = 0;
  for (unsigned i = 0; i < 3u; ++i) {
    acc = acc * 31u + dispatch(objs[i], 100u + i * 29u);
  }
  return acc;
}
