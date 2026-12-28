#include <math.h>
#include <stdint.h>

static uint32_t f32_to_u32(float x) {
  union { float f; uint32_t u; } u = { x };
  return u.u;
}
static float u32_to_f32(uint32_t x) {
  union { uint32_t u; float f; } u = { x };
  return u.f;
}
static uint64_t f64_to_u64(double x) {
  union { double d; uint64_t u; } u = { x };
  return u.u;
}
static double u64_to_f64(uint64_t x) {
  union { uint64_t u; double d; } u = { x };
  return u.d;
}

float fabsf(float x) { return u32_to_f32(f32_to_u32(x) & 0x7FFFFFFFu); }
double fabs(double x) { return u64_to_f64(f64_to_u64(x) & 0x7FFFFFFFFFFFFFFFULL); }

float copysignf(float x, float y) {
  return u32_to_f32((f32_to_u32(x) & 0x7FFFFFFFu) | (f32_to_u32(y) & 0x80000000u));
}

double copysign(double x, double y) {
  return u64_to_f64((f64_to_u64(x) & 0x7FFFFFFFFFFFFFFFULL) |
                    (f64_to_u64(y) & 0x8000000000000000ULL));
}

float truncf(float x) {
  uint32_t bits = f32_to_u32(x);
  int exp = (int)((bits >> 23) & 0xFFu) - 127;
  if (exp < 0)
    return copysignf(0.0f, x);
  if (exp >= 23)
    return x;
  uint32_t mask = 0x7FFFFFu >> exp;
  return u32_to_f32(bits & ~mask);
}

double trunc(double x) {
  uint64_t bits = f64_to_u64(x);
  int exp = (int)((bits >> 52) & 0x7FFu) - 1023;
  if (exp < 0)
    return copysign(0.0, x);
  if (exp >= 52)
    return x;
  uint64_t mask = 0x000FFFFFFFFFFFFFULL >> exp;
  return u64_to_f64(bits & ~mask);
}

float floorf(float x) {
  float t = truncf(x);
  return (x < t) ? (t - 1.0f) : t;
}

double floor(double x) {
  double t = trunc(x);
  return (x < t) ? (t - 1.0) : t;
}

float ceilf(float x) {
  float t = truncf(x);
  return (x > t) ? (t + 1.0f) : t;
}

double ceil(double x) {
  double t = trunc(x);
  return (x > t) ? (t + 1.0) : t;
}

float roundf(float x) {
  return (x >= 0.0f) ? floorf(x + 0.5f) : ceilf(x - 0.5f);
}

double round(double x) {
  return (x >= 0.0) ? floor(x + 0.5) : ceil(x - 0.5);
}

float fminf(float x, float y) {
  if (x != x) return y;
  if (y != y) return x;
  return (x < y) ? x : y;
}

double fmin(double x, double y) {
  if (x != x) return y;
  if (y != y) return x;
  return (x < y) ? x : y;
}

float fmaxf(float x, float y) {
  if (x != x) return y;
  if (y != y) return x;
  return (x > y) ? x : y;
}

double fmax(double x, double y) {
  if (x != x) return y;
  if (y != y) return x;
  return (x > y) ? x : y;
}

float fmaf(float x, float y, float z) { return x * y + z; }
double fma(double x, double y, double z) { return x * y + z; }

double fmod(double x, double y) {
  uint64_t ux = f64_to_u64(x);
  uint64_t uy = f64_to_u64(y);
  uint64_t sx = ux & 0x8000000000000000ULL;
  uint64_t ax = ux & 0x7FFFFFFFFFFFFFFFULL;
  uint64_t ay = uy & 0x7FFFFFFFFFFFFFFFULL;

  if (ay == 0ULL || ax >= 0x7FF0000000000000ULL || ay > 0x7FF0000000000000ULL)
    return (double)NAN;
  if (ax <= ay) {
    if (ax == ay)
      return u64_to_f64(sx);
    return x;
  }

  int ex = (int)(ax >> 52);
  uint64_t ix;
  if (ex == 0) {
    ex = 1;
    ix = ax;
    while ((ix & 0x0010000000000000ULL) == 0ULL) {
      ix <<= 1;
      --ex;
    }
  } else {
    ix = (ax & 0x000FFFFFFFFFFFFFULL) | 0x0010000000000000ULL;
  }

  int ey = (int)(ay >> 52);
  uint64_t iy;
  if (ey == 0) {
    ey = 1;
    iy = ay;
    while ((iy & 0x0010000000000000ULL) == 0ULL) {
      iy <<= 1;
      --ey;
    }
  } else {
    iy = (ay & 0x000FFFFFFFFFFFFFULL) | 0x0010000000000000ULL;
  }

  int n = ex - ey;
  while (n > 0) {
    if (ix >= iy)
      ix -= iy;
    if (ix == 0ULL)
      return u64_to_f64(sx);
    ix <<= 1;
    --n;
  }
  if (ix >= iy)
    ix -= iy;
  if (ix == 0ULL)
    return u64_to_f64(sx);

  while ((ix & 0x0010000000000000ULL) == 0ULL) {
    ix <<= 1;
    --ey;
  }
  if (ey >= 1)
    return u64_to_f64(sx | ((uint64_t)ey << 52) | (ix & 0x000FFFFFFFFFFFFFULL));
  ix >>= (1 - ey);
  return u64_to_f64(sx | ix);
}

