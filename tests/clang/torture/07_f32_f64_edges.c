#include <stdint.h>
__attribute__((noinline)) float f32_calc(float a, float b) { return a * b + 1.25f; }
__attribute__((noinline)) double f64_calc(double a, double b) { return a * b - 0.5; }
unsigned rust_main(void) {
  volatile float fa = 2.5f, fb = 3.0f;
  volatile double da = 4.5, db = 2.0;
  float fr = f32_calc(fa, fb);   // 8.75
  double dr = f64_calc(da, db);  // 8.5
  return ((uint32_t)(fr * 4.0f) << 8) | (uint32_t)(dr * 4.0); // (35<<8)|34 = 8994
}
