#include <assert.h>
#include <float.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>

extern double ra_fmod(double x, double y);
extern float ra_fmodf(float x, float y);

static uint64_t f64_bits(double x) {
  union { double d; uint64_t u; } u = { x };
  return u.u;
}

static double u64_to_f64(uint64_t bits) {
  union { uint64_t u; double d; } u = { bits };
  return u.d;
}

static uint32_t f32_bits(float x) {
  union { float f; uint32_t u; } u = { x };
  return u.u;
}

static float u32_to_f32(uint32_t bits) {
  union { uint32_t u; float f; } u = { bits };
  return u.f;
}

static void check_fmod(double x, double y) {
  double got = ra_fmod(x, y);
  double ref = fmod(x, y);
  if (isnan(ref)) {
    assert(isnan(got));
  } else {
    assert(f64_bits(got) == f64_bits(ref));
  }
}

static void check_fmodf(float x, float y) {
  float got = ra_fmodf(x, y);
  float ref = fmodf(x, y);
  if (isnan(ref)) {
    assert(isnan(got));
  } else {
    assert(f32_bits(got) == f32_bits(ref));
  }
}

int main(void) {
  /* Large |x/y| where x/y overflows DBL_MAX */
  double r1 = ra_fmod(1e308, 1e-308);
  assert(isfinite(r1) && r1 >= 0.0 && r1 < 1e-308);
  check_fmod(1e308, 1e-308);

  /* Large |x/y| >= 2^53 where trunc(x/y)*y loses precision */
  check_fmod(1e20, 3.0);

  /* Signed zero / negative dividend / exact multiples */
  check_fmod(-7.5, 2.0);
  check_fmod(6.0, 3.0);
  check_fmod(-6.0, 3.0);
  check_fmod(6.0, -3.0);
  check_fmod(-6.0, -3.0);
  check_fmod(-2.5, 2.5);
  check_fmod(-0.0, 2.0);
  check_fmod(0.0, -2.0);
  check_fmod(-0.0, (double)INFINITY);
  check_fmod(0.0, u64_to_f64(1ULL));
  check_fmod(-0.0, u64_to_f64(1ULL));
  check_fmod(0x1.0p+100, 4.0);
  check_fmod(-0x1.0p+100, 4.0);
  check_fmod(0x1.8p+50, 0x1.8p+0);
  check_fmod(-0x1.8p+50, 0x1.8p+0);

  /* Special values */
  check_fmod((double)INFINITY, 1.0);
  check_fmod(-(double)INFINITY, 1.0);
  check_fmod(1.0, 0.0);
  check_fmod(1.0, -0.0);
  check_fmod((double)NAN, 1.0);
  check_fmod(1.0, (double)NAN);
  check_fmod(3.5, (double)INFINITY);
  check_fmod(-3.5, -(double)INFINITY);

  /* Subnormals (inputs and remainders) and maximum exponent deltas */
  double sub = 1e-320;
  check_fmod(sub * 5.0, sub * 2.0);
  check_fmod(DBL_MAX, u64_to_f64(1ULL));            /* DBL_MAX mod DBL_TRUE_MIN */
  check_fmod(-DBL_MAX, u64_to_f64(1ULL));
  check_fmod(DBL_MAX, u64_to_f64(3ULL));            /* delta = 2096, non-pow2 */
  check_fmod(-DBL_MAX, u64_to_f64(3ULL));
  check_fmod(DBL_MAX, -u64_to_f64(3ULL));
  check_fmod(DBL_MAX, u64_to_f64(5ULL));
  check_fmod(DBL_MAX, u64_to_f64(7ULL));
  check_fmod(DBL_MAX, u64_to_f64(0x000FFFFFFFFFFFFFULL));
  check_fmod(0x1.0p-1022, 0x1.0p-1074);
  check_fmod(0x1.0000000000001p-1022, 0x1.0p-1022); /* remainder == DBL_TRUE_MIN */
  check_fmod(-0x1.0000000000001p-1022, 0x1.0p-1022);
  check_fmod(0x1.5555555555555p+1023, 0x1.3p-1070);
  check_fmod(u64_to_f64(0x000FFFFFFFFFFFFFULL), u64_to_f64(3ULL));

  /* Sweep double exponent deltas 0..2096 across boundary mantissas */
  const uint64_t d_mants[] = {
      0x0000000000000000ULL,
      0x0000000000000001ULL,
      0x0005555555555555ULL,
      0x0008000000000001ULL,
      0x000FFFFFFFFFFFFFULL,
  };
  for (int delta = 0; delta <= 2096; delta += 13) {
    int ey = (delta > 1022) ? (1022 - delta) : 0;
    int ex = ey + delta;
    for (size_t i = 0; i < sizeof(d_mants) / sizeof(d_mants[0]); ++i) {
      double x = ldexp(u64_to_f64(0x3FF0000000000000ULL | d_mants[i]), ex);
      double y = ldexp(u64_to_f64(0x3FF0000000000000ULL | d_mants[(i + 2) % 5]), ey);
      if (y != 0.0) {
        check_fmod(x, y);
        check_fmod(-x, y);
      }
    }
  }
  /* Also test exact reciprocal-boundary divisors near 2^52 and 2^53-1 */
  const double d_edge_y[] = {
      0x1.0000000000001p-1022,
      0x1.00001ffffffffp-1022,
      0x1.fffffffffffffp-1022,
      u64_to_f64(0x0000000000000003ULL),
      u64_to_f64(0x0000000000008001ULL),
  };
  for (size_t i = 0; i < sizeof(d_edge_y) / sizeof(d_edge_y[0]); ++i) {
    check_fmod(DBL_MAX, d_edge_y[i]);
    check_fmod(u64_to_f64(0x7FE0000000000001ULL), d_edge_y[i]);
    check_fmod(u64_to_f64(0x7FEAAAAAAAAAAAAAULL), d_edge_y[i]);
  }

  /* Single-precision: large |x/y| where x/y overflows FLT_MAX */
  float rf1 = ra_fmodf(1e38f, 1e-38f);
  assert(isfinite(rf1) && rf1 >= 0.0f && rf1 < 1e-38f);
  check_fmodf(1e38f, 1e-38f);

  /* Single-precision: large |x/y| >= 2^24 where truncf(x/y)*y loses precision */
  check_fmodf(1e20f, 3.0f);

  /* Single-precision: signed zero / negative dividend / exact multiples */
  check_fmodf(-7.5f, 2.0f);
  check_fmodf(6.0f, 3.0f);
  check_fmodf(-6.0f, 3.0f);
  check_fmodf(6.0f, -3.0f);
  check_fmodf(-6.0f, -3.0f);
  check_fmodf(-2.5f, 2.5f);
  check_fmodf(-0.0f, 2.0f);
  check_fmodf(0.0f, -2.0f);
  check_fmodf(-0.0f, INFINITY);
  check_fmodf(0.0f, u32_to_f32(1u));
  check_fmodf(-0.0f, u32_to_f32(1u));
  check_fmodf(0x1.0p+100f, 4.0f);
  check_fmodf(-0x1.0p+100f, 4.0f);
  check_fmodf(0x1.8p+50f, 0x1.8p+0f);
  check_fmodf(-0x1.8p+50f, 0x1.8p+0f);

  /* Single-precision: special values */
  check_fmodf(INFINITY, 1.0f);
  check_fmodf(-INFINITY, 1.0f);
  check_fmodf(1.0f, 0.0f);
  check_fmodf(1.0f, -0.0f);
  check_fmodf(NAN, 1.0f);
  check_fmodf(1.0f, NAN);
  check_fmodf(3.5f, INFINITY);
  check_fmodf(-3.5f, -INFINITY);

  /* Single-precision: subnormals (inputs and remainders) and max exponent deltas */
  float subf = 1e-42f;
  check_fmodf(subf * 5.0f, subf * 2.0f);
  check_fmodf(0x1.0p-126f, 0x1.0p-140f);
  check_fmodf(0x1.000002p-126f, 0x1.0p-126f);       /* remainder == FLT_TRUE_MIN */
  check_fmodf(-0x1.000002p-126f, 0x1.0p-126f);
  check_fmodf(FLT_MAX, u32_to_f32(1u));             /* FLT_MAX mod FLT_TRUE_MIN */
  check_fmodf(-FLT_MAX, u32_to_f32(1u));
  check_fmodf(FLT_MAX, u32_to_f32(3u));             /* exact multiple => +0.0f */
  check_fmodf(-FLT_MAX, u32_to_f32(3u));            /* exact multiple => -0.0f */
  check_fmodf(u32_to_f32(0x7F7FFFFEu), u32_to_f32(3u)); /* delta = 275, non-zero */
  check_fmodf(-u32_to_f32(0x7F7FFFFEu), u32_to_f32(3u));
  check_fmodf(FLT_MAX, u32_to_f32(5u));
  check_fmodf(FLT_MAX, u32_to_f32(7u));
  check_fmodf(FLT_MAX, u32_to_f32(0x007FFFFFu));
  check_fmodf(u32_to_f32(0x007FFFFFu), u32_to_f32(3u));

  /* Sweep float exponent deltas 0..275 across boundary mantissas */
  const uint32_t f_mants[] = {
      0x000000u,
      0x000001u,
      0x2AAAAAu,
      0x400001u,
      0x7FFFFFu,
  };
  for (int delta = 0; delta <= 275; ++delta) {
    int ey = (delta > 126) ? (126 - delta) : 0;
    int ex = ey + delta;
    for (size_t i = 0; i < sizeof(f_mants) / sizeof(f_mants[0]); ++i) {
      float x = ldexpf(u32_to_f32(0x3F800000u | f_mants[i]), ex);
      float y = ldexpf(u32_to_f32(0x3F800000u | f_mants[(i + 2) % 5]), ey);
      if (y != 0.0f) {
        check_fmodf(x, y);
        check_fmodf(-x, y);
      }
    }
  }
  const float f_edge_y[] = {
      0x1.000002p-126f,
      0x1.000ffep-126f,
      0x1.fffffep-126f,
      u32_to_f32(3u),
      u32_to_f32(0x00001001u),
  };
  for (size_t i = 0; i < sizeof(f_edge_y) / sizeof(f_edge_y[0]); ++i) {
    check_fmodf(FLT_MAX, f_edge_y[i]);
    check_fmodf(u32_to_f32(0x7F000001u), f_edge_y[i]);
    check_fmodf(u32_to_f32(0x7F2AAAAAu), f_edge_y[i]);
  }

  printf("math_fmod_test: PASS\n");
  return 0;
}