float fmodf(float x, float y) {
  uint32_t ux = f32_to_u32(x);
  uint32_t uy = f32_to_u32(y);
  uint32_t sx = ux & 0x80000000u;
  uint32_t ax = ux & 0x7FFFFFFFu;
  uint32_t ay = uy & 0x7FFFFFFFu;

  if (ay == 0u || ax >= 0x7F800000u || ay > 0x7F800000u)
    return NAN;
  if (ax <= ay) {
    if (ax == ay)
      return u32_to_f32(sx);
    return x;
  }

  int ex = (int)(ax >> 23);
  uint32_t ix;
  if (ex == 0) {
    ex = 1;
    ix = ax;
    while ((ix & 0x00800000u) == 0u) {
      ix <<= 1;
      --ex;
    }
  } else {
    ix = (ax & 0x007FFFFFu) | 0x00800000u;
  }

  int ey = (int)(ay >> 23);
  uint32_t iy;
  if (ey == 0) {
    ey = 1;
    iy = ay;
    while ((iy & 0x00800000u) == 0u) {
      iy <<= 1;
      --ey;
    }
  } else {
    iy = (ay & 0x007FFFFFu) | 0x00800000u;
  }

  int n = ex - ey;
  while (n > 0) {
    if (ix >= iy)
      ix -= iy;
    if (ix == 0u)
      return u32_to_f32(sx);
    ix <<= 1;
    --n;
  }
  if (ix >= iy)
    ix -= iy;
  if (ix == 0u)
    return u32_to_f32(sx);

  while ((ix & 0x00800000u) == 0u) {
    ix <<= 1;
    --ey;
  }
  if (ey >= 1)
    return u32_to_f32(sx | ((uint32_t)ey << 23) | (ix & 0x007FFFFFu));
  ix >>= (1 - ey);
  return u32_to_f32(sx | ix);
}

double ldexp(double x, int exp) {
  if (x == 0.0 || !isfinite(x) || exp == 0)
    return x;
  while (exp > 0) {
    int step = exp > 1022 ? 1022 : exp;
    x *= u64_to_f64((uint64_t)(step + 1023) << 52);
    exp -= step;
  }
  while (exp < 0) {
    int step = exp < -1022 ? -1022 : exp;
    x *= u64_to_f64((uint64_t)(step + 1023) << 52);
    exp -= step;
  }
  return x;
}

float ldexpf(float x, int exp) {
  uint32_t bits = f32_to_u32(x);
  uint32_t sign = bits & 0x80000000u;
  uint32_t abs_bits = bits & 0x7FFFFFFFu;
  if (abs_bits == 0u || abs_bits >= 0x7F800000u || exp == 0)
    return x;

  if (exp > 2048)
    exp = 2048;
  else if (exp < -2048)
    exp = -2048;

  int e = (int)(abs_bits >> 23);
  uint32_t m = abs_bits & 0x007FFFFFu;
  if (e == 0) {
    e = 1;
    while ((m & 0x00800000u) == 0u) {
      m <<= 1;
      --e;
    }
    m &= 0x007FFFFFu;
  }

  int new_e = e + exp;
  if (new_e >= 255)
    return u32_to_f32(sign | 0x7F800000u);
  if (new_e >= 1)
    return u32_to_f32(sign | ((uint32_t)new_e << 23) | m);

  int shift = 1 - new_e;
  if (shift > 24)
    return u32_to_f32(sign);
  uint32_t sig = 0x00800000u | m;
  uint32_t out_m = sig >> shift;
  uint32_t half = 1u << (shift - 1);
  uint32_t rem = sig & ((1u << shift) - 1u);
  if (rem > half || (rem == half && (out_m & 1u) != 0u))
    out_m += 1u;
  return u32_to_f32(sign | out_m);
}

