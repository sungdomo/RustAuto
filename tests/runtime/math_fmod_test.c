#include <assert.h>
#include <math.h>
#include <stdio.h>

extern double ra_fmod(double x, double y);
extern float ra_fmodf(float x, float y);

int main(void) {
  /* Large |x/y| where x/y overflows DBL_MAX */
  double r1 = ra_fmod(1e308, 1e-308);
  assert(isfinite(r1) && r1 >= 0.0 && r1 < 1e-308);

  /* Large |x/y| >= 2^53 where trunc(x/y)*y loses precision */
  double r2 = ra_fmod(1e20, 3.0);
  double ref2 = fmod(1e20, 3.0);
  assert(r2 == ref2);

  /* Signed zero / negative dividend */
  assert(ra_fmod(-7.5, 2.0) == -1.5);
  assert(ra_fmod(6.0, 3.0) == 0.0);

  /* Special values */
  assert(isnan(ra_fmod(INFINITY, 1.0)));
  assert(isnan(ra_fmod(1.0, 0.0)));
  assert(isnan(ra_fmod(NAN, 1.0)));
  assert(ra_fmod(3.5, INFINITY) == 3.5);

  /* Subnormals */
  double sub = 1e-320;
  assert(ra_fmod(sub * 5.0, sub * 2.0) == fmod(sub * 5.0, sub * 2.0));

  /* Single-precision: large |x/y| where x/y overflows FLT_MAX */
  float rf1 = ra_fmodf(1e38f, 1e-38f);
  assert(isfinite(rf1) && rf1 >= 0.0f && rf1 < 1e-38f);
  assert(rf1 == fmodf(1e38f, 1e-38f));

  /* Single-precision: large |x/y| >= 2^24 where truncf(x/y)*y loses precision */
  float rf2 = ra_fmodf(1e20f, 3.0f);
  float reff2 = fmodf(1e20f, 3.0f);
  assert(rf2 == reff2);

  /* Single-precision: signed zero / negative dividend */
  assert(ra_fmodf(-7.5f, 2.0f) == -1.5f);
  float rf_pos0 = ra_fmodf(6.0f, 3.0f);
  assert(rf_pos0 == 0.0f && !signbit(rf_pos0));
  float rf_neg0 = ra_fmodf(-6.0f, 3.0f);
  assert(rf_neg0 == 0.0f && signbit(rf_neg0));
  float rf_eq_neg = ra_fmodf(-2.5f, 2.5f);
  assert(rf_eq_neg == 0.0f && signbit(rf_eq_neg));
  float rf_neg0_in = ra_fmodf(-0.0f, 2.0f);
  assert(rf_neg0_in == 0.0f && signbit(rf_neg0_in));

  /* Single-precision: special values */
  assert(isnan(ra_fmodf(INFINITY, 1.0f)));
  assert(isnan(ra_fmodf(-INFINITY, 1.0f)));
  assert(isnan(ra_fmodf(1.0f, 0.0f)));
  assert(isnan(ra_fmodf(1.0f, -0.0f)));
  assert(isnan(ra_fmodf(NAN, 1.0f)));
  assert(isnan(ra_fmodf(1.0f, NAN)));
  assert(ra_fmodf(3.5f, INFINITY) == 3.5f);
  assert(ra_fmodf(-3.5f, -INFINITY) == -3.5f);

  /* Single-precision: subnormals (inputs and remainder) */
  float subf = 1e-42f;
  assert(ra_fmodf(subf * 5.0f, subf * 2.0f) == fmodf(subf * 5.0f, subf * 2.0f));
  assert(ra_fmodf(0x1.0p-126f, 0x1.0p-140f) == fmodf(0x1.0p-126f, 0x1.0p-140f));
  assert(ra_fmodf(0x1.000002p-126f, 0x1.0p-126f) ==
         fmodf(0x1.000002p-126f, 0x1.0p-126f));

  printf("math_fmod_test: PASS\n");
  return 0;
}
