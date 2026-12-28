#include <assert.h>
#include <errno.h>
#include <float.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

extern float ra_sqrtf(float x);
extern double ra_sqrt(double x);
extern float ra_powf(float x, float y);

static uint32_t f32_bits(float x) {
  uint32_t u = 0;
  memcpy(&u, &x, sizeof(u));
  return u;
}

static uint64_t f64_bits(double x) {
  uint64_t u = 0;
  memcpy(&u, &x, sizeof(u));
  return u;
}

static uint32_t ulp_diff_f32(float a, float b) {
  uint32_t ua = f32_bits(a);
  uint32_t ub = f32_bits(b);
  return (ua >= ub) ? (ua - ub) : (ub - ua);
}

static uint64_t ulp_diff_f64(double a, double b) {
  uint64_t ua = f64_bits(a);
  uint64_t ub = f64_bits(b);
  return (ua >= ub) ? (ua - ub) : (ub - ua);
}

static void test_sqrtf(void) {
  /* Special values */
  float pz = ra_sqrtf(0.0f);
  assert(pz == 0.0f && !signbit(pz));

  float nz = ra_sqrtf(-0.0f);
  assert(nz == 0.0f && signbit(nz));

  assert(isinf(ra_sqrtf(INFINITY)) && ra_sqrtf(INFINITY) > 0.0f);

  errno = 0;
  assert(isnan(ra_sqrtf(-1.0f)));
  assert(isnan(ra_sqrtf(-1e-40f)));
  assert(isnan(ra_sqrtf(-INFINITY)));
  assert(isnan(ra_sqrtf(NAN)));
  assert(errno == 0);

  /* Positive normals */
  const float normals[] = {
      1e-37f, 0.25f, 0.5f, 1.0f, 2.0f, 3.0f, 4.0f, 9.0f, 16.0f,
      100.0f, 12345.678f, 1e20f, 1e38f, FLT_MAX,
  };
  for (size_t i = 0; i < sizeof(normals) / sizeof(normals[0]); ++i) {
    float got = ra_sqrtf(normals[i]);
    float ref = sqrtf(normals[i]);
    assert(isfinite(got) && got > 0.0f);
    assert(ulp_diff_f32(got, ref) <= 2u);
  }

  /* Positive subnormals */
  const float subnormals[] = {1e-45f, 1e-42f, 1e-40f, 5.87747175e-39f};
  for (size_t i = 0; i < sizeof(subnormals) / sizeof(subnormals[0]); ++i) {
    float got = ra_sqrtf(subnormals[i]);
    float ref = sqrtf(subnormals[i]);
    assert(isfinite(got) && got > 0.0f);
    assert(ulp_diff_f32(got, ref) <= 2u);
  }
}

static void test_sqrt(void) {
  /* Special values */
  double pz = ra_sqrt(0.0);
  assert(pz == 0.0 && !signbit(pz));

  double nz = ra_sqrt(-0.0);
  assert(nz == 0.0 && signbit(nz));

  assert(isinf(ra_sqrt((double)INFINITY)) && ra_sqrt((double)INFINITY) > 0.0);

  errno = 0;
  assert(isnan(ra_sqrt(-1.0)));
  assert(isnan(ra_sqrt(-1e-320)));
  assert(isnan(ra_sqrt(-(double)INFINITY)));
  assert(isnan(ra_sqrt((double)NAN)));
  assert(errno == 0);

  /* Positive normals */
  const double normals[] = {
      1e-300, 0.25, 0.5, 1.0, 2.0, 3.0, 4.0, 9.0, 16.0,
      100.0, 12345.678901234, 1e100, 1e300, DBL_MAX,
  };
  for (size_t i = 0; i < sizeof(normals) / sizeof(normals[0]); ++i) {
    double got = ra_sqrt(normals[i]);
    double ref = sqrt(normals[i]);
    assert(isfinite(got) && got > 0.0);
    assert(ulp_diff_f64(got, ref) <= 2u);
  }

  /* Positive subnormals */
  const double subnormals[] = {5e-324, 1e-320, 1e-315, 1e-310};
  for (size_t i = 0; i < sizeof(subnormals) / sizeof(subnormals[0]); ++i) {
    double got = ra_sqrt(subnormals[i]);
    double ref = sqrt(subnormals[i]);
    assert(isfinite(got) && got > 0.0);
    assert(ulp_diff_f64(got, ref) <= 2u);
  }
}