double frexp(double x, int *exp) {
  if (x == 0.0 || !isfinite(x)) {
    if (exp)
      *exp = 0;
    return x;
  }
  uint64_t bits = f64_to_u64(x);
  int e = (int)((bits >> 52) & 0x7FFu);
  int out_exp = 0;
  if (e == 0) {
    x *= ldexp(1.0, 64);
    bits = f64_to_u64(x);
    e = (int)((bits >> 52) & 0x7FFu);
    out_exp -= 64;
  }
  out_exp += e - 1022;
  if (exp)
    *exp = out_exp;
  bits = (bits & 0x800FFFFFFFFFFFFFULL) | ((uint64_t)1022 << 52);
  return u64_to_f64(bits);
}

float frexpf(float x, int *exp) {
  uint32_t bits = f32_to_u32(x);
  uint32_t abs_bits = bits & 0x7FFFFFFFu;
  if (abs_bits == 0u || abs_bits >= 0x7F800000u) {
    if (exp)
      *exp = 0;
    return x;
  }

  uint32_t sign = bits & 0x80000000u;
  int e = (int)(abs_bits >> 23);
  uint32_t m = abs_bits & 0x007FFFFFu;
  if (e == 0) {
    e = 1;
    while ((m & 0x00800000u) == 0u) {
      m <<= 1;
      --e;
    }
    m &= 0x007FFFFFu;
  }
  if (exp)
    *exp = e - 126;
  return u32_to_f32(sign | (126u << 23) | m);
}

#if defined(__RH850__) && defined(__RH850_FPU__)
float sqrtf(float x) {
  if (isnan(x) || x < 0.0f)
    return NAN;
  float res;
  __asm__("sqrtf.s %1, %0" : "=r"(res) : "r"(x));
  return res;
}

double sqrt(double x) {
  if (isnan(x) || x < 0.0)
    return (double)NAN;
  double res;
  __asm__("sqrtf.d %1, %0" : "=r"(res) : "r"(x));
  return res;
}
#else
static float sqrtf_slow(float x) {
  if (isnan(x) || x < 0.0f)
    return NAN;
  if (x == 0.0f || isinf(x))
    return x;
  float sx = x * 16777216.0f; /* 2^24 to normalize subnormals */
  uint32_t sb = f32_to_u32(sx);
  float sy = u32_to_f32(0x5F375A86u - (sb >> 1));
  float sh = 1.0f - (sx * sy) * sy;
  sy = sy + (sy * sh) * (0.5f + 0.375f * sh);
  sy = sy * (1.5f - (0.5f * sx * sy) * sy);
  return (sx * sy) * 0.000244140625f; /* 2^-12 */
}

float sqrtf(float x) {
  uint32_t b = f32_to_u32(x);
  if (__builtin_expect((b - 0x00800000u) >= 0x7F000000u, 0))
    return sqrtf_slow(x);

  float y = u32_to_f32(0x5F375A86u - (b >> 1));
  float h = 1.0f - (x * y) * y;
  y = y + (y * h) * (0.5f + 0.375f * h);
  y = y * (1.5f - (0.5f * x * y) * y);
  return x * y;
}

double sqrt(double x) {
  if (isnan(x) || x < 0.0)
    return (double)NAN;
  if (x == 0.0 || isinf(x))
    return x;

  uint64_t b = f64_to_u64(x);
  double scale = 1.0;
  if (b < 0x0010000000000000ULL) {
    x *= 0x1.0p54;
    b = f64_to_u64(x);
    scale = 0x1.0p-27;
  }

  double half_x = 0.5 * x;
  double y = u64_to_f64(0x5FE6EB50C7B537A9ULL - (b >> 1));
  y = y * (1.5 - (half_x * y) * y);
  y = y * (1.5 - (half_x * y) * y);
  y = y * (1.5 - (half_x * y) * y);
  y = y * (1.5 - (half_x * y) * y);
  return (x * y) * scale;
}
#endif

