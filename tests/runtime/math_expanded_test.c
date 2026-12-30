#include <assert.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

extern float ra_fmaf(float x, float y, float z);
extern double ra_fma(double x, double y, double z);
extern double ra_asin(double x);
extern float ra_asinf(float x);
extern double ra_acos(double x);
extern float ra_acosf(float x);
extern double ra_sinh(double x);
extern float ra_sinhf(float x);
extern double ra_cosh(double x);
extern float ra_coshf(float x);
extern double ra_tanh(double x);
extern float ra_tanhf(float x);
extern double ra_log10(double x);
extern float ra_log10f(float x);
extern double ra_log2(double x);
extern float ra_log2f(float x);
extern double ra_exp2(double x);
extern float ra_exp2f(float x);
extern double ra_hypot(double x, double y);
extern float ra_hypotf(float x, float y);
extern double ra_modf(double x, double *iptr);
extern float ra_modff(float x, float *iptr);
extern double ra_round(double x);
extern float ra_roundf(float x);

static uint32_t f32_bits(float x) {
  uint32_t u;
  memcpy(&u, &x, sizeof(u));
  return u;
}

static uint64_t f64_bits(double x) {
  uint64_t u;
  memcpy(&u, &x, sizeof(u));
  return u;
}

static void check_fmaf_exact(float x, float y, float z) {
  float got = ra_fmaf(x, y, z);
  float ref = fmaf(x, y, z);
  if (isnan(ref)) {
    assert(isnan(got));
    return;
  }
  if (f32_bits(got) != f32_bits(ref)) {
    fprintf(stderr, "fmaf(%a, %a, %a): got=%a (0x%08x) ref=%a (0x%08x)\n",
            (double)x, (double)y, (double)z, (double)got, f32_bits(got),
            (double)ref, f32_bits(ref));
    assert(f32_bits(got) == f32_bits(ref));
  }
}

static void check_fma_exact(double x, double y, double z) {
  double got = ra_fma(x, y, z);
  double ref = fma(x, y, z);
  if (isnan(ref)) {
    assert(isnan(got));
    return;
  }
  if (f64_bits(got) != f64_bits(ref)) {
    fprintf(stderr, "fma(%a, %a, %a): got=%a (0x%016llx) ref=%a (0x%016llx)\n",
            x, y, z, got, (unsigned long long)f64_bits(got),
            ref, (unsigned long long)f64_bits(ref));
    assert(f64_bits(got) == f64_bits(ref));
  }
}

static void check_close_d(const char *name, double got, double ref, double tol) {
  if (isnan(ref)) {
    assert(isnan(got));
    return;
  }
  if (isinf(ref)) {
    assert(isinf(got) && (signbit(got) == signbit(ref)));
    return;
  }
  double scale = fabs(ref) > 1.0 ? fabs(ref) : 1.0;
  if (fabs(got - ref) > tol * scale) {
    fprintf(stderr, "%s: got=%.17g ref=%.17g diff=%.3e\n", name, got, ref, fabs(got - ref));
    assert(fabs(got - ref) <= tol * scale);
  }
}

static void check_close_f(const char *name, float got, float ref, float tol) {
  if (isnan(ref)) {
    assert(isnan(got));
    return;
  }
  if (isinf(ref)) {
    assert(isinf(got) && (signbit(got) == signbit(ref)));
    return;
  }
  float scale = fabsf(ref) > 1.0f ? fabsf(ref) : 1.0f;
  if (fabsf(got - ref) > tol * scale) {
    fprintf(stderr, "%s: got=%.9g ref=%.9g diff=%.3e\n", name, (double)got, (double)ref, (double)fabsf(got - ref));
    assert(fabsf(got - ref) <= tol * scale);
  }
}

