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
extern double ra_cbrt(double x);
extern float ra_cbrtf(float x);
extern double ra_expm1(double x);
extern float ra_expm1f(float x);
extern double ra_log1p(double x);
extern float ra_log1pf(float x);
extern double ra_asinh(double x);
extern float ra_asinhf(float x);
extern double ra_acosh(double x);
extern float ra_acoshf(float x);
extern double ra_atanh(double x);
extern float ra_atanhf(float x);
extern double ra_rint(double x);
extern float ra_rintf(float x);
extern long ra_lrint(double x);
extern long ra_lrintf(float x);
extern long ra_lround(double x);
extern long ra_lroundf(float x);
extern double ra_remainder(double x, double y);
extern float ra_remainderf(float x, float y);
extern double ra_scalbn(double x, int n);
extern float ra_scalbnf(float x, int n);
extern double ra_nextafter(double x, double y);
extern float ra_nextafterf(float x, float y);
extern double ra_erf(double x);
extern float ra_erff(float x);
extern double ra_erfc(double x);
extern float ra_erfcf(float x);
extern int ra_fesetround(int round);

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

  /* 4. Differential & edge-case tests for 14 C99 libm functions (double + float). */
  const double cbrt_vals[] = {-1e300, -1000.0, -27.0, -2.0, -1.0, -0.125, -1e-100, -0x1.0p-1074,
                              -0.0, 0.0, 0x1.0p-1074, 1e-100, 0.125, 1.0, 2.0, 27.0, 1000.0, 1e300};
  for (size_t i = 0; i < sizeof(cbrt_vals) / sizeof(cbrt_vals[0]); ++i) {
    double x = cbrt_vals[i];
    check_close_d("cbrt", ra_cbrt(x), cbrt(x), 1e-14);
  }
  assert(f64_bits(ra_cbrt(-0.0)) == f64_bits(-0.0));
  assert(isinf(ra_cbrt((double)INFINITY)) && !signbit(ra_cbrt((double)INFINITY)));
  assert(isinf(ra_cbrt(-(double)INFINITY)) && signbit(ra_cbrt(-(double)INFINITY)));
  assert(isnan(ra_cbrt((double)NAN)));

  const float cbrtf_vals[] = {-1e35f, -27.0f, -2.0f, -0x1.0p-149f, -0.0f, 0.0f, 0x1.0p-149f, 2.0f, 27.0f, 1e35f};
  for (size_t i = 0; i < sizeof(cbrtf_vals) / sizeof(cbrtf_vals[0]); ++i) {
    float x = cbrtf_vals[i];
    check_close_f("cbrtf", ra_cbrtf(x), cbrtf(x), 1e-6f);
  }
  assert(f32_bits(ra_cbrtf(-0.0f)) == f32_bits(-0.0f));
  assert(isnan(ra_cbrtf(NAN)) && isinf(ra_cbrtf(INFINITY)));

  /* expm1 / expm1f */
  const double expm1_vals[] = {-100.0, -5.0, -0.5, -1e-7, -1e-15, -0x1.0p-1074, -0.0, 0.0,
                               0x1.0p-1074, 1e-15, 1e-7, 0.25, 0.5, 1.0, 10.0, 700.0};
  for (size_t i = 0; i < sizeof(expm1_vals) / sizeof(expm1_vals[0]); ++i) {
    double x = expm1_vals[i];
    check_close_d("expm1", ra_expm1(x), expm1(x), 1e-13);
    if (fabs(x) < 80.0 && (x == 0.0 || fabs(x) > 1e-35))
      check_close_f("expm1f", ra_expm1f((float)x), expm1f((float)x), 1e-5f);
  }
  assert(f64_bits(ra_expm1(-0.0)) == f64_bits(-0.0));
  assert(f32_bits(ra_expm1f(-0.0f)) == f32_bits(-0.0f));
  assert(ra_expm1(-(double)INFINITY) == -1.0 && isinf(ra_expm1((double)INFINITY)));
  assert(ra_expm1f(-INFINITY) == -1.0f && isinf(ra_expm1f(INFINITY)));
  assert(isnan(ra_expm1((double)NAN)) && isnan(ra_expm1f(NAN)));

  /* log1p / log1pf */
  const double log1p_vals[] = {-0.99, -0.5, -0.25, -1e-7, -1e-15, -0x1.0p-1074, -0.0, 0.0,
                               0x1.0p-1074, 1e-15, 1e-7, 0.25, 0.5, 1.0, 100.0, 1e20};
  for (size_t i = 0; i < sizeof(log1p_vals) / sizeof(log1p_vals[0]); ++i) {
    double x = log1p_vals[i];
    check_close_d("log1p", ra_log1p(x), log1p(x), 1e-13);
    if (fabs(x) < 1e25 && (x == 0.0 || fabs(x) > 1e-35))
      check_close_f("log1pf", ra_log1pf((float)x), log1pf((float)x), 1e-5f);
  }
  assert(f64_bits(ra_log1p(-0.0)) == f64_bits(-0.0));
  assert(f32_bits(ra_log1pf(-0.0f)) == f32_bits(-0.0f));
  assert(isinf(ra_log1p(-1.0)) && signbit(ra_log1p(-1.0)));
  assert(isinf(ra_log1pf(-1.0f)) && signbit(ra_log1pf(-1.0f)));
  assert(isnan(ra_log1p(-1.5)) && isnan(ra_log1pf(-1.5f)));
  assert(isinf(ra_log1p((double)INFINITY)) && isinf(ra_log1pf(INFINITY)));

  /* asinh / asinhf, acosh / acoshf, atanh / atanhf */
  const double asinh_vals[] = {-1e200, -100.0, -2.0, -0.5, -1e-8, -0x1.0p-1074, -0.0, 0.0,
                               0x1.0p-1074, 1e-8, 0.5, 2.0, 100.0, 1e200};
  for (size_t i = 0; i < sizeof(asinh_vals) / sizeof(asinh_vals[0]); ++i) {
    double x = asinh_vals[i];
    check_close_d("asinh", ra_asinh(x), asinh(x), 1e-13);
    if (fabs(x) < 1e35 && (x == 0.0 || fabs(x) > 1e-35))
      check_close_f("asinhf", ra_asinhf((float)x), asinhf((float)x), 1e-5f);
  }
  assert(f64_bits(ra_asinh(-0.0)) == f64_bits(-0.0));
  assert(isinf(ra_asinh(-(double)INFINITY)) && signbit(ra_asinh(-(double)INFINITY)));
  assert(isnan(ra_asinh((double)NAN)) && isnan(ra_asinhf(NAN)));

  const double acosh_vals[] = {1.0, 1.0 + 1e-10, 1.5, 2.0, 10.0, 1e10, 1e200};
  for (size_t i = 0; i < sizeof(acosh_vals) / sizeof(acosh_vals[0]); ++i) {
    double x = acosh_vals[i];
    check_close_d("acosh", ra_acosh(x), acosh(x), 1e-12);
    if (x < 1e35)
      check_close_f("acoshf", ra_acoshf((float)x), acoshf((float)x), 1e-5f);
  }
  assert(isnan(ra_acosh(0.5)) && isnan(ra_acoshf(0.5f)));
  assert(isinf(ra_acosh((double)INFINITY)) && isinf(ra_acoshf(INFINITY)));

  const double atanh_vals[] = {-0.999, -0.5, -0.1, -1e-9, -0.0, 0.0, 1e-9, 0.1, 0.5, 0.999};
  for (size_t i = 0; i < sizeof(atanh_vals) / sizeof(atanh_vals[0]); ++i) {
    double x = atanh_vals[i];
    check_close_d("atanh", ra_atanh(x), atanh(x), 1e-12);
    check_close_f("atanhf", ra_atanhf((float)x), atanhf((float)x), 1e-5f);
  }
  assert(f64_bits(ra_atanh(-0.0)) == f64_bits(-0.0));
  assert(isinf(ra_atanh(1.0)) && !signbit(ra_atanh(1.0)));
  assert(isinf(ra_atanh(-1.0)) && signbit(ra_atanh(-1.0)));
  assert(isnan(ra_atanh(1.5)) && isnan(ra_atanhf(-1.5f)));

  /* rint / rintf / lrint / lrintf across all <fenv.h> rounding modes (0=NE,1=DN,2=UP,3=TZ) */
  assert(ra_fesetround(0) == 0);
  assert(ra_rint(0.5) == 0.0 && ra_rint(1.5) == 2.0 && ra_rint(2.5) == 2.0);
  assert(f64_bits(ra_rint(-0.5)) == f64_bits(-0.0));
  assert(ra_rint(-1.5) == -2.0 && ra_rint(-2.5) == -2.0);
  assert(ra_rintf(0.5f) == 0.0f && ra_rintf(1.5f) == 2.0f && ra_rintf(2.5f) == 2.0f);
  assert(ra_lrint(2.5) == 2L && ra_lrint(3.5) == 4L && ra_lrintf(-2.5f) == -2L);

  assert(ra_fesetround(1) == 0); /* FE_DOWNWARD */
  assert(ra_rint(1.2) == 1.0 && ra_rint(-1.2) == -2.0);
  assert(ra_rintf(1.2f) == 1.0f && ra_rintf(-1.2f) == -2.0f);
  assert(ra_lrint(-1.2) == -2L && ra_lrintf(-1.2f) == -2L);

  assert(ra_fesetround(2) == 0); /* FE_UPWARD */
  assert(ra_rint(1.2) == 2.0 && ra_rint(-1.2) == -1.0);
  assert(ra_rintf(1.2f) == 2.0f && ra_rintf(-1.2f) == -1.0f);
  assert(ra_lrint(1.2) == 2L && ra_lrintf(1.2f) == 2L);

  assert(ra_fesetround(3) == 0); /* FE_TOWARDZERO */
  assert(ra_rint(1.8) == 1.0 && ra_rint(-1.8) == -1.0);
  assert(ra_rintf(1.8f) == 1.0f && ra_rintf(-1.8f) == -1.0f);
  assert(ra_lrint(1.8) == 1L && ra_lrintf(-1.8f) == -1L);
  assert(ra_fesetround(0) == 0);

  /* lround / lroundf (ties away from zero) */
  assert(ra_lround(0.5) == 1L && ra_lround(-0.5) == -1L);
  assert(ra_lround(2.5) == 3L && ra_lround(-2.5) == -3L);
  assert(ra_lroundf(0.5f) == 1L && ra_lroundf(-0.5f) == -1L);
  assert(ra_lroundf(2.5f) == 3L && ra_lroundf(-2.5f) == -3L);

  /* remainder / remainderf */
  const double rem_pairs[][2] = {
      {5.1, 3.0}, {-5.1, 3.0}, {5.1, -3.0}, {1.0, 2.0}, {3.0, 2.0},
      {-1.0, 2.0}, {-3.0, 2.0}, {2.0, 2.0}, {-2.0, 2.0}, {1e20, 3.0},
      {0x1.0p-1070, 0x1.0p-1072}, {0x1.fffffffffffffp1023, 0x1.0p1023},
      {0x1.fffffffffffffp1023, 0x1.0p-1074},
      {-0x1.fffffffffffffp1023, 0x1.0p-1074},
      {0x1.fffffffffffffp1023, 0x1.8p-1073},
      {-0x1.fffffffffffffp1023, 0x1.8p-1073},
      {0x1.5555555555555p1023, 0x1.3p-1070},
      {1e308, 1e-308}, {-1e308, 1e-308},
      {0x1.0000000000001p-1022, 0x1.0p-1022}};
  for (size_t i = 0; i < sizeof(rem_pairs) / sizeof(rem_pairs[0]); ++i) {
    double x = rem_pairs[i][0], y = rem_pairs[i][1];
    assert(f64_bits(ra_remainder(x, y)) == f64_bits(remainder(x, y)));
  }
  assert(isnan(ra_remainder(1.0, 0.0)) && isnan(ra_remainder((double)INFINITY, 2.0)));
  assert(ra_remainder(3.5, (double)INFINITY) == 3.5);
  const float remf_pairs[][2] = {
      {3.0f, 2.0f}, {1.0f, 2.0f}, {-2.0f, 2.0f}, {5.1f, 3.0f}, {-5.1f, 3.0f},
      {1e20f, 3.0f}, {1e38f, 1e-38f}, {-1e38f, 1e-38f},
      {0x1.0p-145f, 0x1.0p-147f},
      {0x1.fffffep127f, 0x1.0p-149f},
      {-0x1.fffffep127f, 0x1.0p-149f},
      {0x1.fffffcp127f, 0x1.8p-148f},
      {-0x1.fffffcp127f, 0x1.8p-148f},
      {0x1.555554p127f, 0x1.4p-146f},
      {0x1.000002p-126f, 0x1.0p-126f}};
  for (size_t i = 0; i < sizeof(remf_pairs) / sizeof(remf_pairs[0]); ++i) {
    float x = remf_pairs[i][0], y = remf_pairs[i][1];
    assert(f32_bits(ra_remainderf(x, y)) == f32_bits(remainderf(x, y)));
  }
  assert(isnan(ra_remainderf(1.0f, 0.0f)) && isnan(ra_remainderf(INFINITY, 2.0f)));
  assert(ra_remainderf(3.5f, INFINITY) == 3.5f);

  /* scalbn / scalbnf */
  assert(ra_scalbn(1.5, 4) == 24.0 && ra_scalbn(1.5, -2) == 0.375);
  assert(ra_scalbn(1.0, 50000) == (double)INFINITY && ra_scalbn(1.0, -50000) == 0.0);
  assert(f64_bits(ra_scalbn(-0.0, 10)) == f64_bits(-0.0));
  assert(ra_scalbnf(1.5f, 4) == 24.0f && ra_scalbnf(1.5f, -2) == 0.375f);
  assert(ra_scalbnf(1.0f, 50000) == INFINITY && ra_scalbnf(1.0f, -50000) == 0.0f);

  /* nextafter / nextafterf */
  assert(f64_bits(ra_nextafter(0.0, 1.0)) == f64_bits(nextafter(0.0, 1.0)));
  assert(f64_bits(ra_nextafter(0.0, -1.0)) == f64_bits(nextafter(0.0, -1.0)));
  assert(f64_bits(ra_nextafter(0.0, -0.0)) == f64_bits(-0.0));
  assert(f64_bits(ra_nextafter(-0.0, 0.0)) == f64_bits(0.0));
  assert(f64_bits(ra_nextafter(1.0, 2.0)) == f64_bits(nextafter(1.0, 2.0)));
  assert(f64_bits(ra_nextafter(1.0, 0.0)) == f64_bits(nextafter(1.0, 0.0)));
  assert(f64_bits(ra_nextafter(0x1.0p-1074, 0.0)) == f64_bits(0.0));
  assert(f64_bits(ra_nextafter(-0x1.0p-1074, 0.0)) == f64_bits(-0.0));
  assert(isinf(ra_nextafter(0x1.fffffffffffffp1023, (double)INFINITY)));
  assert(f64_bits(ra_nextafter((double)INFINITY, 0.0)) == f64_bits(nextafter((double)INFINITY, 0.0)));
  assert(isnan(ra_nextafter((double)NAN, 1.0)) && isnan(ra_nextafter(1.0, (double)NAN)));
  assert(f32_bits(ra_nextafterf(0.0f, 1.0f)) == f32_bits(nextafterf(0.0f, 1.0f)));
  assert(f32_bits(ra_nextafterf(0.0f, -0.0f)) == f32_bits(-0.0f));
  assert(f32_bits(ra_nextafterf(1.0f, 2.0f)) == f32_bits(nextafterf(1.0f, 2.0f)));
  assert(f32_bits(ra_nextafterf(0x1.0p-149f, 0.0f)) == f32_bits(0.0f));

  /* erf / erff / erfc / erfcf */
  const double erf_vals[] = {
      -30.0, -28.0, -10.0, -6.001, -6.0, -5.999, -5.0, -4.001, -4.0, -3.999,
      -2.858, -2.857142857142857, -2.857, -2.5, -2.00001, -2.0, -1.99999,
      -1.5, -1.25001, -1.25, -1.24999, -1.0, -0.84376, -0.84375, -0.84374,
      -0.5, -0.250001, -0.25, -0.249999, -0.1, -1e-7, -0x1.0p-28, -0x1.0p-56,
      -1e-300, -0x1.0p-1074, -0.0,
      0.0, 0x1.0p-1074, 1e-300, 0x1.0p-56, 0x1.0p-28, 1e-7, 0.1,
      0.249999, 0.25, 0.250001, 0.5, 0.84374, 0.84375, 0.84376,
      1.0, 1.24999, 1.25, 1.25001, 1.5, 1.99999, 2.0, 2.00001,
      2.857, 2.857142857142857, 2.858, 3.0, 3.999, 4.0, 4.001,
      5.0, 5.999, 6.0, 6.001, 7.9943175, 7.995, 9.19, 9.5, 9.9, 10.0, 10.05, 10.1, 10.5,
      20.0, 26.0, 26.5, 27.0, 27.5, 28.0, 30.0};
  for (size_t i = 0; i < sizeof(erf_vals) / sizeof(erf_vals[0]); ++i) {
    double x = erf_vals[i];
    check_close_d("erf", ra_erf(x), erf(x), 1e-12);
    check_close_d("erfc", ra_erfc(x), erfc(x), 1e-11);
    check_close_f("erff", ra_erff((float)x), erff((float)x), 1e-5f);
    check_close_f("erfcf", ra_erfcf((float)x), erfcf((float)x), 1e-5f);
  }
  const double erf_edges[] = {0.25, 0.84375, 1.25, 2.0, 2.857142857142857, 4.0, 6.0, 10.0, 26.0, 28.0};
  for (size_t i = 0; i < sizeof(erf_edges) / sizeof(erf_edges[0]); ++i) {
    double e = erf_edges[i];
    double pts_d[6] = {nextafter(e, 0.0), e, nextafter(e, (double)INFINITY),
                       -nextafter(e, 0.0), -e, -nextafter(e, (double)INFINITY)};
    for (int j = 0; j < 6; ++j) {
      check_close_d("erf-edge", ra_erf(pts_d[j]), erf(pts_d[j]), 1e-12);
      check_close_d("erfc-edge", ra_erfc(pts_d[j]), erfc(pts_d[j]), 1e-11);
    }
    float ef = (float)e;
    float pts_f[6] = {nextafterf(ef, 0.0f), ef, nextafterf(ef, INFINITY),
                      -nextafterf(ef, 0.0f), -ef, -nextafterf(ef, INFINITY)};
    for (int j = 0; j < 6; ++j) {
      check_close_f("erff-edge", ra_erff(pts_f[j]), erff(pts_f[j]), 1e-5f);
      check_close_f("erfcf-edge", ra_erfcf(pts_f[j]), erfcf(pts_f[j]), 1e-5f);
    }
  }
  /* Tiny float inputs and subnormal erfc/erfcf decay. */
  const float erff_tiny[] = {-0x1.0p-14f, -0x1.0p-26f, -0x1.0p-126f, -0x1.0p-149f,
                             0x1.0p-149f, 0x1.0p-126f, 0x1.0p-26f, 0x1.0p-14f};
  for (size_t i = 0; i < sizeof(erff_tiny) / sizeof(erff_tiny[0]); ++i) {
    check_close_f("erff-tiny", ra_erff(erff_tiny[i]), erff(erff_tiny[i]), 1e-5f);
    check_close_f("erfcf-tiny", ra_erfcf(erff_tiny[i]), erfcf(erff_tiny[i]), 1e-5f);
  }
  assert(ra_erfc(27.0) > 0.0 && ra_erfc(28.0) == 0.0);
  assert(ra_erfcf(9.5f) > 0.0f && ra_erfcf(10.1f) == 0.0f);
  check_close_f("erfcf-pow2", ra_erfcf(7.9943175f), erfcf(7.9943175f), 1e-6f);
  assert(f64_bits(ra_erf(-0.0)) == f64_bits(-0.0));
  assert(f64_bits(ra_erf(0.0)) == f64_bits(0.0));
  assert(f32_bits(ra_erff(-0.0f)) == f32_bits(-0.0f));
  assert(f32_bits(ra_erff(0.0f)) == f32_bits(0.0f));
  assert(ra_erfc(-0.0) == 1.0 && ra_erfc(0.0) == 1.0);
  assert(ra_erfcf(-0.0f) == 1.0f && ra_erfcf(0.0f) == 1.0f);
  assert(ra_erf((double)INFINITY) == 1.0 && ra_erf(-(double)INFINITY) == -1.0);
  assert(ra_erfc((double)INFINITY) == 0.0 && ra_erfc(-(double)INFINITY) == 2.0);
  assert(ra_erff(INFINITY) == 1.0f && ra_erff(-INFINITY) == -1.0f);
  assert(ra_erfcf(INFINITY) == 0.0f && ra_erfcf(-INFINITY) == 2.0f);
  assert(isnan(ra_erf((double)NAN)) && isnan(ra_erfc((double)NAN)));
  assert(isnan(ra_erff(NAN)) && isnan(ra_erfcf(NAN)));

  printf("math_expanded_test: PASS\n");
  return 0;
}
