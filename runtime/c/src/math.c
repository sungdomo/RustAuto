#include <fenv.h>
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
  uint32_t bits = f32_to_u32(x);
  int exp = (int)((bits >> 23) & 0xFFu) - 127;
  if (exp >= 23)
    return x;
  if (exp < -1)
    return copysignf(0.0f, x);
  float t = truncf(x);
  float diff = fabsf(x - t);
  if (diff >= 0.5f)
    return (bits & 0x80000000u) ? (t - 1.0f) : (t + 1.0f);
  return t;
}

double round(double x) {
  uint64_t bits = f64_to_u64(x);
  int exp = (int)((bits >> 52) & 0x7FFu) - 1023;
  if (exp >= 52)
    return x;
  if (exp < -1)
    return copysign(0.0, x);
  double t = trunc(x);
  double diff = fabs(x - t);
  if (diff >= 0.5)
    return (bits & 0x8000000000000000ULL) ? (t - 1.0) : (t + 1.0);
  return t;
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

/* ---------- Shared IEEE-754 bit-level helpers ---------- */

static uint64_t ieee_unpack_sig(uint64_t abs_bits, int mant_bits, int exp_bias,
                                int *exp_out) {
  uint64_t implicit_bit = 1ULL << mant_bits;
  uint64_t mant_mask = implicit_bit - 1ULL;
  int exp = (int)(abs_bits >> mant_bits);
  uint64_t sig = abs_bits & mant_mask;
  if (exp == 0) {
    if (sig == 0ULL) {
      *exp_out = 1 - exp_bias;
      return 0ULL;
    }
    int shift = __builtin_clzll((unsigned long long)sig) - (63 - mant_bits);
    sig <<= shift;
    exp = 1 - shift;
  } else {
    sig |= implicit_bit;
  }
  *exp_out = exp - exp_bias;
  return sig;
}

/* ---------- IEEE-754 single-rounding fmaf & fma ---------- */

typedef struct {
  uint64_t hi;
  uint64_t lo;
} u128_t;

static int u128_shr_sticky(u128_t *v, int shift) {
  if (shift <= 0)
    return 0;
  if (shift >= 128) {
    int st = (v->hi != 0ULL || v->lo != 0ULL);
    v->hi = 0ULL;
    v->lo = 0ULL;
    return st;
  }
  if (shift >= 64) {
    int s = shift - 64;
    int st = (v->lo != 0ULL);
    if (s > 0) {
      st |= ((v->hi & ((1ULL << s) - 1ULL)) != 0ULL);
      v->lo = v->hi >> s;
    } else {
      v->lo = v->hi;
    }
    v->hi = 0ULL;
    return st;
  }
  int st = ((v->lo & ((1ULL << shift) - 1ULL)) != 0ULL);
  v->lo = (v->lo >> shift) | (v->hi << (64 - shift));
  v->hi >>= shift;
  return st;
}

static void u128_shl1(u128_t *v) {
  v->hi = (v->hi << 1) | (v->lo >> 63);
  v->lo <<= 1;
}

static void u128_add(u128_t *a, u128_t b) {
  uint64_t lo = a->lo + b.lo;
  uint64_t carry = (lo < a->lo) ? 1ULL : 0ULL;
  a->lo = lo;
  a->hi += b.hi + carry;
}

static void u128_sub(u128_t *a, u128_t b, int borrow_in) {
  uint64_t lo = a->lo - b.lo;
  uint64_t borrow = (a->lo < b.lo) ? 1ULL : 0ULL;
  if (borrow_in) {
    if (lo == 0ULL)
      borrow = 1ULL;
    lo -= 1ULL;
  }
  a->lo = lo;
  a->hi -= b.hi + borrow;
}

static int u128_cmp(u128_t a, u128_t b) {
  if (a.hi != b.hi)
    return a.hi < b.hi ? -1 : 1;
  if (a.lo != b.lo)
    return a.lo < b.lo ? -1 : 1;
  return 0;
}

static uint64_t u128_top(u128_t v) { return v.hi; }

static int u128_low_nonzero(u128_t v) { return v.lo != 0ULL; }

static u128_t u128_from_sig(uint64_t sig) {
  /* Shift 24-bit significand so bit 23 lands at bit 125 (bit 61 of hi). */
  u128_t v = {sig << 38, 0ULL};
  return v;
}

static u128_t u128_mul_sig(uint64_t mx, uint64_t my, int *ep) {
  uint64_t prod = mx * my;
  if (prod & (1ULL << 47)) {
    ++(*ep);
  } else {
    prod <<= 1;
  }
  /* Place product MSB (bit 47) at bit 125 (bit 61 of hi). */
  u128_t vp = {prod << 14, 0ULL};
  return vp;
}

typedef struct {
  uint64_t w2;
  uint64_t w1;
  uint64_t w0;
} u192_t;

static void mul64x64(uint64_t a, uint64_t b, uint64_t *hi, uint64_t *lo) {
  uint64_t a_lo = a & 0xFFFFFFFFULL;
  uint64_t a_hi = a >> 32;
  uint64_t b_lo = b & 0xFFFFFFFFULL;
  uint64_t b_hi = b >> 32;

  uint64_t p00 = a_lo * b_lo;
  uint64_t p01 = a_lo * b_hi;
  uint64_t p10 = a_hi * b_lo;
  uint64_t p11 = a_hi * b_hi;

  uint64_t mid = (p00 >> 32) + (p01 & 0xFFFFFFFFULL) + (p10 & 0xFFFFFFFFULL);
  *lo = (p00 & 0xFFFFFFFFULL) | (mid << 32);
  *hi = p11 + (p01 >> 32) + (p10 >> 32) + (mid >> 32);
}

static int u192_shr_sticky(u192_t *v, int shift) {
  if (shift <= 0)
    return 0;
  if (shift >= 192) {
    int st = (v->w2 != 0ULL || v->w1 != 0ULL || v->w0 != 0ULL);
    v->w2 = 0ULL;
    v->w1 = 0ULL;
    v->w0 = 0ULL;
    return st;
  }
  int st = 0;
  while (shift >= 64) {
    st |= (v->w0 != 0ULL);
    v->w0 = v->w1;
    v->w1 = v->w2;
    v->w2 = 0ULL;
    shift -= 64;
  }
  if (shift > 0) {
    st |= ((v->w0 & ((1ULL << shift) - 1ULL)) != 0ULL);
    v->w0 = (v->w0 >> shift) | (v->w1 << (64 - shift));
    v->w1 = (v->w1 >> shift) | (v->w2 << (64 - shift));
    v->w2 >>= shift;
  }
  return st;
}

static void u192_shl1(u192_t *v) {
  v->w2 = (v->w2 << 1) | (v->w1 >> 63);
  v->w1 = (v->w1 << 1) | (v->w0 >> 63);
  v->w0 <<= 1;
}

static void u192_add(u192_t *a, u192_t b) {
  uint64_t s0 = a->w0 + b.w0;
  uint64_t c0 = (s0 < a->w0) ? 1ULL : 0ULL;
  uint64_t s1 = a->w1 + b.w1;
  uint64_t c1 = (s1 < a->w1) ? 1ULL : 0ULL;
  uint64_t s1c = s1 + c0;
  if (s1c < s1)
    c1 = 1ULL;
  a->w0 = s0;
  a->w1 = s1c;
  a->w2 = a->w2 + b.w2 + c1;
}

static void u192_sub(u192_t *a, u192_t b, int borrow_in) {
  uint64_t d0 = a->w0 - b.w0;
  uint64_t b0 = (a->w0 < b.w0) ? 1ULL : 0ULL;
  if (borrow_in) {
    if (d0 == 0ULL)
      b0 = 1ULL;
    d0 -= 1ULL;
  }
  uint64_t d1 = a->w1 - b.w1;
  uint64_t b1 = (a->w1 < b.w1) ? 1ULL : 0ULL;
  if (b0) {
    if (d1 == 0ULL)
      b1 = 1ULL;
    d1 -= 1ULL;
  }
  a->w0 = d0;
  a->w1 = d1;
  a->w2 = a->w2 - b.w2 - b1;
}

static int u192_cmp(u192_t a, u192_t b) {
  if (a.w2 != b.w2)
    return a.w2 < b.w2 ? -1 : 1;
  if (a.w1 != b.w1)
    return a.w1 < b.w1 ? -1 : 1;
  if (a.w0 != b.w0)
    return a.w0 < b.w0 ? -1 : 1;
  return 0;
}

static uint64_t u192_top(u192_t v) { return v.w2; }

static int u192_low_nonzero(u192_t v) { return v.w1 != 0ULL || v.w0 != 0ULL; }

static u192_t u192_from_sig(uint64_t sig) {
  /* Shift 53-bit significand so bit 52 lands at bit 190 (bit 62 of w2). */
  u192_t v = {sig << 10, 0ULL, 0ULL};
  return v;
}

static u192_t u192_mul_sig(uint64_t mx, uint64_t my, int *ep) {
  uint64_t phi, plo;
  mul64x64(mx, my, &phi, &plo);
  /* Product has bit 105 (bit 41 of phi) or bit 104 (bit 40 of phi) set. */
  if (phi & (1ULL << 41)) {
    ++(*ep);
  } else {
    phi = (phi << 1) | (plo >> 63);
    plo <<= 1;
  }
  /* Shift left by 85 so bit 105 lands at bit 190 (bit 62 of w2):
   * w2 = (phi << 21) | (plo >> 43), w1 = plo << 21, w0 = 0. */
  u192_t vp = {(phi << 21) | (plo >> 43), plo << 21, 0ULL};
  return vp;
}

#define DEFINE_IEEE_FMA(NAME, ROUND_NAME, FLOAT_T, UINT_T, TO_BITS, FROM_BITS, \
                        WIDE_T, WIDEPFX, MANT_BITS, EXP_BIAS, MSB_BIT,         \
                        SIGN_BIT, ABS_MASK, INF_BITS)                          \
  static FLOAT_T ROUND_NAME(UINT_T sign, int exp, WIDE_T v, int sticky) {      \
    const int exp_min = 1 - (EXP_BIAS);                                        \
    const int top_mant_shift = (MSB_BIT) - (MANT_BITS);                        \
    const int top_guard_shift = top_mant_shift - 1;                            \
    const UINT_T implicit_bit = (UINT_T)1 << (MANT_BITS);                      \
    const UINT_T mant_mask = implicit_bit - (UINT_T)1;                         \
    if (exp > (EXP_BIAS))                                                      \
      return FROM_BITS(sign | (INF_BITS));                                     \
    int is_subnormal = 0;                                                      \
    if (exp < exp_min) {                                                       \
      int shift = exp_min - exp;                                               \
      if (shift > (MANT_BITS) + 2)                                             \
        return FROM_BITS(sign);                                                \
      sticky |= WIDEPFX##_shr_sticky(&v, shift);                               \
      is_subnormal = 1;                                                        \
    }                                                                          \
    uint64_t top = WIDEPFX##_top(v);                                           \
    UINT_T mant = (UINT_T)(top >> top_mant_shift);                             \
    UINT_T guard = (UINT_T)((top >> top_guard_shift) & 1ULL);                  \
    int st = sticky ||                                                         \
             ((top & ((1ULL << top_guard_shift) - 1ULL)) != 0ULL) ||           \
             WIDEPFX##_low_nonzero(v);                                         \
    if (guard && (st || (mant & (UINT_T)1)))                                   \
      ++mant;                                                                  \
    if (is_subnormal) {                                                        \
      if (mant >= implicit_bit)                                                \
        return FROM_BITS(sign | implicit_bit);                                 \
      return FROM_BITS(sign | mant);                                           \
    }                                                                          \
    if (mant >= (implicit_bit << 1)) {                                         \
      mant >>= 1;                                                              \
      ++exp;                                                                   \
      if (exp > (EXP_BIAS))                                                    \
        return FROM_BITS(sign | (INF_BITS));                                   \
    }                                                                          \
    return FROM_BITS(sign | ((UINT_T)(exp + (EXP_BIAS)) << (MANT_BITS)) |      \
                     (mant & mant_mask));                                      \
  }                                                                            \
                                                                               \
  FLOAT_T NAME(FLOAT_T x, FLOAT_T y, FLOAT_T z) {                              \
    UINT_T ux = TO_BITS(x);                                                    \
    UINT_T uy = TO_BITS(y);                                                    \
    UINT_T uz = TO_BITS(z);                                                    \
    UINT_T sx = ux & (SIGN_BIT);                                               \
    UINT_T sy = uy & (SIGN_BIT);                                               \
    UINT_T sz = uz & (SIGN_BIT);                                               \
    UINT_T ax = ux & (ABS_MASK);                                               \
    UINT_T ay = uy & (ABS_MASK);                                               \
    UINT_T az = uz & (ABS_MASK);                                               \
    UINT_T sp = sx ^ sy;                                                       \
                                                                               \
    if (ax > (INF_BITS) || ay > (INF_BITS) || az > (INF_BITS))                 \
      return (FLOAT_T)NAN;                                                     \
    if (ax == (INF_BITS) || ay == (INF_BITS)) {                                \
      if (ax == (UINT_T)0 || ay == (UINT_T)0)                                  \
        return (FLOAT_T)NAN;                                                   \
      if (az == (INF_BITS) && sp != sz)                                        \
        return (FLOAT_T)NAN;                                                   \
      return FROM_BITS(sp | (INF_BITS));                                       \
    }                                                                          \
    if (az == (INF_BITS))                                                      \
      return z;                                                                \
    if (ax == (UINT_T)0 || ay == (UINT_T)0) {                                  \
      if (az == (UINT_T)0)                                                     \
        return FROM_BITS(sp & sz);                                             \
      return z;                                                                \
    }                                                                          \
                                                                               \
    int ex, ey;                                                                \
    uint64_t mx = ieee_unpack_sig((uint64_t)ax, (MANT_BITS), (EXP_BIAS), &ex); \
    uint64_t my = ieee_unpack_sig((uint64_t)ay, (MANT_BITS), (EXP_BIAS), &ey); \
    int ep = ex + ey;                                                          \
    WIDE_T vp = WIDEPFX##_mul_sig(mx, my, &ep);                                \
                                                                               \
    if (az == (UINT_T)0)                                                       \
      return ROUND_NAME(sp, ep, vp, 0);                                        \
                                                                               \
    int ez;                                                                    \
    uint64_t mz = ieee_unpack_sig((uint64_t)az, (MANT_BITS), (EXP_BIAS), &ez); \
    WIDE_T vz = WIDEPFX##_from_sig(mz);                                        \
                                                                               \
    int er;                                                                    \
    int sticky = 0;                                                            \
    if (ep >= ez) {                                                            \
      er = ep;                                                                 \
      sticky = WIDEPFX##_shr_sticky(&vz, ep - ez);                             \
    } else {                                                                   \
      er = ez;                                                                 \
      sticky = WIDEPFX##_shr_sticky(&vp, ez - ep);                             \
    }                                                                          \
                                                                               \
    UINT_T sr;                                                                 \
    WIDE_T vr;                                                                 \
    if (sp == sz) {                                                            \
      sr = sp;                                                                 \
      vr = vp;                                                                 \
      WIDEPFX##_add(&vr, vz);                                                  \
      if (WIDEPFX##_top(vr) & (1ULL << ((MSB_BIT) + 1))) {                     \
        sticky |= WIDEPFX##_shr_sticky(&vr, 1);                                \
        ++er;                                                                  \
      }                                                                        \
    } else {                                                                   \
      int cmp = WIDEPFX##_cmp(vp, vz);                                         \
      if (cmp == 0 && sticky == 0)                                             \
        return (FLOAT_T)0;                                                     \
      if (cmp > 0) {                                                           \
        sr = sp;                                                               \
        vr = vp;                                                               \
        int sub_sticky = (ep >= ez) ? sticky : 0;                              \
        WIDEPFX##_sub(&vr, vz, sub_sticky);                                    \
      } else {                                                                 \
        sr = sz;                                                               \
        vr = vz;                                                               \
        int sub_sticky = (ez > ep) ? sticky : 0;                               \
        WIDEPFX##_sub(&vr, vp, sub_sticky);                                    \
      }                                                                        \
      while ((WIDEPFX##_top(vr) & (1ULL << (MSB_BIT))) == 0ULL) {              \
        WIDEPFX##_shl1(&vr);                                                   \
        --er;                                                                  \
      }                                                                        \
    }                                                                          \
    return ROUND_NAME(sr, er, vr, sticky);                                     \
  }

DEFINE_IEEE_FMA(fmaf, fmaf_round, float, uint32_t, f32_to_u32, u32_to_f32,
                u128_t, u128, 23, 127, 61, 0x80000000u, 0x7FFFFFFFu,
                0x7F800000u)

DEFINE_IEEE_FMA(fma, fma_round, double, uint64_t, f64_to_u64, u64_to_f64,
                u192_t, u192, 52, 1023, 62, 0x8000000000000000ULL,
                0x7FFFFFFFFFFFFFFFULL, 0x7FF0000000000000ULL)

#undef DEFINE_IEEE_FMA

static uint64_t fmod_bits_f64(uint64_t ux, uint64_t uy) {
  const uint64_t implicit_bit = 0x0010000000000000ULL;
  const uint64_t mant_mask = 0x000FFFFFFFFFFFFFULL;
  const uint64_t inf_bits = 0x7FF0000000000000ULL;
  const uint64_t sign_bit = 0x8000000000000000ULL;
  const uint64_t abs_mask = 0x7FFFFFFFFFFFFFFFULL;

  uint64_t sx = ux & sign_bit;
  uint64_t ax = ux & abs_mask;
  uint64_t ay = uy & abs_mask;

  if (ay == 0ULL || ax >= inf_bits || ay > inf_bits)
    return f64_to_u64((double)NAN);
  if (ax <= ay) {
    if (ax == ay)
      return sx;
    return ux;
  }

  int ex, ey;
  uint64_t ix = ieee_unpack_sig(ax, 52, 0, &ex);
  uint64_t iy = ieee_unpack_sig(ay, 52, 0, &ey);

  int n = ex - ey;
  if (iy == implicit_bit) {
    if (n >= 52)
      return sx;
    ix = (ix << n) & mant_mask;
    if (ix == 0ULL)
      return sx;
  } else {
    if (ix >= iy)
      ix -= iy;
    if (ix == 0ULL)
      return sx;
    if (n > 0) {
      /*
       * Precompute a 16-bit reciprocal of iy using a single 32-bit division
       * so freestanding 32-bit targets never pull in __udivdi3/__umoddi3.
       * Since y_top * 2^37 > iy and inv < 2^32 / y_top, q never overestimates
       * floor(ix / iy) and underestimates by at most 1 (error < 39/32 < 2).
       */
      uint32_t y_top = (uint32_t)(iy >> 37) + 1u;
      uint32_t inv = 0xFFFFFFFFu / y_top;
      while (n >= 11) {
        ix <<= 11;
        n -= 11;
        uint32_t x_top = (uint32_t)(ix >> 48);
        uint64_t q = ((uint64_t)x_top * (uint64_t)inv) >> 21;
        ix -= q * iy;
        if (ix >= iy)
          ix -= iy;
        if (ix == 0ULL)
          return sx;
      }
      if (n > 0) {
        ix <<= n;
        uint32_t x_top = (uint32_t)(ix >> 48);
        uint64_t q = ((uint64_t)x_top * (uint64_t)inv) >> 21;
        ix -= q * iy;
        if (ix >= iy)
          ix -= iy;
        if (ix == 0ULL)
          return sx;
      }
    }
  }

  int shift = __builtin_clzll((unsigned long long)ix) - 11;
  ix <<= shift;
  ey -= shift;
  if (ey >= 1)
    return sx | ((uint64_t)ey << 52) | (ix & mant_mask);
  ix >>= (1 - ey);
  return sx | ix;
}

static uint32_t fmod_bits_f32(uint32_t ux, uint32_t uy) {
  const uint32_t implicit_bit = 0x00800000u;
  const uint32_t mant_mask = 0x007FFFFFu;
  const uint32_t inf_bits = 0x7F800000u;
  const uint32_t sign_bit = 0x80000000u;
  const uint32_t abs_mask = 0x7FFFFFFFu;

  uint32_t sx = ux & sign_bit;
  uint32_t ax = ux & abs_mask;
  uint32_t ay = uy & abs_mask;

  if (ay == 0u || ax >= inf_bits || ay > inf_bits)
    return f32_to_u32(NAN);
  if (ax <= ay) {
    if (ax == ay)
      return sx;
    return ux;
  }

  int ex = (int)(ax >> 23);
  uint32_t ix = ax & mant_mask;
  if (ex == 0) {
    int shift = __builtin_clz((unsigned int)ix) - 8;
    ix <<= shift;
    ex = 1 - shift;
  } else {
    ix |= implicit_bit;
  }

  int ey = (int)(ay >> 23);
  uint32_t iy = ay & mant_mask;
  if (ey == 0) {
    int shift = __builtin_clz((unsigned int)iy) - 8;
    iy <<= shift;
    ey = 1 - shift;
  } else {
    iy |= implicit_bit;
  }

  int n = ex - ey;
  if (iy == implicit_bit) {
    if (n >= 23)
      return sx;
    ix = (ix << n) & mant_mask;
    if (ix == 0u)
      return sx;
  } else {
    if (ix >= iy)
      ix -= iy;
    if (ix == 0u)
      return sx;
    if (n > 0) {
      /*
       * Precompute a reciprocal of iy in pure 32-bit arithmetic (x_top * inv
       * <= 4095 * 1048320 < 2^32) so the reduction loop uses only shifts,
       * multiplies, and subtracts with zero divisions inside the loop.
       */
      uint32_t y_top = (iy >> 11) + 1u;
      uint32_t inv = 0xFFFFFFFFu / y_top;
      while (n >= 8) {
        ix <<= 8;
        n -= 8;
        uint32_t x_top = ix >> 20;
        uint32_t q = (x_top * inv) >> 23;
        ix -= q * iy;
        if (ix >= iy)
          ix -= iy;
        if (ix == 0u)
          return sx;
      }
      if (n > 0) {
        ix <<= n;
        uint32_t x_top = ix >> 20;
        uint32_t q = (x_top * inv) >> 23;
        ix -= q * iy;
        if (ix >= iy)
          ix -= iy;
        if (ix == 0u)
          return sx;
      }
    }
  }

  int shift = __builtin_clz((unsigned int)ix) - 8;
  ix <<= shift;
  ey -= shift;
  if (ey >= 1)
    return sx | ((uint32_t)ey << 23) | (ix & mant_mask);
  ix >>= (1 - ey);
  return sx | ix;
}

double fmod(double x, double y) {
  return u64_to_f64(fmod_bits_f64(f64_to_u64(x), f64_to_u64(y)));
}

float fmodf(float x, float y) {
  return u32_to_f32(fmod_bits_f32(f32_to_u32(x), f32_to_u32(y)));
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
  float sr = sx * sy;
  sr = 0.5f * (sr + sx / sr);
  return sr * 0.000244140625f; /* 2^-12 */
}

float sqrtf(float x) {
  uint32_t b = f32_to_u32(x);
  if (__builtin_expect((b - 0x00800000u) >= 0x7F000000u, 0))
    return sqrtf_slow(x);

  float y = u32_to_f32(0x5F375A86u - (b >> 1));
  float h = 1.0f - (x * y) * y;
  y = y + (y * h) * (0.5f + 0.375f * h);
  y = y * (1.5f - (0.5f * x * y) * y);
  float r = x * y;
  return 0.5f * (r + x / r);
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

/* ---------- Expanded C11 math functions ---------- */

double modf(double x, double *iptr) {
  if (isnan(x)) {
    if (iptr)
      *iptr = x;
    return x;
  }
  if (isinf(x)) {
    if (iptr)
      *iptr = x;
    return copysign(0.0, x);
  }
  double t = trunc(x);
  if (iptr)
    *iptr = t;
  double f = x - t;
  return (f == 0.0) ? copysign(0.0, x) : f;
}

float modff(float x, float *iptr) {
  if (isnan(x)) {
    if (iptr)
      *iptr = x;
    return x;
  }
  if (isinf(x)) {
    if (iptr)
      *iptr = x;
    return copysignf(0.0f, x);
  }
  float t = truncf(x);
  if (iptr)
    *iptr = t;
  float f = x - t;
  return (f == 0.0f) ? copysignf(0.0f, x) : f;
}

double hypot(double x, double y) {
  if (isinf(x) || isinf(y))
    return (double)INFINITY;
  if (isnan(x) || isnan(y))
    return (double)NAN;
  double ax = fabs(x);
  double ay = fabs(y);
  if (ax < ay) {
    double tmp = ax;
    ax = ay;
    ay = tmp;
  }
  if (ax == 0.0)
    return 0.0;
  int scale = 0;
  if (ax > 0x1.0p500) {
    ax = ldexp(ax, -600);
    ay = ldexp(ay, -600);
    scale = 600;
  } else if (ax < 0x1.0p-500) {
    ax = ldexp(ax, 600);
    ay = ldexp(ay, 600);
    scale = -600;
  }
  double r = sqrt(ax * ax + ay * ay);
  return scale ? ldexp(r, scale) : r;
}

float hypotf(float x, float y) {
  if (isinf(x) || isinf(y))
    return INFINITY;
  if (isnan(x) || isnan(y))
    return NAN;
  float ax = fabsf(x);
  float ay = fabsf(y);
  if (ax < ay) {
    float tmp = ax;
    ax = ay;
    ay = tmp;
  }
  if (ax == 0.0f)
    return 0.0f;
  int scale = 0;
  if (ax > 0x1.0p60f) {
    ax = ldexpf(ax, -70);
    ay = ldexpf(ay, -70);
    scale = 70;
  } else if (ax < 0x1.0p-60f) {
    ax = ldexpf(ax, 70);
    ay = ldexpf(ay, 70);
    scale = -70;
  }
  float r = sqrtf(ax * ax + ay * ay);
  return scale ? ldexpf(r, scale) : r;
}

double exp2(double x) {
  const double ln2 = 0.69314718055994530942;
  if (isnan(x))
    return x;
  if (x >= 1024.0)
    return (double)INFINITY;
  if (x <= -1075.0)
    return 0.0;
  double kf = floor(x + 0.5);
  int k = (int)kf;
  double r = x - kf;
  double p = (r == 0.0) ? 1.0 : exp(r * ln2);
  return ldexp(p, k);
}

float exp2f(float x) {
  const float ln2 = 0.69314718f;
  if (isnan(x))
    return x;
  if (x >= 128.0f)
    return INFINITY;
  if (x <= -150.0f)
    return 0.0f;
  float kf = floorf(x + 0.5f);
  int k = (int)kf;
  float r = x - kf;
  float p = (r == 0.0f) ? 1.0f : expf(r * ln2);
  return ldexpf(p, k);
}

double log2(double x) {
  const double inv_ln2 = 1.44269504088896340736;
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
  if (m == 1.0)
    return (double)e;
  return log(m) * inv_ln2 + (double)e;
}

float log2f(float x) {
  const float inv_ln2 = 1.44269504f;
  if (isnan(x) || x < 0.0f)
    return NAN;
  if (x == 0.0f)
    return -INFINITY;
  if (isinf(x))
    return x;
  int e = 0;
  float m = frexpf(x, &e);
  if (m < 0.70710678f) {
    m *= 2.0f;
    --e;
  }
  if (m == 1.0f)
    return (float)e;
  return logf(m) * inv_ln2 + (float)e;
}

double log10(double x) {
  const double log10_e = 0.43429448190325182765;
  const double log10_2_hi = 0x1.3441350000000p-2;
  const double log10_2_lo = 0x1.3ef3fde623e25p-31;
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
  double ef = (double)e;
  return (log(m) * log10_e + ef * log10_2_lo) + ef * log10_2_hi;
}

float log10f(float x) {
  const float log10_e = 0.43429448f;
  const float log10_2 = 0.30103000f;
  if (isnan(x) || x < 0.0f)
    return NAN;
  if (x == 0.0f)
    return -INFINITY;
  if (isinf(x))
    return x;
  int e = 0;
  float m = frexpf(x, &e);
  if (m < 0.70710678f) {
    m *= 2.0f;
    --e;
  }
  return logf(m) * log10_e + (float)e * log10_2;
}

double asin(double x) {
  const double pi_2 = 1.57079632679489661923;
  if (isnan(x) || fabs(x) > 1.0)
    return (double)NAN;
  if (x == 0.0)
    return x;
  double ax = fabs(x);
  double res;
  if (ax <= 0.5) {
    res = atan(ax / sqrt(1.0 - ax * ax));
  } else {
    res = pi_2 - 2.0 * atan(sqrt((1.0 - ax) / (1.0 + ax)));
  }
  return copysign(res, x);
}

float asinf(float x) {
  const float pi_2 = 1.57079633f;
  if (isnan(x) || fabsf(x) > 1.0f)
    return NAN;
  if (x == 0.0f)
    return x;
  float ax = fabsf(x);
  float res;
  if (ax <= 0.5f) {
    res = atanf(ax / sqrtf(1.0f - ax * ax));
  } else {
    res = pi_2 - 2.0f * atanf(sqrtf((1.0f - ax) / (1.0f + ax)));
  }
  return copysignf(res, x);
}

double acos(double x) {
  const double pi = 3.14159265358979323846;
  const double pi_2 = 1.57079632679489661923;
  if (isnan(x) || fabs(x) > 1.0)
    return (double)NAN;
  if (x == 1.0)
    return 0.0;
  if (x == -1.0)
    return pi;
  if (fabs(x) <= 0.5)
    return pi_2 - asin(x);
  if (x > 0.5)
    return 2.0 * atan(sqrt((1.0 - x) / (1.0 + x)));
  return pi - 2.0 * atan(sqrt((1.0 + x) / (1.0 - x)));
}

float acosf(float x) {
  const float pi = 3.14159265f;
  const float pi_2 = 1.57079633f;
  if (isnan(x) || fabsf(x) > 1.0f)
    return NAN;
  if (x == 1.0f)
    return 0.0f;
  if (x == -1.0f)
    return pi;
  if (fabsf(x) <= 0.5f)
    return pi_2 - asinf(x);
  if (x > 0.5f)
    return 2.0f * atanf(sqrtf((1.0f - x) / (1.0f + x)));
  return pi - 2.0f * atanf(sqrtf((1.0f + x) / (1.0f - x)));
}

static double expm1_small_d(double x) {
  /* Accurate exp(x) - 1 for |x| <= 0.5. */
  double p = 7.64716373181981647590e-13;    /* 1/15! */
  p = p * x + 1.14707455977297247139e-11;   /* 1/14! */
  p = p * x + 1.60590438368216145994e-10;   /* 1/13! */
  p = p * x + 2.08767569878680989792e-9;    /* 1/12! */
  p = p * x + 2.50521083854417187751e-8;    /* 1/11! */
  p = p * x + 2.75573192239858906526e-7;    /* 1/10! */
  p = p * x + 2.75573192239858906526e-6;    /* 1/9!  */
  p = p * x + 2.48015873015873015873e-5;    /* 1/8!  */
  p = p * x + 1.98412698412698412698e-4;    /* 1/7!  */
  p = p * x + 1.38888888888888888889e-3;    /* 1/6!  */
  p = p * x + 8.33333333333333333333e-3;    /* 1/5!  */
  p = p * x + 4.16666666666666666667e-2;    /* 1/4!  */
  p = p * x + 1.66666666666666666667e-1;    /* 1/3!  */
  p = p * x + 5.00000000000000000000e-1;    /* 1/2!  */
  return x + x * x * p;
}

static float expm1_small_f(float x) {
  /* Accurate expf(x) - 1 for |x| <= 0.5f. */
  float p = 2.75573192e-6f;   /* 1/9! */
  p = p * x + 2.48015873e-5f; /* 1/8! */
  p = p * x + 1.98412698e-4f; /* 1/7! */
  p = p * x + 1.38888889e-3f; /* 1/6! */
  p = p * x + 8.33333333e-3f; /* 1/5! */
  p = p * x + 4.16666667e-2f; /* 1/4! */
  p = p * x + 1.66666667e-1f; /* 1/3! */
  p = p * x + 5.00000000e-1f; /* 1/2! */
  return x + x * x * p;
}

double sinh(double x) {
  const double ln2 = 0.69314718055994530942;
  if (isnan(x) || isinf(x) || x == 0.0)
    return x;
  double ax = fabs(x);
  double res;
  if (ax <= 0.5) {
    double t = expm1_small_d(ax);
    res = 0.5 * (t + t / (t + 1.0));
  } else if (ax < 22.0) {
    double e = exp(ax);
    res = 0.5 * (e - 1.0 / e);
  } else if (ax < 709.782712893384) {
    res = 0.5 * exp(ax);
  } else if (ax <= 710.4758600739439) {
    res = exp(ax - ln2);
  } else {
    res = (double)INFINITY;
  }
  return copysign(res, x);
}

float sinhf(float x) {
  const float ln2 = 0.69314718f;
  if (isnan(x) || isinf(x) || x == 0.0f)
    return x;
  float ax = fabsf(x);
  float res;
  if (ax <= 0.5f) {
    float t = expm1_small_f(ax);
    res = 0.5f * (t + t / (t + 1.0f));
  } else if (ax < 9.0f) {
    float e = expf(ax);
    res = 0.5f * (e - 1.0f / e);
  } else if (ax < 88.722839f) {
    res = 0.5f * expf(ax);
  } else if (ax <= 89.415986f) {
    res = expf(ax - ln2);
  } else {
    res = INFINITY;
  }
  return copysignf(res, x);
}

double cosh(double x) {
  const double ln2 = 0.69314718055994530942;
  if (isnan(x))
    return x;
  if (isinf(x))
    return (double)INFINITY;
  double ax = fabs(x);
  if (ax == 0.0)
    return 1.0;
  if (ax < 22.0) {
    double e = exp(ax);
    return 0.5 * (e + 1.0 / e);
  }
  if (ax < 709.782712893384)
    return 0.5 * exp(ax);
  if (ax <= 710.4758600739439)
    return exp(ax - ln2);
  return (double)INFINITY;
}

float coshf(float x) {
  const float ln2 = 0.69314718f;
  if (isnan(x))
    return x;
  if (isinf(x))
    return INFINITY;
  float ax = fabsf(x);
  if (ax == 0.0f)
    return 1.0f;
  if (ax < 9.0f) {
    float e = expf(ax);
    return 0.5f * (e + 1.0f / e);
  }
  if (ax < 88.722839f)
    return 0.5f * expf(ax);
  if (ax <= 89.415986f)
    return expf(ax - ln2);
  return INFINITY;
}

double tanh(double x) {
  if (isnan(x) || x == 0.0)
    return x;
  if (isinf(x))
    return copysign(1.0, x);
  double ax = fabs(x);
  double res;
  if (ax >= 20.0) {
    res = 1.0;
  } else if (ax <= 0.25) {
    double t = expm1_small_d(2.0 * ax);
    res = t / (t + 2.0);
  } else {
    double e = exp(2.0 * ax);
    res = (e - 1.0) / (e + 1.0);
  }
  return copysign(res, x);
}

float tanhf(float x) {
  if (isnan(x) || x == 0.0f)
    return x;
  if (isinf(x))
    return copysignf(1.0f, x);
  float ax = fabsf(x);
  float res;
  if (ax >= 10.0f) {
    res = 1.0f;
  } else if (ax <= 0.25f) {
    float t = expm1_small_f(2.0f * ax);
    res = t / (t + 2.0f);
  } else {
    float e = expf(2.0f * ax);
    res = (e - 1.0f) / (e + 1.0f);
  }
  return copysignf(res, x);
}

/* ---------- C99 libm extensions ---------- */

double cbrt(double x) {
  if (isnan(x) || isinf(x) || x == 0.0)
    return x;
  double ax = fabs(x);
  int e = 0;
  double m = frexp(ax, &e);
  int q = e / 3;
  int r = e % 3;
  if (r < 0) {
    r += 3;
    --q;
  }
  if (r == 1)
    m *= 2.0;
  else if (r == 2)
    m *= 4.0;

  /* Initial guess on [0.5, 4.0) followed by Halley's cubic-convergence steps. */
  double y = 0.65 + 0.35 * m;
  for (int i = 0; i < 5; ++i) {
    double y3 = y * y * y;
    y = y * (y3 + 2.0 * m) / (2.0 * y3 + m);
  }
  return copysign(ldexp(y, q), x);
}

float cbrtf(float x) {
  if (isnan(x) || isinf(x) || x == 0.0f)
    return x;
  float ax = fabsf(x);
  int e = 0;
  float m = frexpf(ax, &e);
  int q = e / 3;
  int r = e % 3;
  if (r < 0) {
    r += 3;
    --q;
  }
  if (r == 1)
    m *= 2.0f;
  else if (r == 2)
    m *= 4.0f;

  float y = 0.65f + 0.35f * m;
  for (int i = 0; i < 4; ++i) {
    float y3 = y * y * y;
    y = y * (y3 + 2.0f * m) / (2.0f * y3 + m);
  }
  return copysignf(ldexpf(y, q), x);
}

double expm1(double x) {
  if (isnan(x) || x == 0.0)
    return x;
  if (isinf(x))
    return (x > 0.0) ? x : -1.0;
  if (x > 709.782712893384)
    return (double)INFINITY;
  if (x < -37.5)
    return -1.0;
  if (fabs(x) <= 0.5)
    return expm1_small_d(x);
  return exp(x) - 1.0;
}

float expm1f(float x) {
  if (isnan(x) || x == 0.0f)
    return x;
  if (isinf(x))
    return (x > 0.0f) ? x : -1.0f;
  if (x > 88.722839f)
    return INFINITY;
  if (x < -18.0f)
    return -1.0f;
  if (fabsf(x) <= 0.5f)
    return expm1_small_f(x);
  return expf(x) - 1.0f;
}

double log1p(double x) {
  if (isnan(x) || x < -1.0)
    return (double)NAN;
  if (x == -1.0)
    return -(double)INFINITY;
  if (isinf(x) || x == 0.0)
    return x;
  if (fabs(x) <= 0.25) {
    double t = x / (2.0 + x);
    double t2 = t * t;
    double p = 5.26315789473684210526e-2;   /* 1/19 */
    p = p * t2 + 5.88235294117647058824e-2; /* 1/17 */
    p = p * t2 + 6.66666666666666666667e-2; /* 1/15 */
    p = p * t2 + 7.69230769230769230769e-2; /* 1/13 */
    p = p * t2 + 9.09090909090909090909e-2; /* 1/11 */
    p = p * t2 + 1.11111111111111111111e-1; /* 1/9  */
    p = p * t2 + 1.42857142857142857143e-1; /* 1/7  */
    p = p * t2 + 2.00000000000000000000e-1; /* 1/5  */
    p = p * t2 + 3.33333333333333333333e-1; /* 1/3  */
    return 2.0 * (t + t * (t2 * p));
  }
  return log(1.0 + x);
}

float log1pf(float x) {
  if (isnan(x) || x < -1.0f)
    return NAN;
  if (x == -1.0f)
    return -INFINITY;
  if (isinf(x) || x == 0.0f)
    return x;
  if (fabsf(x) <= 0.25f) {
    float t = x / (2.0f + x);
    float t2 = t * t;
    float p = 1.11111111e-1f;   /* 1/9 */
    p = p * t2 + 1.42857143e-1f; /* 1/7 */
    p = p * t2 + 2.00000000e-1f; /* 1/5 */
    p = p * t2 + 3.33333333e-1f; /* 1/3 */
    return 2.0f * (t + t * (t2 * p));
  }
  return logf(1.0f + x);
}

double asinh(double x) {
  const double ln2 = 0.69314718055994530942;
  if (isnan(x) || isinf(x) || x == 0.0)
    return x;
  double ax = fabs(x);
  double res;
  if (ax < 0x1.0p-28) {
    res = ax;
  } else if (ax < 2.0) {
    res = log1p(ax + (ax * ax) / (1.0 + sqrt(1.0 + ax * ax)));
  } else if (ax < 0x1.0p28) {
    res = log(ax + sqrt(ax * ax + 1.0));
  } else {
    res = log(ax) + ln2;
  }
  return copysign(res, x);
}

float asinhf(float x) {
  const float ln2 = 0.69314718f;
  if (isnan(x) || isinf(x) || x == 0.0f)
    return x;
  float ax = fabsf(x);
  float res;
  if (ax < 0x1.0p-12f) {
    res = ax;
  } else if (ax < 2.0f) {
    res = log1pf(ax + (ax * ax) / (1.0f + sqrtf(1.0f + ax * ax)));
  } else if (ax < 0x1.0p14f) {
    res = logf(ax + sqrtf(ax * ax + 1.0f));
  } else {
    res = logf(ax) + ln2;
  }
  return copysignf(res, x);
}

double acosh(double x) {
  const double ln2 = 0.69314718055994530942;
  if (isnan(x) || x < 1.0)
    return (double)NAN;
  if (x == 1.0)
    return 0.0;
  if (isinf(x))
    return x;
  if (x < 2.0) {
    double t = x - 1.0;
    return log1p(t + sqrt(t * (t + 2.0)));
  }
  if (x < 0x1.0p28)
    return log(x + sqrt(x * x - 1.0));
  return log(x) + ln2;
}

float acoshf(float x) {
  const float ln2 = 0.69314718f;
  if (isnan(x) || x < 1.0f)
    return NAN;
  if (x == 1.0f)
    return 0.0f;
  if (isinf(x))
    return x;
  if (x < 2.0f) {
    float t = x - 1.0f;
    return log1pf(t + sqrtf(t * (t + 2.0f)));
  }
  if (x < 0x1.0p14f)
    return logf(x + sqrtf(x * x - 1.0f));
  return logf(x) + ln2;
}

double atanh(double x) {
  if (isnan(x) || x == 0.0)
    return x;
  double ax = fabs(x);
  if (ax > 1.0)
    return (double)NAN;
  if (ax == 1.0)
    return copysign((double)INFINITY, x);
  double res;
  if (ax < 0.5)
    res = 0.5 * log1p(2.0 * ax + (2.0 * ax * ax) / (1.0 - ax));
  else
    res = 0.5 * log1p((2.0 * ax) / (1.0 - ax));
  return copysign(res, x);
}

float atanhf(float x) {
  if (isnan(x) || x == 0.0f)
    return x;
  float ax = fabsf(x);
  if (ax > 1.0f)
    return NAN;
  if (ax == 1.0f)
    return copysignf(INFINITY, x);
  float res;
  if (ax < 0.5f)
    res = 0.5f * log1pf(2.0f * ax + (2.0f * ax * ax) / (1.0f - ax));
  else
    res = 0.5f * log1pf((2.0f * ax) / (1.0f - ax));
  return copysignf(res, x);
}

double rint(double x) {
  if (isnan(x) || isinf(x) || x == 0.0)
    return x;
  int mode = fegetround();
  if (mode == FE_DOWNWARD)
    return floor(x);
  if (mode == FE_UPWARD)
    return ceil(x);
  if (mode == FE_TOWARDZERO)
    return trunc(x);

  /* FE_TONEAREST: round to nearest, ties to even. */
  uint64_t bits = f64_to_u64(x);
  int exp = (int)((bits >> 52) & 0x7FFu) - 1023;
  if (exp >= 52)
    return x;
  if (exp < -1)
    return copysign(0.0, x);
  double t = trunc(x);
  double diff = fabs(x - t);
  if (diff > 0.5)
    return (bits & 0x8000000000000000ULL) ? (t - 1.0) : (t + 1.0);
  if (diff == 0.5) {
    if (((uint64_t)fabs(t) & 1ULL) != 0ULL)
      return (bits & 0x8000000000000000ULL) ? (t - 1.0) : (t + 1.0);
  }
  return t;
}

float rintf(float x) {
  if (isnan(x) || isinf(x) || x == 0.0f)
    return x;
  int mode = fegetround();
  if (mode == FE_DOWNWARD)
    return floorf(x);
  if (mode == FE_UPWARD)
    return ceilf(x);
  if (mode == FE_TOWARDZERO)
    return truncf(x);

  /* FE_TONEAREST: round to nearest, ties to even. */
  uint32_t bits = f32_to_u32(x);
  int exp = (int)((bits >> 23) & 0xFFu) - 127;
  if (exp >= 23)
    return x;
  if (exp < -1)
    return copysignf(0.0f, x);
  float t = truncf(x);
  float diff = fabsf(x - t);
  if (diff > 0.5f)
    return (bits & 0x80000000u) ? (t - 1.0f) : (t + 1.0f);
  if (diff == 0.5f) {
    if (((uint32_t)fabsf(t) & 1u) != 0u)
      return (bits & 0x80000000u) ? (t - 1.0f) : (t + 1.0f);
  }
  return t;
}

static long f64_to_long_clamped(double r) {
  const long lmax = (long)((~(unsigned long)0UL) >> 1);
  const long lmin = -lmax - 1L;
  double dmin = (double)lmin;
  double dmax_plus_1 = -dmin;
  if (isnan(r) || r < dmin)
    return lmin;
  if (r >= dmax_plus_1)
    return lmax;
  return (long)r;
}

static long f32_to_long_clamped(float r) {
  const long lmax = (long)((~(unsigned long)0UL) >> 1);
  const long lmin = -lmax - 1L;
  float fmin_v = (float)lmin;
  float fmax_plus_1 = -fmin_v;
  if (isnan(r) || r < fmin_v)
    return lmin;
  if (r >= fmax_plus_1)
    return lmax;
  return (long)r;
}

long lrint(double x) {
  return f64_to_long_clamped(rint(x));
}

long lrintf(float x) {
  return f32_to_long_clamped(rintf(x));
}

long lround(double x) {
  return f64_to_long_clamped(round(x));
}

long lroundf(float x) {
  return f32_to_long_clamped(roundf(x));
}

double remainder(double x, double y) {
  uint64_t ux = f64_to_u64(x);
  uint64_t uy = f64_to_u64(y);
  uint64_t sx = ux & 0x8000000000000000ULL;
  uint64_t ax_bits = ux & 0x7FFFFFFFFFFFFFFFULL;
  uint64_t ay_bits = uy & 0x7FFFFFFFFFFFFFFFULL;

  if (ay_bits == 0ULL || ax_bits >= 0x7FF0000000000000ULL ||
      ay_bits > 0x7FF0000000000000ULL)
    return (double)NAN;
  if (ay_bits == 0x7FF0000000000000ULL || ax_bits == 0ULL)
    return x;

  double ax = u64_to_f64(ax_bits);
  double ay = u64_to_f64(ay_bits);
  if (ay_bits < 0x7FE0000000000000ULL)
    ax = fmod(ax, ay + ay);
  if (ax == ay)
    return u64_to_f64(sx);

  if (ay_bits < 0x0020000000000000ULL) {
    if (ax + ax > ay) {
      ax -= ay;
      if (ax + ax >= ay)
        ax -= ay;
    }
  } else {
    double half_y = 0.5 * ay;
    if (ax > half_y) {
      ax -= ay;
      if (ax >= half_y)
        ax -= ay;
    }
  }
  if (ax == 0.0)
    return u64_to_f64(sx);
  return sx ? -ax : ax;
}

float remainderf(float x, float y) {
  uint32_t ux = f32_to_u32(x);
  uint32_t uy = f32_to_u32(y);
  uint32_t sx = ux & 0x80000000u;
  uint32_t ax_bits = ux & 0x7FFFFFFFu;
  uint32_t ay_bits = uy & 0x7FFFFFFFu;

  if (ay_bits == 0u || ax_bits >= 0x7F800000u || ay_bits > 0x7F800000u)
    return NAN;
  if (ay_bits == 0x7F800000u || ax_bits == 0u)
    return x;

  float ax = u32_to_f32(ax_bits);
  float ay = u32_to_f32(ay_bits);
  if (ay_bits < 0x7F000000u)
    ax = fmodf(ax, ay + ay);
  if (ax == ay)
    return u32_to_f32(sx);

  if (ay_bits < 0x01000000u) {
    if (ax + ax > ay) {
      ax -= ay;
      if (ax + ax >= ay)
        ax -= ay;
    }
  } else {
    float half_y = 0.5f * ay;
    if (ax > half_y) {
      ax -= ay;
      if (ax >= half_y)
        ax -= ay;
    }
  }
  if (ax == 0.0f)
    return u32_to_f32(sx);
  return sx ? -ax : ax;
}

double scalbn(double x, int n) {
  if (n > 2100)
    n = 2100;
  else if (n < -2100)
    n = -2100;
  return ldexp(x, n);
}

float scalbnf(float x, int n) {
  return ldexpf(x, n);
}

double nextafter(double x, double y) {
  if (isnan(x) || isnan(y))
    return x + y;
  if (x == y)
    return y;
  if (x == 0.0)
    return (y > 0.0) ? u64_to_f64(1ULL) : u64_to_f64(0x8000000000000001ULL);
  uint64_t ux = f64_to_u64(x);
  if ((x > 0.0 && y > x) || (x < 0.0 && y < x))
    ++ux;
  else
    --ux;
  return u64_to_f64(ux);
}

float nextafterf(float x, float y) {
  if (isnan(x) || isnan(y))
    return x + y;
  if (x == y)
    return y;
  if (x == 0.0f)
    return (y > 0.0f) ? u32_to_f32(1u) : u32_to_f32(0x80000001u);
  uint32_t ux = f32_to_u32(x);
  if ((x > 0.0f && y > x) || (x < 0.0f && y < x))
    ++ux;
  else
    --ux;
  return u32_to_f32(ux);
}

/* FDLIBM-style piecewise minimax rational approximations for erf/erfc. */
static double erf_small_ratio_d(double z) {
  const double pp0 =  1.28379167095512558561e-01;
  const double pp1 = -3.25042107247001499370e-01;
  const double pp2 = -2.84817495755985104766e-02;
  const double pp3 = -5.77027029648944159157e-03;
  const double pp4 = -2.37630166566501626084e-05;
  const double qq1 =  3.97917223959155352819e-01;
  const double qq2 =  6.50222499887672944485e-02;
  const double qq3 =  5.08130628187576562776e-03;
  const double qq4 =  1.32494738004321644526e-04;
  const double qq5 = -3.96022827877536812320e-06;
  double r = pp0 + z * (pp1 + z * (pp2 + z * (pp3 + z * pp4)));
  double s = 1.0 + z * (qq1 + z * (qq2 + z * (qq3 + z * (qq4 + z * qq5))));
  return r / s;
}

static double erf_mid_delta_d(double s) {
  const double pa0 = -2.36211856075265944077e-03;
  const double pa1 =  4.14856118683748331666e-01;
  const double pa2 = -3.72207876035701323847e-01;
  const double pa3 =  3.18346619901161753674e-01;
  const double pa4 = -1.10894694282396677476e-01;
  const double pa5 =  3.54783043256182359371e-02;
  const double pa6 = -2.16637559486879084300e-03;
  const double qa1 =  1.06420880400844228286e-01;
  const double qa2 =  5.40397917702171048937e-01;
  const double qa3 =  7.18286544141962662868e-02;
  const double qa4 =  1.26171219808761642112e-01;
  const double qa5 =  1.36370839120290507362e-02;
  const double qa6 =  1.19844998467991074170e-02;
  double p = pa0 + s * (pa1 + s * (pa2 + s * (pa3 + s * (pa4 + s * (pa5 + s * pa6)))));
  double q = 1.0 + s * (qa1 + s * (qa2 + s * (qa3 + s * (qa4 + s * (qa5 + s * qa6)))));
  return p / q;
}

static double erfc_tail_d(double ax) {
  const double ra0 = -9.86494403484714822705e-03;
  const double ra1 = -6.93858572707181764372e-01;
  const double ra2 = -1.05586262253232909814e+01;
  const double ra3 = -6.23753324503260060396e+01;
  const double ra4 = -1.62396669462573470355e+02;
  const double ra5 = -1.84605092906711035994e+02;
  const double ra6 = -8.12874355063065934246e+01;
  const double ra7 = -9.81432934416914548592e+00;
  const double sa1 =  1.96512716674392571292e+01;
  const double sa2 =  1.37657754143519042600e+02;
  const double sa3 =  4.34565877475229228821e+02;
  const double sa4 =  6.45387271733267880336e+02;
  const double sa5 =  4.29008140027567833386e+02;
  const double sa6 =  1.08635005541779435134e+02;
  const double sa7 =  6.57024977031928170135e+00;
  const double sa8 = -6.04244152148580987438e-02;
  const double rb0 = -9.86494292470009928597e-03;
  const double rb1 = -7.99283237680523006574e-01;
  const double rb2 = -1.77579549177547519889e+01;
  const double rb3 = -1.60636384855821916062e+02;
  const double rb4 = -6.37566443368389627722e+02;
  const double rb5 = -1.02509513161107724954e+03;
  const double rb6 = -4.83519191608651397019e+02;
  const double sb1 =  3.03380607434824582924e+01;
  const double sb2 =  3.25792512996573918826e+02;
  const double sb3 =  1.53672958608443695994e+03;
  const double sb4 =  3.19985821950859553908e+03;
  const double sb5 =  2.55305040643316442583e+03;
  const double sb6 =  4.74528541206955367215e+02;
  const double sb7 = -2.24409524465858183362e+01;
  double inv_ax = 1.0 / ax;
  double s = inv_ax * inv_ax;
  double r, q;
  if (ax < 2.857142857142857) {
    r = ra0 + s * (ra1 + s * (ra2 + s * (ra3 + s * (ra4 + s * (ra5 + s * (ra6 + s * ra7))))));
    q = 1.0 + s * (sa1 + s * (sa2 + s * (sa3 + s * (sa4 + s * (sa5 + s * (sa6 + s * (sa7 + s * sa8)))))));
  } else {
    r = rb0 + s * (rb1 + s * (rb2 + s * (rb3 + s * (rb4 + s * (rb5 + s * rb6)))));
    q = 1.0 + s * (sb1 + s * (sb2 + s * (sb3 + s * (sb4 + s * (sb5 + s * (sb6 + s * sb7))))));
  }
  /* Truncate ax to 21 mantissa bits so z*z is exact and avoids rounding loss for large x. */
  double z = u64_to_f64(f64_to_u64(ax) & 0xFFFFFFFF00000000ULL);
  double e = exp(-z * z - 0.5625) * exp(-(ax - z) * (ax + z) + r / q);
  return e * inv_ax;
}

double erf(double x) {
  const double erx = 8.45062911510467529297e-01;
  const double efx8 = 1.02703333676410069053e+00;
  if (isnan(x) || x == 0.0)
    return x;
  if (isinf(x))
    return copysign(1.0, x);
  double ax = fabs(x);
  if (ax < 0.84375) {
    if (ax < 0x1.0p-28)
      return 0.125 * (8.0 * x + efx8 * x);
    return x + x * erf_small_ratio_d(x * x);
  }
  if (ax < 1.25)
    return copysign(erx + erf_mid_delta_d(ax - 1.0), x);
  if (ax >= 6.0)
    return copysign(1.0, x);
  return copysign(1.0 - erfc_tail_d(ax), x);
}

double erfc(double x) {
  const double erx = 8.45062911510467529297e-01;
  if (isnan(x))
    return x;
  if (x == 0.0)
    return 1.0;
  if (isinf(x))
    return (x > 0.0) ? 0.0 : 2.0;
  double ax = fabs(x);
  if (ax < 0.84375) {
    if (ax < 0x1.0p-56)
      return 1.0 - x;
    double y = erf_small_ratio_d(x * x);
    if (x < 0.25)
      return 1.0 - (x + x * y);
    return 0.5 - ((x - 0.5) + x * y);
  }
  if (ax < 1.25) {
    double d = erf_mid_delta_d(ax - 1.0);
    if (x >= 0.0)
      return (1.0 - erx) - d;
    return 1.0 + (erx + d);
  }
  if (x < -6.0)
    return 2.0;
  if (x >= 28.0)
    return 0.0;
  double tail = erfc_tail_d(ax);
  return (x < 0.0) ? (2.0 - tail) : tail;
}

static float erf_small_ratio_f(float z) {
  const float pp0 =  1.2837916613e-01f;
  const float pp1 = -3.2504209876e-01f;
  const float pp2 = -2.8481749818e-02f;
  const float pp3 = -5.7702702470e-03f;
  const float pp4 = -2.3763017452e-05f;
  const float qq1 =  3.9791721106e-01f;
  const float qq2 =  6.5022252500e-02f;
  const float qq3 =  5.0813062117e-03f;
  const float qq4 =  1.3249473704e-04f;
  const float qq5 = -3.9602282413e-06f;
  float r = pp0 + z * (pp1 + z * (pp2 + z * (pp3 + z * pp4)));
  float s = 1.0f + z * (qq1 + z * (qq2 + z * (qq3 + z * (qq4 + z * qq5))));
  return r / s;
}

static float erf_mid_delta_f(float s) {
  const float pa0 = -2.3621185683e-03f;
  const float pa1 =  4.1485610604e-01f;
  const float pa2 = -3.7220788002e-01f;
  const float pa3 =  3.1834661961e-01f;
  const float pa4 = -1.1089469492e-01f;
  const float pa5 =  3.5478305072e-02f;
  const float pa6 = -2.1663755178e-03f;
  const float qa1 =  1.0642088205e-01f;
  const float qa2 =  5.4039794207e-01f;
  const float qa3 =  7.1828655899e-02f;
  const float qa4 =  1.2617121637e-01f;
  const float qa5 =  1.3637083583e-02f;
  const float qa6 =  1.1984500103e-02f;
  float p = pa0 + s * (pa1 + s * (pa2 + s * (pa3 + s * (pa4 + s * (pa5 + s * pa6)))));
  float q = 1.0f + s * (qa1 + s * (qa2 + s * (qa3 + s * (qa4 + s * (qa5 + s * qa6)))));
  return p / q;
}

static float erfc_tail_f(float ax) {
  const float ra0 = -9.8649440333e-03f;
  const float ra1 = -6.9385856390e-01f;
  const float ra2 = -1.0558626175e+01f;
  const float ra3 = -6.2375331879e+01f;
  const float ra4 = -1.6239666748e+02f;
  const float ra5 = -1.8460508728e+02f;
  const float ra6 = -8.1287437439e+01f;
  const float ra7 = -9.8143291473e+00f;
  const float sa1 =  1.9651271820e+01f;
  const float sa2 =  1.3765776062e+02f;
  const float sa3 =  4.3456588745e+02f;
  const float sa4 =  6.4538726807e+02f;
  const float sa5 =  4.2900814819e+02f;
  const float sa6 =  1.0863500214e+02f;
  const float sa7 =  6.5702495575e+00f;
  const float sa8 = -6.0424413532e-02f;
  const float rb0 = -9.8649431020e-03f;
  const float rb1 = -7.9928326607e-01f;
  const float rb2 = -1.7757955551e+01f;
  const float rb3 = -1.6063638306e+02f;
  const float rb4 = -6.3756646729e+02f;
  const float rb5 = -1.0250950928e+03f;
  const float rb6 = -4.8351919556e+02f;
  const float sb1 =  3.0338060379e+01f;
  const float sb2 =  3.2579251099e+02f;
  const float sb3 =  1.5367296143e+03f;
  const float sb4 =  3.1998581543e+03f;
  const float sb5 =  2.5530502930e+03f;
  const float sb6 =  4.7452853394e+02f;
  const float sb7 = -2.2440952301e+01f;
  float inv_ax = 1.0f / ax;
  float s = inv_ax * inv_ax;
  float r, q;
  if (ax < 2.8571429253f) {
    r = ra0 + s * (ra1 + s * (ra2 + s * (ra3 + s * (ra4 + s * (ra5 + s * (ra6 + s * ra7))))));
    q = 1.0f + s * (sa1 + s * (sa2 + s * (sa3 + s * (sa4 + s * (sa5 + s * (sa6 + s * (sa7 + s * sa8)))))));
  } else {
    r = rb0 + s * (rb1 + s * (rb2 + s * (rb3 + s * (rb4 + s * (rb5 + s * rb6)))));
    q = 1.0f + s * (sb1 + s * (sb2 + s * (sb3 + s * (sb4 + s * (sb5 + s * (sb6 + s * sb7))))));
  }
  /* Truncate ax to 11 significand bits (10 explicit + 1 implicit) so -z*z-0.5625 is exact. */
  float z = u32_to_f32(f32_to_u32(ax) & 0xFFFFE000u);
  float e = expf(-z * z - 0.5625f) * expf(-(ax - z) * (ax + z) + r / q);
  return e * inv_ax;
}

float erff(float x) {
  const float erx = 8.4506291151e-01f;
  const float efx8 = 1.0270333290e+00f;
  if (isnan(x) || x == 0.0f)
    return x;
  if (isinf(x))
    return copysignf(1.0f, x);
  float ax = fabsf(x);
  if (ax < 0.84375f) {
    if (ax < 0x1.0p-14f)
      return 0.125f * (8.0f * x + efx8 * x);
    return x + x * erf_small_ratio_f(x * x);
  }
  if (ax < 1.25f)
    return copysignf(erx + erf_mid_delta_f(ax - 1.0f), x);
  if (ax >= 4.0f)
    return copysignf(1.0f, x);
  return copysignf(1.0f - erfc_tail_f(ax), x);
}

float erfcf(float x) {
  const float erx = 8.4506291151e-01f;
  if (isnan(x))
    return x;
  if (x == 0.0f)
    return 1.0f;
  if (isinf(x))
    return (x > 0.0f) ? 0.0f : 2.0f;
  float ax = fabsf(x);
  if (ax < 0.84375f) {
    if (ax < 0x1.0p-26f)
      return 1.0f - x;
    float y = erf_small_ratio_f(x * x);
    if (x < 0.25f)
      return 1.0f - (x + x * y);
    return 0.5f - ((x - 0.5f) + x * y);
  }
  if (ax < 1.25f) {
    float d = erf_mid_delta_f(ax - 1.0f);
    if (x >= 0.0f)
      return (1.0f - erx) - d;
    return 1.0f + (erx + d);
  }
  if (x < -4.0f)
    return 2.0f;
  if (x >= 10.1f)
    return 0.0f;
  float tail = erfc_tail_f(ax);
  return (x < 0.0f) ? (2.0f - tail) : tail;
}