int main(void) {
  /* 1. Single-rounding fmaf edge cases (cancellation, subnormals, overflow, signed zeros). */
  check_fmaf_exact(0x1.000002p0f, 0x1.000002p0f, -1.0f);
  check_fmaf_exact(1.0f + 0x1.0p-23f, 1.0f - 0x1.0p-23f, -1.0f);
  check_fmaf_exact(0x1.0p100f, 0x1.0p100f, -0x1.0p127f);
  check_fmaf_exact(0x1.0p127f, 2.0f, -0x1.0p127f);
  check_fmaf_exact(0x1.0p-70f, 0x1.0p-70f, 0x1.0p-149f);
  check_fmaf_exact(0x1.0p-126f, 0.5f, 0x1.0p-127f);
  check_fmaf_exact(0x1.0p-149f, 0x1.0p-149f, 0x1.0p-149f);
  check_fmaf_exact(0x1.fffffep0f, 0x1.fffffep0f, -0x1.fffffcp1f);
  check_fmaf_exact(3.0f, 4.0f, -12.0f);
  check_fmaf_exact(-0.0f, 1.0f, -0.0f);
  check_fmaf_exact(-0.0f, 1.0f, 0.0f);
  check_fmaf_exact(0.0f, 1.0f, -0.0f);
  check_fmaf_exact(INFINITY, 0.0f, 1.0f);
  check_fmaf_exact(INFINITY, 2.0f, -INFINITY);
  check_fmaf_exact(INFINITY, 2.0f, INFINITY);
  check_fmaf_exact(1.0f, 2.0f, NAN);

  /* 2. Single-rounding fma edge cases (double). */
  check_fma_exact(1.0 + 0x1.0p-52, 1.0 + 0x1.0p-52, -1.0);
  check_fma_exact(1.0 + 0x1.0p-52, 1.0 - 0x1.0p-52, -1.0);
  check_fma_exact(0x1.0p1023, 2.0, -0x1.0p1023);
  check_fma_exact(0x1.0p-600, 0x1.0p-600, 0x1.0p-1074);
  check_fma_exact(0x1.0p-1022, 0.5, 0x1.0p-1023);
  check_fma_exact(0x1.0p-1074, 0.5, 0x1.0p-1074);
  check_fma_exact(0x1.fffffffffffffp0, 0x1.fffffffffffffp0, -0x1.ffffffffffffep1);
  check_fma_exact(1.0, 0x1.0p-100, 1.0);
  check_fma_exact(1.0, -0x1.0p-100, 1.0);
  check_fma_exact(3.0, 4.0, -12.0);
  check_fma_exact(-0.0, 1.0, -0.0);
  check_fma_exact(-0.0, 1.0, 0.0);
  check_fma_exact(0.0, 1.0, -0.0);
  check_fma_exact((double)INFINITY, 0.0, 1.0);
  check_fma_exact((double)INFINITY, 2.0, -(double)INFINITY);
  check_fma_exact((double)INFINITY, 2.0, (double)INFINITY);
  check_fma_exact(1.0, 2.0, (double)NAN);

  /* 3. Differential tests for all 10 added math functions (double + float). */
  const double unit_vals[] = {-1.0, -0.95, -0.75, -0.5, -0.25, -1e-7, 0.0, 1e-7, 0.25, 0.5, 0.75, 0.95, 1.0};
  for (size_t i = 0; i < sizeof(unit_vals) / sizeof(unit_vals[0]); ++i) {
    double x = unit_vals[i];
    float xf = (float)x;
    check_close_d("asin", ra_asin(x), asin(x), 1e-13);
    check_close_f("asinf", ra_asinf(xf), asinf(xf), 1e-5f);
    check_close_d("acos", ra_acos(x), acos(x), 1e-13);
    check_close_f("acosf", ra_acosf(xf), acosf(xf), 1e-5f);
  }
  assert(isnan(ra_asin(1.1)) && isnan(ra_acos(-1.1)));
  assert(isnan(ra_asinf(1.1f)) && isnan(ra_acosf(-1.1f)));

  const double hyp_vals[] = {-25.0, -5.0, -1.0, -0.3, -1e-5, 0.0, 1e-5, 0.3, 1.0, 5.0, 25.0};
  for (size_t i = 0; i < sizeof(hyp_vals) / sizeof(hyp_vals[0]); ++i) {
    double x = hyp_vals[i];
    float xf = (float)x;
    check_close_d("sinh", ra_sinh(x), sinh(x), 1e-12);
    check_close_f("sinhf", ra_sinhf(xf), sinhf(xf), 1e-5f);
    check_close_d("cosh", ra_cosh(x), cosh(x), 1e-12);
    check_close_f("coshf", ra_coshf(xf), coshf(xf), 1e-5f);
    check_close_d("tanh", ra_tanh(x), tanh(x), 1e-12);
    check_close_f("tanhf", ra_tanhf(xf), tanhf(xf), 1e-5f);
  }
  check_close_d("sinh(710)", ra_sinh(710.0), sinh(710.0), 1e-11);
  check_close_d("cosh(710)", ra_cosh(710.0), cosh(710.0), 1e-11);

  const double pos_vals[] = {1e-20, 0.01, 0.5, 1.0, 2.0, 8.0, 10.0, 100.0, 1000.0, 12345.678};
  for (size_t i = 0; i < sizeof(pos_vals) / sizeof(pos_vals[0]); ++i) {
    double x = pos_vals[i];
    float xf = (float)x;
    check_close_d("log2", ra_log2(x), log2(x), 1e-12);
    check_close_f("log2f", ra_log2f(xf), log2f(xf), 1e-5f);
    check_close_d("log10", ra_log10(x), log10(x), 1e-12);
    check_close_f("log10f", ra_log10f(xf), log10f(xf), 1e-5f);
  }
  assert(ra_log2(16.0) == 4.0 && ra_log2f(32.0f) == 5.0f);

  const double exp_vals[] = {-20.0, -3.5, -1.0, 0.0, 0.5, 1.0, 3.25, 10.0, 50.0};
  for (size_t i = 0; i < sizeof(exp_vals) / sizeof(exp_vals[0]); ++i) {
    double x = exp_vals[i];
    float xf = (float)x;
    check_close_d("exp2", ra_exp2(x), exp2(x), 1e-12);
    check_close_f("exp2f", ra_exp2f(xf), exp2f(xf), 1e-5f);
  }
  assert(ra_exp2(10.0) == 1024.0 && ra_exp2f(8.0f) == 256.0f);

  /* hypot / hypotf including extreme scaling and Inf+NaN */
  check_close_d("hypot(3,4)", ra_hypot(3.0, 4.0), 5.0, 1e-14);
  check_close_f("hypotf(3,4)", ra_hypotf(3.0f, 4.0f), 5.0f, 1e-6f);
  check_close_d("hypot_huge", ra_hypot(3e300, 4e300), hypot(3e300, 4e300), 1e-13);
  check_close_d("hypot_tiny", ra_hypot(3e-300, 4e-300), hypot(3e-300, 4e-300), 1e-13);
  check_close_f("hypotf_huge", ra_hypotf(3e35f, 4e35f), hypotf(3e35f, 4e35f), 1e-5f);
  assert(isinf(ra_hypot((double)INFINITY, (double)NAN)));
  assert(isinf(ra_hypotf(NAN, -INFINITY)));

  /* modf / modff */
  double ip = 0.0;
  double fp = ra_modf(-3.75, &ip);
  assert(ip == -3.0 && fp == -0.75);
  fp = ra_modf(4.0, &ip);
  assert(ip == 4.0 && fp == 0.0 && !signbit(fp));
  fp = ra_modf(-4.0, &ip);
  assert(ip == -4.0 && fp == 0.0 && signbit(fp));
  float ipf = 0.0f;
  float fpf = ra_modff(-2.25f, &ipf);
  assert(ipf == -2.0f && fpf == -0.25f);

  /* round / roundf IEEE-754 edge cases (0.5-eps, -0.0, large exact odd ints) */
  assert(f32_bits(ra_roundf(0.49999997f)) == f32_bits(0.0f));
  assert(f32_bits(ra_roundf(-0.49999997f)) == f32_bits(-0.0f));
  assert(f32_bits(ra_roundf(-0.0f)) == f32_bits(-0.0f));
  assert(ra_roundf(8388609.0f) == 8388609.0f);
  assert(ra_roundf(0.5f) == 1.0f && ra_roundf(-0.5f) == -1.0f);
  assert(f64_bits(ra_round(0.49999999999999994)) == f64_bits(0.0));
  assert(f64_bits(ra_round(-0.49999999999999994)) == f64_bits(-0.0));
  assert(f64_bits(ra_round(-0.0)) == f64_bits(-0.0));
  assert(ra_round(4503599627370497.0) == 4503599627370497.0);
  assert(ra_round(0.5) == 1.0 && ra_round(-0.5) == -1.0);

  printf("math_expanded_test: PASS\n");
  return 0;
}