double exp(double x) {
  const double inv_ln2 = 1.44269504088896340736;
  const double ln2_hi = 0x1.62e42fef00000p-1;
  const double ln2_lo = 0x1.473de6af278edp-34;
  if (isnan(x))
    return x;
  if (x > 709.782712893384)
    return (double)INFINITY;
  if (x < -745.1332191019412)
    return 0.0;
  double t = x * inv_ln2;
  int k = (int)(t + ((t >= 0.0) ? 0.5 : -0.5));
  double kf = (double)k;
  double r = (x - kf * ln2_hi) - kf * ln2_lo;
  double p = 1.60590438368216145994e-10;    /* 1/13! */
  p = p * r + 2.08767569878680989792e-9;    /* 1/12! */
  p = p * r + 2.50521083854417187751e-8;    /* 1/11! */
  p = p * r + 2.75573192239858906526e-7;    /* 1/10! */
  p = p * r + 2.75573192239858906526e-6;    /* 1/9!  */
  p = p * r + 2.48015873015873015873e-5;    /* 1/8!  */
  p = p * r + 1.98412698412698412698e-4;    /* 1/7!  */
  p = p * r + 1.38888888888888888889e-3;    /* 1/6!  */
  p = p * r + 8.33333333333333333333e-3;    /* 1/5!  */
  p = p * r + 4.16666666666666666667e-2;    /* 1/4!  */
  p = p * r + 1.66666666666666666667e-1;    /* 1/3!  */
  p = p * r + 5.00000000000000000000e-1;    /* 1/2!  */
  p = p * r + 1.0;
  p = p * r + 1.0;
  if (k >= -1022 && k <= 1023)
    return p * u64_to_f64((uint64_t)(k + 1023) << 52);
  return ldexp(p, k);
}

static __attribute__((noinline)) float expf_slow(float x) {
  const float inv_ln2 = 1.44269504f;
  const float ln2_hi = 0x1.62e000p-1f;
  const float ln2_lo = 0x1.0bfbe8p-15f;
  if (isnan(x))
    return x;
  if (x > 88.722839f)
    return INFINITY;
  if (x < -103.972077f)
    return 0.0f;
  float t = x * inv_ln2;
  int k = (int)(t + ((t >= 0.0f) ? 0.5f : -0.5f));
  float kf = (float)k;
  float r = (x - kf * ln2_hi) - kf * ln2_lo;
  float p = 1.98412698e-4f;
  p = p * r + 1.38888889e-3f;
  p = p * r + 8.33333333e-3f;
  p = p * r + 4.16666667e-2f;
  p = p * r + 1.66666667e-1f;
  p = p * r + 5.00000000e-1f;
  p = p * r + 1.0f;
  p = p * r + 1.0f;
  return ldexpf(p, k);
}

float expf(float x) {
  const float inv_ln2 = 1.44269504f;
  const float ln2_hi = 0x1.62e000p-1f;
  const float ln2_lo = 0x1.0bfbe8p-15f;
  if (__builtin_expect((f32_to_u32(x) & 0x7FFFFFFFu) > 0x42AE999Au, 0))
    return expf_slow(x);
  float t = x * inv_ln2;
  int k = (int)(t + ((t >= 0.0f) ? 0.5f : -0.5f));
  float kf = (float)k;
  float r = (x - kf * ln2_hi) - kf * ln2_lo;
  float p = 1.98412698e-4f;   /* 1/7! */
  p = p * r + 1.38888889e-3f; /* 1/6! */
  p = p * r + 8.33333333e-3f; /* 1/5! */
  p = p * r + 4.16666667e-2f; /* 1/4! */
  p = p * r + 1.66666667e-1f; /* 1/3! */
  p = p * r + 5.00000000e-1f; /* 1/2! */
  p = p * r + 1.0f;
  p = p * r + 1.0f;
  return p * u32_to_f32((uint32_t)(k + 127) << 23);
}

double log(double x) {
  const double ln2_hi = 0x1.62e42fef00000p-1;
  const double ln2_lo = 0x1.473de6af278edp-34;
  if (isnan(x) || x < 0.0)
    return (double)NAN;
  if (x == 0.0)
    return -(double)INFINITY;
  if (isinf(x))
    return x;
  int e = 0;
  double m = frexp(x, &e);
  if (m < 0.70710678118654752440) {
    m *= 2.0;
    --e;
  }
  double t = (m - 1.0) / (m + 1.0);
  double t2 = t * t;
  double p = 4.76190476190476190476e-2;     /* 1/21 */
  p = p * t2 + 5.26315789473684210526e-2;   /* 1/19 */
  p = p * t2 + 5.88235294117647058824e-2;   /* 1/17 */
  p = p * t2 + 6.66666666666666666667e-2;   /* 1/15 */
  p = p * t2 + 7.69230769230769230769e-2;   /* 1/13 */
  p = p * t2 + 9.09090909090909090909e-2;   /* 1/11 */
  p = p * t2 + 1.11111111111111111111e-1;   /* 1/9  */
  p = p * t2 + 1.42857142857142857143e-1;   /* 1/7  */
  p = p * t2 + 2.00000000000000000000e-1;   /* 1/5  */
  p = p * t2 + 3.33333333333333333333e-1;   /* 1/3  */
  double sum = t + t * (t2 * p);
  return (2.0 * sum + (double)e * ln2_lo) + (double)e * ln2_hi;
}