static void test_powf(void) {
  /* Integer exponents 1..32 on positive bases */
  const float bases[] = {0.5f, 1.0f, 1.25f, 1.5f, 2.0f, 2.5f, 3.0f};
  for (size_t i = 0; i < sizeof(bases) / sizeof(bases[0]); ++i) {
    float x = bases[i];
    for (int n = 1; n <= 32; ++n) {
      float got = ra_powf(x, (float)n);
      float ref = powf(x, (float)n);
      assert(isfinite(got));
      assert(ulp_diff_f32(got, ref) <= 4u);
    }
  }

  /* Exact power-of-2 integer exponents 1..32 */
  for (int n = 1; n <= 32; ++n) {
    assert(ra_powf(2.0f, (float)n) == ldexpf(1.0f, n));
    assert(ra_powf(-2.0f, (float)n) == ((n & 1) ? -ldexpf(1.0f, n) : ldexpf(1.0f, n)));
  }

  /* Integer exponents 1..32 on negative bases */
  for (int n = 1; n <= 32; ++n) {
    float got = ra_powf(-1.5f, (float)n);
    float ref = powf(-1.5f, (float)n);
    assert(isfinite(got));
    assert(ulp_diff_f32(got, ref) <= 4u);
  }

  /* Overflow cases and boundary where final squaring would overflow */
  assert(ra_powf(1e20f, 1.0f) == 1e20f);
  assert(ra_powf(-1e20f, 1.0f) == -1e20f);
  assert(isinf(ra_powf(1e20f, 2.0f)) && ra_powf(1e20f, 2.0f) > 0.0f);
  assert(isinf(ra_powf(-1e20f, 3.0f)) && ra_powf(-1e20f, 3.0f) < 0.0f);
  assert(isinf(ra_powf(1e20f, 32.0f)) && ra_powf(1e20f, 32.0f) > 0.0f);
  assert(isfinite(ra_powf(1e10f, 3.0f)));
  assert(ulp_diff_f32(ra_powf(1e10f, 3.0f), powf(1e10f, 3.0f)) <= 2u);

  /* Underflow case */
  assert(ra_powf(1e-20f, 3.0f) == 0.0f);

  /* Fractional exponents, negative exponents, and exponents > 32 */
  const struct {
    float x;
    float y;
  } general_cases[] = {
      {2.0f, 0.5f},
      {9.0f, 0.5f},
      {2.5f, 1.5f},
      {3.0f, 2.25f},
      {2.0f, -3.0f},
      {1.1f, 33.0f},
      {1.05f, 40.0f},
  };
  for (size_t i = 0; i < sizeof(general_cases) / sizeof(general_cases[0]); ++i) {
    float got = ra_powf(general_cases[i].x, general_cases[i].y);
    float ref = powf(general_cases[i].x, general_cases[i].y);
    float rel = fabsf(got - ref) / fabsf(ref);
    assert(isfinite(got));
    assert(rel < 1e-5f);
  }

  /* Special values */
  assert(ra_powf(5.0f, 0.0f) == 1.0f);
  assert(ra_powf(5.0f, -0.0f) == 1.0f);
  assert(ra_powf(1.0f, NAN) == 1.0f);
  assert(ra_powf(NAN, 0.0f) == 1.0f);
  assert(isnan(ra_powf(NAN, 2.0f)));
  assert(isnan(ra_powf(2.0f, NAN)));
  assert(isnan(ra_powf(-2.0f, 0.5f)));
  assert(ra_powf(0.0f, 2.0f) == 0.0f);
  assert(isinf(ra_powf(0.0f, -2.0f)));
  assert(isinf(ra_powf(INFINITY, 2.0f)));
  assert(ra_powf(INFINITY, -2.0f) == 0.0f);
}

int main(void) {
  test_sqrtf();
  test_sqrt();
  test_powf();
  printf("math_sqrt_powf_test: PASS\n");
  return 0;
}
