#include <stdint.h>

__attribute__((noinline)) static int32_t sdiv32(int32_t a, int32_t b) { return a / b; }
__attribute__((noinline)) static int32_t srem32(int32_t a, int32_t b) { return a % b; }
__attribute__((noinline)) static uint32_t udiv32(uint32_t a, uint32_t b) { return a / b; }
__attribute__((noinline)) static uint32_t urem32(uint32_t a, uint32_t b) { return a % b; }

unsigned rust_main(void) {
  static const int32_t nums[] = {
    -2147483647, -1000003, -256, -17, -1, 0, 1, 17, 255, 65537, 1000003, 2147483647
  };
  static const int32_t dens[] = {
    -128, -13, -7, -2, -1, 1, 2, 3, 4, 7, 16, 127
  };
  uint32_t acc = 0x811C9DC5u;
  for (unsigned i = 0; i < sizeof(nums) / sizeof(nums[0]); ++i) {
    for (unsigned j = 0; j < sizeof(dens) / sizeof(dens[0]); ++j) {
      int32_t q = sdiv32(nums[i], dens[j]);
      int32_t r = srem32(nums[i], dens[j]);
      acc = (acc ^ (uint32_t)q) * 16777619u;
      acc = (acc ^ (uint32_t)r) * 16777619u;
      uint32_t ua = (uint32_t)nums[i];
      uint32_t ub = (uint32_t)dens[j];
      if (ub == 0u) ub = 1u;
      acc = (acc ^ udiv32(ua, ub)) * 16777619u;
      acc = (acc ^ urem32(ua, ub)) * 16777619u;
    }
  }
  acc ^= (uint32_t)sdiv32(-1024, 8) + (uint32_t)srem32(-1023, 16);
  return acc;
}