static inline float logf_normal(uint32_t bits) {
  const float ln2_hi = 0x1.62e000p-1f;
  const float ln2_lo = 0x1.0bfbe8p-15f;
  int e = (int)(bits >> 23) - 126;
  float m = u32_to_f32((bits & 0x007FFFFFu) | (126u << 23));
  if (m < 0.70710678f) {
    m *= 2.0f;
    --e;
  }
  float t = (m - 1.0f) / (m + 1.0f);
  float t2 = t * t;
  float p = 1.11111111e-1f;   /* 1/9 */
  p = p * t2 + 1.42857143e-1f; /* 1/7 */
  p = p * t2 + 2.00000000e-1f; /* 1/5 */
  p = p * t2 + 3.33333333e-1f; /* 1/3 */
  float sum = t + t * (t2 * p);
  float ef = (float)e;
  return (2.0f * sum + ef * ln2_lo) + ef * ln2_hi;
}

static __attribute__((noinline)) float logf_slow(float x) {
  if (isnan(x) || x < 0.0f)
    return NAN;
  if (x == 0.0f)
    return -INFINITY;
  if (isinf(x))
    return x;
  /* Subnormal positive x: scale up by 2^24 and subtract 24 * ln(2) */
  return logf_normal(f32_to_u32(x * 16777216.0f)) - 16.6355323f;
}

float logf(float x) {
  uint32_t bits = f32_to_u32(x);
  if (__builtin_expect((bits - 0x00800000u) >= 0x7F000000u, 0))
    return logf_slow(x);
  return logf_normal(bits);
}

double pow(double x, double y) {
  if (y == 0.0 || x == 1.0)
    return 1.0;
  if (isnan(x) || isnan(y))
    return (double)NAN;
  if (x > 0.0 && isfinite(x) && isfinite(y)) {
    if (y > 0.0 && y <= 32.0) {
      unsigned int n = (unsigned int)y;
      if ((double)n == y) {
        double base = x;
        double acc = 1.0;
        while (n > 0u) {
          if (n & 1u)
            acc *= base;
          n >>= 1;
          if (n > 0u)
            base *= base;
        }
        return acc;
      }
    }
    return exp(y * log(x));
  }
  double iy = trunc(y);
  int is_int = (iy == y);
  int is_odd = is_int && (fabs(iy) < 9007199254740992.0) && (((long long)iy & 1LL) != 0LL);
  if (x == 0.0) {
    if (y > 0.0)
      return is_odd ? x : 0.0;
    return is_odd ? copysign((double)INFINITY, x) : (double)INFINITY;
  }
  if (isinf(y)) {
    double ax = fabs(x);
    if (ax == 1.0)
      return 1.0;
    if (ax > 1.0)
      return (y > 0.0) ? (double)INFINITY : 0.0;
    return (y > 0.0) ? 0.0 : (double)INFINITY;
  }
  if (isinf(x)) {
    if (x > 0.0)
      return (y > 0.0) ? (double)INFINITY : 0.0;
    double mag = (y > 0.0) ? (double)INFINITY : 0.0;
    return is_odd ? -mag : mag;
  }
  if (!is_int)
    return (double)NAN;
  double res = exp(y * log(-x));
  return is_odd ? -res : res;
}

static inline float powf_uint(float base, unsigned int n) {
  float acc = 1.0f;
  while (n > 0u) {
    if (n & 1u)
      acc *= base;
    n >>= 1;
    if (n > 0u)
      base *= base;
  }
  return acc;
}

