#include "decimal_float.h"

#include <stdint.h>

double __rustauto_scale_pow10_d(double v, int e10, unsigned int *range_flags) {
  static const double pow10_small[23] = {
      1e0,  1e1,  1e2,  1e3,  1e4,  1e5,  1e6,  1e7,
      1e8,  1e9,  1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
      1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
  };
  if (range_flags)
    *range_flags = 0u;
  if (e10 == 0 || v == 0.0)
    return v;
  if (e10 > 0) {
    if (e10 > 350) {
      if (range_flags)
        *range_flags |= RUSTAUTO_DECFLOAT_OVERFLOW;
      return __builtin_huge_val();
    }
    if (e10 <= 22) {
      v *= pow10_small[e10];
    } else {
      while (e10 >= 256) { v *= 1e256; e10 -= 256; }
      if (e10 >= 128) { v *= 1e128; e10 -= 128; }
      if (e10 >= 64)  { v *= 1e64;  e10 -= 64; }
      if (e10 >= 32)  { v *= 1e32;  e10 -= 32; }
      if (e10 >= 16)  { v *= 1e16;  e10 -= 16; }
      if (e10 > 0)    { v *= pow10_small[e10]; }
    }
    if (__builtin_isinf(v)) {
      if (range_flags)
        *range_flags |= RUSTAUTO_DECFLOAT_OVERFLOW;
      return __builtin_huge_val();
    }
    return v;
  }
  if (e10 < -350) {
    if (range_flags)
      *range_flags |= RUSTAUTO_DECFLOAT_UNDERFLOW;
    return 0.0;
  }
  int ne = -e10;
  if (ne <= 22) {
    v /= pow10_small[ne];
  } else {
    while (ne >= 256) { v /= 1e256; ne -= 256; }
    if (ne >= 128) { v /= 1e128; ne -= 128; }
    if (ne >= 64)  { v /= 1e64;  ne -= 64; }
    if (ne >= 32)  { v /= 1e32;  ne -= 32; }
    if (ne >= 16)  { v /= 1e16;  ne -= 16; }
    if (ne > 0)    { v /= pow10_small[ne]; }
  }
  if (v == 0.0 && range_flags)
    *range_flags |= RUSTAUTO_DECFLOAT_UNDERFLOW;
  return v;
}

int __rustauto_parse_decimal_double(const char *s,
                                    size_t max_chars,
                                    const char **end_out,
                                    double *val_out,
                                    unsigned int *range_flags) {
  if (range_flags)
    *range_flags = 0u;

  const char *p = s;
  size_t rem = max_chars;
  uint64_t mant = 0ULL;
  int sig_digits = 0;
  int exp10 = 0;
  int any = 0;
  int saw_dot = 0;

  while (rem > 0u) {
    if (*p == '.' && !saw_dot) {
      saw_dot = 1;
      ++p;
      --rem;
      continue;
    }
    if (*p < '0' || *p > '9')
      break;
    any = 1;
    int d = *p - '0';
    if (mant == 0ULL && d == 0) {
      if (saw_dot)
        --exp10;
    } else if (sig_digits < 19) {
      mant = mant * 10ULL + (uint64_t)d;
      ++sig_digits;
      if (saw_dot)
        --exp10;
    } else if (!saw_dot) {
      ++exp10;
    }
    ++p;
    --rem;
  }

  if (!any) {
    if (end_out)
      *end_out = s;
    if (val_out)
      *val_out = 0.0;
    return 0;
  }

  if (rem > 0u && (*p == 'e' || *p == 'E')) {
    const char *ep = p + 1;
    size_t erem = rem - 1u;
    int eneg = 0;
    if (erem > 0u && (*ep == '-' || *ep == '+')) {
      eneg = (*ep == '-');
      ++ep;
      --erem;
    }
    if (erem > 0u && *ep >= '0' && *ep <= '9') {
      int e = 0;
      while (erem > 0u && *ep >= '0' && *ep <= '9') {
        if (e < 100000)
          e = e * 10 + (*ep - '0');
        ++ep;
        --erem;
      }
      exp10 += eneg ? -e : e;
      p = ep;
    }
  }

  if (end_out)
    *end_out = p;

  double val = (mant == 0ULL)
                   ? 0.0
                   : __rustauto_scale_pow10_d((double)mant, exp10, range_flags);
  if (val_out)
    *val_out = val;
  return 1;
}
