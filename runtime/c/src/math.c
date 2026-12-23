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

float fmaf(float x, float y, float z) { return (float)((double)x * (double)y + (double)z); }
double fma(double x, double y, double z) { return x * y + z; }

double fmod(double x, double y) {
  if (isnan(x) || isnan(y) || isinf(x) || y == 0.0)
    return (double)NAN;
  if (isinf(y))
    return x;
  return x - trunc(x / y) * y;
}

float fmodf(float x, float y) { return (float)fmod((double)x, (double)y); }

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

float ldexpf(float x, int exp) { return (float)ldexp((double)x, exp); }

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

float frexpf(float x, int *exp) { return (float)frexp((double)x, exp); }

float sqrtf(float x) {
  if (x != x || x < 0.0f)
    return NAN;
  if (x == 0.0f || x == INFINITY)
    return x;
  double d = (double)x;
  uint64_t b = f64_to_u64(d);
  double g = u64_to_f64((b >> 1) + 0x1FF8000000000000ULL);
  for (int i = 0; i < 6; ++i)
    g = 0.5 * (g + d / g);
  return (float)g;
}

double sqrt(double x) {
  if (x != x || x < 0.0)
    return (double)NAN;
  if (x == 0.0 || x == (double)INFINITY)
    return x;
  uint64_t b = f64_to_u64(x);
  double g = u64_to_f64((b >> 1) + 0x1FF8000000000000ULL);
  for (int i = 0; i < 8; ++i)
    g = 0.5 * (g + x / g);
  return g;
}

double exp(double x) {
  const double ln2 = 0.69314718055994530941723212145818;
  if (isnan(x))
    return x;
  if (x > 709.78)
    return (double)INFINITY;
  if (x < -745.13)
    return 0.0;
  int k = (int)floor(x / ln2 + 0.5);
  double r = x - (double)k * ln2;
  double term = 1.0;
  double sum = 1.0;
  for (int i = 1; i <= 14; ++i) {
    term *= r / (double)i;
    sum += term;
  }
  return ldexp(sum, k);
}

float expf(float x) { return (float)exp((double)x); }

double log(double x) {
  const double ln2 = 0.69314718055994530941723212145818;
  if (isnan(x) || x < 0.0)
    return (double)NAN;
  if (x == 0.0)
    return -(double)INFINITY;
  if (isinf(x))
    return x;
  int e = 0;
  double m = frexp(x, &e);
  if (m < 0.7071067811865475) {
    m *= 2.0;
    --e;
  }
  double t = (m - 1.0) / (m + 1.0);
  double t2 = t * t;
  double term = t;
  double sum = t;
  for (int i = 1; i <= 12; ++i) {
    term *= t2;
    sum += term / (double)(2 * i + 1);
  }
  return 2.0 * sum + (double)e * ln2;
}

float logf(float x) { return (float)log((double)x); }

double pow(double x, double y) {
  if (y == 0.0)
    return 1.0;
  if (isnan(x) || isnan(y))
    return (double)NAN;
  double iy = trunc(y);
  int is_int = (iy == y);
  if (x == 0.0) {
    if (y > 0.0)
      return 0.0;
    return (double)INFINITY;
  }
  if (x < 0.0) {
    if (!is_int)
      return (double)NAN;
    double res = exp(y * log(-x));
    long long n = (long long)iy;
    return (n & 1LL) ? -res : res;
  }
  return exp(y * log(x));
}

float powf(float x, float y) { return (float)pow((double)x, (double)y); }

static double reduce_pi(double x) {
  const double two_pi = 6.283185307179586476925286766559;
  double q = floor(x / two_pi + 0.5);
  return x - q * two_pi;
}

double sin(double x) {
  if (x != x)
    return x;
  x = reduce_pi(x);
  double x2 = x * x;
  double term = x;
  double sum = x;
  for (int i = 1; i <= 11; ++i) {
    term *= -x2 / (double)((2 * i) * (2 * i + 1));
    sum += term;
  }
  return sum;
}

double cos(double x) {
  if (x != x)
    return x;
  x = reduce_pi(x);
  double x2 = x * x;
  double term = 1.0;
  double sum = 1.0;
  for (int i = 1; i <= 11; ++i) {
    term *= -x2 / (double)((2 * i - 1) * (2 * i));
    sum += term;
  }
  return sum;
}

double tan(double x) { return sin(x) / cos(x); }

float sinf(float x) { return (float)sin((double)x); }
float cosf(float x) { return (float)cos((double)x); }
float tanf(float x) { return (float)tan((double)x); }

double atan(double x) {
  const double pi_2 = 1.57079632679489661923;
  if (isnan(x))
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
  while (x > 0.2679491924311227) {
    const double sq3 = 1.73205080756887729353;
    x = (sq3 * x - 1.0) / (sq3 + x);
    ++shift;
  }
  double x2 = x * x;
  double term = x;
  double sum = x;
  for (int i = 1; i <= 9; ++i) {
    term *= -x2;
    sum += term / (double)(2 * i + 1);
  }
  sum += (double)shift * 0.52359877559829887308;
  if (inv)
    sum = pi_2 - sum;
  return neg ? -sum : sum;
}

float atanf(float x) { return (float)atan((double)x); }

double atan2(double y, double x) {
  const double pi = 3.14159265358979323846;
  const double pi_2 = 1.57079632679489661923;
  if (isnan(y) || isnan(x))
    return (double)NAN;
  if (x > 0.0)
    return atan(y / x);
  if (x < 0.0 && y >= 0.0)
    return atan(y / x) + pi;
  if (x < 0.0 && y < 0.0)
    return atan(y / x) - pi;
  if (y > 0.0)
    return pi_2;
  if (y < 0.0)
    return -pi_2;
  return 0.0;
}

float atan2f(float y, float x) { return (float)atan2((double)y, (double)x); }