static __attribute__((noinline)) float powf_slow(float x, float y) {
  if (y == 0.0f || x == 1.0f)
    return 1.0f;
  if (isnan(x) || isnan(y))
    return NAN;
  float iy = truncf(y);
  int is_int = (iy == y);
  int is_odd = is_int && (fabsf(iy) < 16777216.0f) && (((int32_t)iy & 1) != 0);
  if (x == 0.0f) {
    if (y > 0.0f)
      return is_odd ? x : 0.0f;
    return is_odd ? copysignf(INFINITY, x) : INFINITY;
  }
  if (isinf(y)) {
    float ax = fabsf(x);
    if (ax == 1.0f)
      return 1.0f;
    if (ax > 1.0f)
      return (y > 0.0f) ? INFINITY : 0.0f;
    return (y > 0.0f) ? 0.0f : INFINITY;
  }
  if (isinf(x)) {
    if (x > 0.0f)
      return (y > 0.0f) ? INFINITY : 0.0f;
    float mag = (y > 0.0f) ? INFINITY : 0.0f;
    return is_odd ? -mag : mag;
  }
  if (x < 0.0f) {
    if (!is_int)
      return NAN;
    if (iy > 0.0f && iy <= 32.0f) {
      return powf_uint(x, (unsigned int)iy);
    }
    float res = expf(y * logf(-x));
    return is_odd ? -res : res;
  }
  return expf(y * logf(x));
}

float powf(float x, float y) {
  uint32_t bx = f32_to_u32(x);
  uint32_t ay = f32_to_u32(y) & 0x7FFFFFFFu;
  if (__builtin_expect((bx - 0x00800000u) >= 0x7F000000u || ay >= 0x7F800000u || ay == 0u, 0))
    return powf_slow(x, y);
  if (y > 0.0f && y <= 32.0f) {
    unsigned int n = (unsigned int)y;
    if ((float)n == y)
      return powf_uint(x, n);
  }
  return expf(y * logf(x));
}

static double reduce_pio2_d(double x, int *quad) {
  const double inv_pio2 = 0.63661977236758134308;
  const double pio2_1 = 0x1.921fb54400000p+0;
  const double pio2_2 = 0x1.0b4611a600000p-34;
  const double pio2_3 = 0x1.3198a2e037073p-69;
  double t = x * inv_pio2;
  double qf;
  int q;
  if (fabs(t) < 2147483647.0) {
    q = (int)(t + ((t >= 0.0) ? 0.5 : -0.5));
    qf = (double)q;
  } else {
    qf = floor(t + 0.5);
    q = (int)fmod(qf, 4.0);
  }
  *quad = q & 3;
  return ((x - qf * pio2_1) - qf * pio2_2) - qf * pio2_3;
}

static double sin_poly_d(double r) {
  double r2 = r * r;
  double p = 2.81145725434552076319e-15;    /* +1/17! */
  p = p * r2 - 7.64716373181981647590e-13;  /* -1/15! */
  p = p * r2 + 1.60590438368216145994e-10;  /* +1/13! */
  p = p * r2 - 2.50521083854417187751e-8;   /* -1/11! */
  p = p * r2 + 2.75573192239858906526e-6;   /* +1/9!  */
  p = p * r2 - 1.98412698412698412698e-4;   /* -1/7!  */
  p = p * r2 + 8.33333333333333333333e-3;   /* +1/5!  */
  p = p * r2 - 1.66666666666666666667e-1;   /* -1/3!  */
  return r + r * (r2 * p);
}

static double cos_poly_d(double r) {
  double r2 = r * r;
  double p = 4.77947733238738529744e-14;    /* +1/16! */
  p = p * r2 - 1.14707455977297247139e-11;  /* -1/14! */
  p = p * r2 + 2.08767569878680989792e-9;   /* +1/12! */
  p = p * r2 - 2.75573192239858906526e-7;   /* -1/10! */
  p = p * r2 + 2.48015873015873015873e-5;   /* +1/8!  */
  p = p * r2 - 1.38888888888888888889e-3;   /* -1/6!  */
  p = p * r2 + 4.16666666666666666667e-2;   /* +1/4!  */
  p = p * r2 - 5.00000000000000000000e-1;   /* -1/2!  */
  return 1.0 + r2 * p;
}

double sin(double x) {
  if (!isfinite(x))
    return (double)NAN;
  if (x == 0.0)
    return x;
  int quad = 0;
  double r = reduce_pio2_d(x, &quad);
  switch (quad) {
    case 0: return sin_poly_d(r);
    case 1: return cos_poly_d(r);
    case 2: return -sin_poly_d(r);
    default: return -cos_poly_d(r);
  }
}

double cos(double x) {
  if (!isfinite(x))
    return (double)NAN;
  if (x == 0.0)
    return 1.0;
  int quad = 0;
  double r = reduce_pio2_d(x, &quad);
  switch (quad) {
    case 0: return cos_poly_d(r);
    case 1: return -sin_poly_d(r);
    case 2: return -cos_poly_d(r);
    default: return sin_poly_d(r);
  }
}

double tan(double x) {
  if (!isfinite(x))
    return (double)NAN;
  if (x == 0.0)
    return x;
  int quad = 0;
  double r = reduce_pio2_d(x, &quad);
  double s = sin_poly_d(r);
  double c = cos_poly_d(r);
  return (quad & 1) ? (-c / s) : (s / c);
}

static __attribute__((noinline)) float reduce_pio2_f_slow(float x, int *quad) {
  const float inv_pio2 = 0.63661977f;
  const float pio2_1 = 0x1.920000p+0f;
  const float pio2_2 = 0x1.fb4000p-12f;
  const float pio2_3 = 0x1.4442d2p-24f;
  float qf = floorf(x * inv_pio2 + 0.5f);
  int q = (int)fmodf(qf, 4.0f);
  *quad = q & 3;
  return ((x - qf * pio2_1) - qf * pio2_2) - qf * pio2_3;
}

static inline float reduce_pio2_f(float x, int *quad) {
  const float inv_pio2 = 0.63661977f;
  const float pio2_1 = 0x1.920000p+0f;
  const float pio2_2 = 0x1.fb4000p-12f;
  const float pio2_3 = 0x1.4442d2p-24f;
  float t = x * inv_pio2;
  int q = (int)(t + ((t >= 0.0f) ? 0.5f : -0.5f));
  float qf = (float)q;
  *quad = q & 3;
  return ((x - qf * pio2_1) - qf * pio2_2) - qf * pio2_3;
}

static inline float sin_poly_f(float r) {
  float r2 = r * r;
  float p = 2.75573192e-6f;    /* +1/9! */
  p = p * r2 - 1.98412698e-4f; /* -1/7! */
  p = p * r2 + 8.33333333e-3f; /* +1/5! */
  p = p * r2 - 1.66666667e-1f; /* -1/3! */
  return r + r * (r2 * p);
}

static inline float cos_poly_f(float r) {
  float r2 = r * r;
  float p = 2.48015873e-5f;    /* +1/8! */
  p = p * r2 - 1.38888889e-3f; /* -1/6! */
  p = p * r2 + 4.16666667e-2f; /* +1/4! */
  p = p * r2 - 5.00000000e-1f; /* -1/2! */
  return 1.0f + r2 * p;
}

float sinf(float x) {
  uint32_t ax = f32_to_u32(x) & 0x7FFFFFFFu;
  int quad = 0;
  float r;
  if (__builtin_expect(ax < 0x4B000000u, 1)) {
    if (__builtin_expect(ax == 0u, 0))
      return x;
    r = reduce_pio2_f(x, &quad);
  } else {
    if (ax >= 0x7F800000u)
      return NAN;
    r = reduce_pio2_f_slow(x, &quad);
  }
  float res = (quad & 1) ? cos_poly_f(r) : sin_poly_f(r);
  return (quad & 2) ? -res : res;
}

float cosf(float x) {
  uint32_t ax = f32_to_u32(x) & 0x7FFFFFFFu;
  int quad = 0;
  float r;
  if (__builtin_expect(ax < 0x4B000000u, 1)) {
    r = reduce_pio2_f(x, &quad);
  } else {
    if (ax >= 0x7F800000u)
      return NAN;
    r = reduce_pio2_f_slow(x, &quad);
  }
  quad = (quad + 1) & 3;
  float res = (quad & 1) ? cos_poly_f(r) : sin_poly_f(r);
  return (quad & 2) ? -res : res;
}

float tanf(float x) {
  uint32_t ax = f32_to_u32(x) & 0x7FFFFFFFu;
  int quad = 0;
  float r;
  if (__builtin_expect(ax < 0x4B000000u, 1)) {
    if (__builtin_expect(ax == 0u, 0))
      return x;
    r = reduce_pio2_f(x, &quad);
  } else {
    if (ax >= 0x7F800000u)
      return NAN;
    r = reduce_pio2_f_slow(x, &quad);
  }
  float s = sin_poly_f(r);
  float c = cos_poly_f(r);
  return (quad & 1) ? (-c / s) : (s / c);
}

double atan(double x) {
  const double pi_2 = 1.57079632679489661923;
  const double pi_6 = 0.52359877559829887308;
  const double sq3 = 1.73205080756887729353;
  if (isnan(x))
    return x;
  if (isinf(x))
    return copysign(pi_2, x);
  if (x == 0.0)
    return x;
  int neg = 0;
  if (x < 0.0) {
    x = -x;
    neg = 1;
  }
  int inv = 0;
  if (x > 1.0) {
    x = 1.0 / x;
    inv = 1;
  }
  int shift = 0;
  if (x > 0.26794919243112270647) {
    x = (sq3 * x - 1.0) / (sq3 + x);
    shift = 1;
  }
  double x2 = x * x;
  double p = 4.00000000000000000000e-2;     /* +1/25 */
  p = p * x2 - 4.34782608695652173913e-2;   /* -1/23 */
  p = p * x2 + 4.76190476190476190476e-2;   /* +1/21 */
  p = p * x2 - 5.26315789473684210526e-2;   /* -1/19 */
  p = p * x2 + 5.88235294117647058824e-2;   /* +1/17 */
  p = p * x2 - 6.66666666666666666667e-2;   /* -1/15 */
  p = p * x2 + 7.69230769230769230769e-2;   /* +1/13 */
  p = p * x2 - 9.09090909090909090909e-2;   /* -1/11 */
  p = p * x2 + 1.11111111111111111111e-1;   /* +1/9  */
  p = p * x2 - 1.42857142857142857143e-1;   /* -1/7  */
  p = p * x2 + 2.00000000000000000000e-1;   /* +1/5  */
  p = p * x2 - 3.33333333333333333333e-1;   /* -1/3  */
  double sum = x + x * (x2 * p);
  if (shift)
    sum += pi_6;
  if (inv)
    sum = pi_2 - sum;
  return neg ? -sum : sum;
}

float atanf(float x) {
  const float pi_2 = 1.57079633f;
  const float pi_4 = 0.78539816f;
  if (isnan(x))
    return x;
  if (isinf(x))
    return copysignf(pi_2, x);
  if (x == 0.0f)
    return x;

  int neg = 0;
  if (x < 0.0f) {
    x = -x;
    neg = 1;
  }

  float offset = 0.0f;
  float t;
  if (x <= 0.41421356f) {
    t = x;
  } else if (x <= 2.41421356f) {
    t = (x - 1.0f) / (x + 1.0f);
    offset = pi_4;
  } else {
    t = -1.0f / x;
    offset = pi_2;
  }

  float t2 = t * t;
  float p = -0x1.08455ep-4f;
  p = p * t2 + 0x1.b81030p-4f;
  p = p * t2 - 0x1.242036p-3f;
  p = p * t2 + 0x1.999730p-3f;
  p = p * t2 - 0x1.555554p-2f;
  float sum = offset + (t + t * (t2 * p));
  return neg ? -sum : sum;
}

double atan2(double y, double x) {
  const double pi = 3.14159265358979323846;
  const double pi_2 = 1.57079632679489661923;
  const double pi_4 = 0.78539816339744830962;
  if (isnan(y) || isnan(x))
    return (double)NAN;
  if (isinf(y)) {
    if (isinf(x))
      return copysign((x > 0.0) ? pi_4 : (3.0 * pi_4), y);
    return copysign(pi_2, y);
  }
  if (isinf(x))
    return copysign((x > 0.0) ? 0.0 : pi, y);
  if (x > 0.0)
    return atan(y / x);
  if (x < 0.0)
    return signbit(y) ? (atan(y / x) - pi) : (atan(y / x) + pi);
  if (y > 0.0)
    return pi_2;
  if (y < 0.0)
    return -pi_2;
  return copysign(signbit(x) ? pi : 0.0, y);
}

float atan2f(float y, float x) {
  const float pi = 3.14159265f;
  const float pi_2 = 1.57079633f;
  const float pi_4 = 0.78539816f;
  if (isnan(y) || isnan(x))
    return NAN;
  if (isinf(y)) {
    if (isinf(x))
      return copysignf((x > 0.0f) ? pi_4 : (3.0f * pi_4), y);
    return copysignf(pi_2, y);
  }
  if (isinf(x))
    return copysignf((x > 0.0f) ? 0.0f : pi, y);
  if (x > 0.0f)
    return atanf(y / x);
  if (x < 0.0f)
    return signbit(y) ? (atanf(y / x) - pi) : (atanf(y / x) + pi);
  if (y > 0.0f)
    return pi_2;
  if (y < 0.0f)
    return -pi_2;
  return copysignf(signbit(x) ? pi : 0.0f, y);
}
