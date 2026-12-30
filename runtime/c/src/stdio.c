#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "rustauto_lock.h"

typedef struct {
  char *buf;
  size_t size;
  size_t pos;
  size_t chunk_len;
  size_t (*flush)(const char *, size_t);
} OutBuf;

static void out_flush(OutBuf *o) {
  if (o->flush && o->chunk_len > 0u) {
    o->flush(o->buf, o->chunk_len);
    o->chunk_len = 0u;
  }
}

static void out_ch(OutBuf *o, char ch) {
  if (o->flush) {
    o->buf[o->chunk_len++] = ch;
    if (o->chunk_len == o->size)
      out_flush(o);
  } else if (o->size > 1u && o->pos < o->size - 1u) {
    o->buf[o->pos] = ch;
  }
  ++o->pos;
}

static void out_bytes(OutBuf *o, const char *src, size_t len) {
  if (len == 0u)
    return;
  if (o->flush) {
    o->pos += len;
    while (len > 0u) {
      size_t avail = o->size - o->chunk_len;
      size_t n = (len < avail) ? len : avail;
      memcpy(o->buf + o->chunk_len, src, n);
      o->chunk_len += n;
      src += n;
      len -= n;
      if (o->chunk_len == o->size)
        out_flush(o);
    }
    return;
  }
  if (o->size > 1u && o->pos < o->size - 1u) {
    size_t avail = (o->size - 1u) - o->pos;
    size_t n = (len < avail) ? len : avail;
    memcpy(o->buf + o->pos, src, n);
  }
  o->pos += len;
}

static void out_pad(OutBuf *o, char ch, int count) {
  if (count <= 0)
    return;
  size_t rem = (size_t)count;
  if (o->flush) {
    o->pos += rem;
    while (rem > 0u) {
      size_t avail = o->size - o->chunk_len;
      size_t n = (rem < avail) ? rem : avail;
      memset(o->buf + o->chunk_len, (unsigned char)ch, n);
      o->chunk_len += n;
      rem -= n;
      if (o->chunk_len == o->size)
        out_flush(o);
    }
    return;
  }
  if (o->size > 1u && o->pos < o->size - 1u) {
    size_t avail = (o->size - 1u) - o->pos;
    size_t n = (rem < avail) ? rem : avail;
    memset(o->buf + o->pos, (unsigned char)ch, n);
  }
  o->pos += rem;
}

static int fmt_hex(char *tmp, unsigned long long val, int upper) {
  const char *digits = upper ? "0123456789ABCDEF" : "0123456789abcdef";
  int n = 0;
  if (val == 0ULL) {
    tmp[n++] = '0';
    return n;
  }
  if (val <= (unsigned long long)UINT32_MAX) {
    uint32_t v = (uint32_t)val;
    while (v != 0u) {
      tmp[n++] = digits[v & 0xFu];
      v >>= 4;
    }
    return n;
  }
  while (val != 0ULL) {
    tmp[n++] = digits[(unsigned)(val & 0xFu)];
    val >>= 4;
  }
  return n;
}

static int fmt_oct(char *tmp, unsigned long long val) {
  int n = 0;
  if (val == 0ULL) {
    tmp[n++] = '0';
    return n;
  }
  if (val <= (unsigned long long)UINT32_MAX) {
    uint32_t v = (uint32_t)val;
    while (v != 0u) {
      tmp[n++] = (char)('0' + (int)(v & 7u));
      v >>= 3;
    }
    return n;
  }
  while (val != 0ULL) {
    tmp[n++] = (char)('0' + (int)(val & 7ULL));
    val >>= 3;
  }
  return n;
}

static int fmt_u32_dec(char *tmp, uint32_t val) {
  int n = 0;
  if (val == 0u) {
    tmp[n++] = '0';
    return n;
  }
  while (val != 0u) {
    uint32_t q = val / 10u;
    uint32_t r = val - q * 10u;
    tmp[n++] = (char)('0' + (int)r);
    val = q;
  }
  return n;
}

static int fmt_u64_dec(char *tmp, unsigned long long val) {
  if (val <= (unsigned long long)UINT32_MAX)
    return fmt_u32_dec(tmp, (uint32_t)val);
  int n = 0;
  while (val > (unsigned long long)UINT32_MAX) {
    unsigned long long q = val / 10ULL;
    unsigned int r = (unsigned int)(val - q * 10ULL);
    tmp[n++] = (char)('0' + (int)r);
    val = q;
  }
  return n + fmt_u32_dec(tmp + n, (uint32_t)val);
}

static double stdio_fabs(double x) {
  uint64_t bits;
  memcpy(&bits, &x, sizeof(bits));
  bits &= 0x7FFFFFFFFFFFFFFFULL;
  memcpy(&x, &bits, sizeof(x));
  return x;
}

static void fmt_float_special(OutBuf *o, double aval, char sign, int width,
                              int left, int upper) {
  const char *s = isnan(aval) ? (upper ? "NAN" : "nan") : (upper ? "INF" : "inf");
  int slen = 3 + (sign ? 1 : 0);
  int pad = width - slen;
  if (!left)
    out_pad(o, ' ', pad);
  if (sign)
    out_ch(o, sign);
  out_bytes(o, s, 3u);
  if (left)
    out_pad(o, ' ', pad);
}

static int fmt_exp_suffix(char *ebuf, char exp_ch, int exp_val, int min_digits) {
  int n = 0;
  ebuf[n++] = exp_ch;
  if (exp_val < 0) {
    ebuf[n++] = '-';
    exp_val = -exp_val;
  } else {
    ebuf[n++] = '+';
  }
  char rev[12];
  int rlen = fmt_u32_dec(rev, (uint32_t)exp_val);
  while (rlen < min_digits)
    rev[rlen++] = '0';
  for (int i = rlen - 1; i >= 0; --i)
    ebuf[n++] = rev[i];
  return n;
}

static void fmt_dec_sci_digits(double aval, int ndigits, char *digits, int *out_exp10) {
  if (aval == 0.0) {
    for (int i = 0; i < ndigits; ++i)
      digits[i] = '0';
    *out_exp10 = 0;
    return;
  }

  double m = aval;
  int exp10 = 0;
  if (m >= 1e256) { m /= 1e256; exp10 += 256; }
  if (m >= 1e128) { m /= 1e128; exp10 += 128; }
  if (m >= 1e64)  { m /= 1e64;  exp10 += 64;  }
  if (m >= 1e32)  { m /= 1e32;  exp10 += 32;  }
  if (m >= 1e16)  { m /= 1e16;  exp10 += 16;  }
  if (m >= 1e8)   { m /= 1e8;   exp10 += 8;   }
  if (m >= 1e4)   { m /= 1e4;   exp10 += 4;   }
  if (m >= 1e2)   { m /= 1e2;   exp10 += 2;   }
  if (m >= 1e1)   { m /= 1e1;   exp10 += 1;   }

  if (m < 1e-255) { m *= 1e256; exp10 -= 256; }
  if (m < 1e-127) { m *= 1e128; exp10 -= 128; }
  if (m < 1e-63)  { m *= 1e64;  exp10 -= 64;  }
  if (m < 1e-31)  { m *= 1e32;  exp10 -= 32;  }
  if (m < 1e-15)  { m *= 1e16;  exp10 -= 16;  }
  if (m < 1e-7)   { m *= 1e8;   exp10 -= 8;   }
  if (m < 1e-3)   { m *= 1e4;   exp10 -= 4;   }
  if (m < 1e-1)   { m *= 1e2;   exp10 -= 2;   }
  if (m < 1.0)    { m *= 1e1;   exp10 -= 1;   }

  while (m >= 10.0) { m /= 10.0; ++exp10; }
  while (m < 1.0 && m > 0.0) { m *= 10.0; --exp10; }

  double scale = 1.0;
  for (int i = 1; i < ndigits; ++i)
    scale *= 10.0;
  unsigned long long ulimit = (unsigned long long)(scale * 10.0);
  unsigned long long scaled = (unsigned long long)(m * scale + 0.5);
  if (scaled >= ulimit) {
    scaled /= 10ULL;
    ++exp10;
  }

  for (int i = ndigits - 1; i >= 0; --i) {
    unsigned long long q = scaled / 10ULL;
    unsigned int r = (unsigned int)(scaled - q * 10ULL);
    digits[i] = (char)('0' + (int)r);
    scaled = q;
  }
  *out_exp10 = exp10;
}

static void fmt_float(OutBuf *o, double val, int width, int prec, int left,
                      int zero, int plus, int space, int alt, int upper) {
  if (prec < 0)
    prec = 6;
  if (prec > 12)
    prec = 12;

  int neg = signbit(val) != 0;
  char sign = 0;
  if (neg)
    sign = '-';
  else if (plus)
    sign = '+';
  else if (space)
    sign = ' ';

  double aval = stdio_fabs(val);
  if (isnan(aval) || isinf(aval)) {
    fmt_float_special(o, aval, sign, width, left, upper);
    return;
  }

  int has_dot = (prec > 0 || alt);
  if (aval >= 18446744073709551616.0) {
    enum { BIG_SIG_DIGITS = 16 };
    char digits[20];
    int exp10 = 0;
    fmt_dec_sci_digits(aval, BIG_SIG_DIGITS, digits, &exp10);
    int int_width = exp10 + 1;
    int sig = (int_width < BIG_SIG_DIGITS) ? int_width : BIG_SIG_DIGITS;
    int int_zeros = int_width - sig;
    int total = (sign ? 1 : 0) + int_width + (has_dot ? 1 : 0) + prec;
    int pad = width - total;
    if (!left && !zero)
      out_pad(o, ' ', pad);
    if (sign)
      out_ch(o, sign);
    if (!left && zero)
      out_pad(o, '0', pad);
    out_bytes(o, digits, (size_t)sig);
    out_pad(o, '0', int_zeros);
    if (has_dot)
      out_ch(o, '.');
    out_pad(o, '0', prec);
    if (left)
      out_pad(o, ' ', pad);
    return;
  }

  char ibuf[24];
  char fbuf[16];
  unsigned long long ipart = (unsigned long long)aval;
  double frac = aval - (double)ipart;
  double scale = 1.0;
  for (int i = 0; i < prec; ++i)
    scale *= 10.0;
  unsigned long long fpart = (unsigned long long)(frac * scale + 0.5);
  unsigned long long fmax = (unsigned long long)scale;
  if (fpart >= fmax && prec > 0) {
    fpart -= fmax;
    ++ipart;
  } else if (prec == 0 && frac >= 0.5) {
    ++ipart;
  }

  int ilen = fmt_u64_dec(ibuf, ipart);
  if (prec <= 9) {
    uint32_t f32 = (uint32_t)fpart;
    for (int i = prec - 1; i >= 0; --i) {
      uint32_t q = f32 / 10u;
      uint32_t r = f32 - q * 10u;
      fbuf[i] = (char)('0' + (int)r);
      f32 = q;
    }
  } else {
    for (int i = prec - 1; i >= 0; --i) {
      unsigned long long q = fpart / 10ULL;
      unsigned int r = (unsigned int)(fpart - q * 10ULL);
      fbuf[i] = (char)('0' + (int)r);
      fpart = q;
    }
  }

  int total = (sign ? 1 : 0) + ilen + (has_dot ? 1 : 0) + prec;
  int pad = width - total;
  if (!left && !zero)
    out_pad(o, ' ', pad);
  if (sign)
    out_ch(o, sign);
  if (!left && zero)
    out_pad(o, '0', pad);
  for (int i = ilen - 1; i >= 0; --i)
    out_ch(o, ibuf[i]);
  if (has_dot)
    out_ch(o, '.');
  out_bytes(o, fbuf, (size_t)prec);
  if (left)
    out_pad(o, ' ', pad);
}

static void fmt_float_exp(OutBuf *o, double val, int width, int prec, int left,
                          int zero, int plus, int space, int alt, int upper) {
  if (prec < 0)
    prec = 6;

  int neg = signbit(val) != 0;
  char sign = 0;
  if (neg)
    sign = '-';
  else if (plus)
    sign = '+';
  else if (space)
    sign = ' ';

  double aval = stdio_fabs(val);
  if (isnan(aval) || isinf(aval)) {
    fmt_float_special(o, aval, sign, width, left, upper);
    return;
  }

  int eff_prec = (prec > 15) ? 15 : prec;
  int extra_zeros = prec - eff_prec;
  char digits[20];
  int exp10 = 0;
  fmt_dec_sci_digits(aval, 1 + eff_prec, digits, &exp10);

  char ebuf[16];
  int elen = fmt_exp_suffix(ebuf, upper ? 'E' : 'e', exp10, 2);
  int has_dot = (prec > 0 || alt);
  int total = (sign ? 1 : 0) + 1 + (has_dot ? 1 : 0) + prec + elen;
  int pad = width - total;
  if (!left && !zero)
    out_pad(o, ' ', pad);
  if (sign)
    out_ch(o, sign);
  if (!left && zero)
    out_pad(o, '0', pad);
  out_ch(o, digits[0]);
  if (has_dot)
    out_ch(o, '.');
  out_bytes(o, digits + 1, (size_t)eff_prec);
  out_pad(o, '0', extra_zeros);
  out_bytes(o, ebuf, (size_t)elen);
  if (left)
    out_pad(o, ' ', pad);
}

static void fmt_float_gen(OutBuf *o, double val, int width, int prec, int left,
                          int zero, int plus, int space, int alt, int upper) {
  if (prec < 0)
    prec = 6;
  if (prec == 0)
    prec = 1;

  int neg = signbit(val) != 0;
  char sign = 0;
  if (neg)
    sign = '-';
  else if (plus)
    sign = '+';
  else if (space)
    sign = ' ';

  double aval = stdio_fabs(val);
  if (isnan(aval) || isinf(aval)) {
    fmt_float_special(o, aval, sign, width, left, upper);
    return;
  }

  int eff_p = (prec > 16) ? 16 : prec;
  int extra_zeros = prec - eff_p;
  char digits[20];
  int exp10 = 0;
  fmt_dec_sci_digits(aval, eff_p, digits, &exp10);

  if (exp10 < -4 || exp10 >= prec) {
    int frac_len = eff_p - 1;
    int trailing_zeros = alt ? extra_zeros : 0;
    if (!alt) {
      while (frac_len > 0 && digits[frac_len] == '0')
        --frac_len;
    }
    char ebuf[16];
    int elen = fmt_exp_suffix(ebuf, upper ? 'E' : 'e', exp10, 2);
    int has_dot = (frac_len > 0 || trailing_zeros > 0 || alt);
    int total = (sign ? 1 : 0) + 1 + (has_dot ? 1 : 0) + frac_len + trailing_zeros + elen;
    int pad = width - total;
    if (!left && !zero)
      out_pad(o, ' ', pad);
    if (sign)
      out_ch(o, sign);
    if (!left && zero)
      out_pad(o, '0', pad);
    out_ch(o, digits[0]);
    if (has_dot)
      out_ch(o, '.');
    out_bytes(o, digits + 1, (size_t)frac_len);
    out_pad(o, '0', trailing_zeros);
    out_bytes(o, ebuf, (size_t)elen);
    if (left)
      out_pad(o, ' ', pad);
    return;
  }

  if (exp10 >= 0) {
    int int_from_d = (exp10 + 1 < eff_p) ? (exp10 + 1) : eff_p;
    int int_zeros = (exp10 + 1) - int_from_d;
    int frac_start = int_from_d;
    int frac_from_d = eff_p - frac_start;
    int frac_zeros = alt ? (prec - (exp10 + 1) - frac_from_d) : 0;
    if (frac_zeros < 0)
      frac_zeros = 0;
    if (!alt) {
      while (frac_from_d > 0 && digits[frac_start + frac_from_d - 1] == '0')
        --frac_from_d;
    }
    int has_dot = (frac_from_d > 0 || frac_zeros > 0 || alt);
    int total = (sign ? 1 : 0) + int_from_d + int_zeros + (has_dot ? 1 : 0) +
                frac_from_d + frac_zeros;
    int pad = width - total;
    if (!left && !zero)
      out_pad(o, ' ', pad);
    if (sign)
      out_ch(o, sign);
    if (!left && zero)
      out_pad(o, '0', pad);
    out_bytes(o, digits, (size_t)int_from_d);
    out_pad(o, '0', int_zeros);
    if (has_dot)
      out_ch(o, '.');
    out_bytes(o, digits + frac_start, (size_t)frac_from_d);
    out_pad(o, '0', frac_zeros);
    if (left)
      out_pad(o, ' ', pad);
    return;
  }

  int lead_zeros = -exp10 - 1;
  int frac_from_d = eff_p;
  int frac_zeros = alt ? extra_zeros : 0;
  if (!alt) {
    while (frac_from_d > 0 && digits[frac_from_d - 1] == '0')
      --frac_from_d;
  }
  int has_dot = (lead_zeros > 0 || frac_from_d > 0 || frac_zeros > 0 || alt);
  int total = (sign ? 1 : 0) + 1 + (has_dot ? 1 : 0) + lead_zeros + frac_from_d + frac_zeros;
  int pad = width - total;
  if (!left && !zero)
    out_pad(o, ' ', pad);
  if (sign)
    out_ch(o, sign);
  if (!left && zero)
    out_pad(o, '0', pad);
  out_ch(o, '0');
  if (has_dot)
    out_ch(o, '.');
  out_pad(o, '0', lead_zeros);
  out_bytes(o, digits, (size_t)frac_from_d);
  out_pad(o, '0', frac_zeros);
  if (left)
    out_pad(o, ' ', pad);
}

static void fmt_float_hex(OutBuf *o, double val, int width, int prec, int left,
                          int zero, int plus, int space, int alt, int upper) {
  uint64_t bits;
  memcpy(&bits, &val, sizeof(bits));
  int neg = (bits >> 63) != 0ULL;
  int raw_exp = (int)((bits >> 52) & 0x7FFULL);
  uint64_t frac = bits & 0x000FFFFFFFFFFFFFULL;

  char sign = 0;
  if (neg)
    sign = '-';
  else if (plus)
    sign = '+';
  else if (space)
    sign = ' ';

  if (raw_exp == 0x7FF) {
    fmt_float_special(o, stdio_fabs(val), sign, width, left, upper);
    return;
  }

  int lead;
  int exp2;
  if (raw_exp == 0 && frac == 0ULL) {
    lead = 0;
    exp2 = 0;
  } else if (raw_exp == 0) {
    lead = 0;
    exp2 = -1022;
  } else {
    lead = 1;
    exp2 = raw_exp - 1023;
  }

  const char *hex_digits = upper ? "0123456789ABCDEF" : "0123456789abcdef";
  char hbuf[16];
  int hlen = 0;
  int extra_zeros = 0;

  if (prec < 0) {
    for (int i = 0; i < 13; ++i) {
      int shift = (12 - i) * 4;
      hbuf[i] = hex_digits[(unsigned)((frac >> shift) & 0xFULL)];
    }
    hlen = 13;
    while (hlen > 0 && hbuf[hlen - 1] == '0')
      --hlen;
  } else if (prec < 13) {
    int drop_bits = (13 - prec) * 4;
    uint64_t half = 1ULL << (drop_bits - 1);
    uint64_t mask = (1ULL << drop_bits) - 1ULL;
    uint64_t rem = frac & mask;
    uint64_t kept = frac >> drop_bits;
    int lsb = (prec == 0) ? (lead & 1) : (int)(kept & 1ULL);
    if (rem > half || (rem == half && lsb)) {
      if (prec == 0) {
        ++lead;
      } else {
        ++kept;
        if (kept >= (1ULL << (prec * 4))) {
          kept = 0ULL;
          ++lead;
        }
      }
    }
    if (lead >= 2) {
      lead = 1;
      ++exp2;
    }
    for (int i = 0; i < prec; ++i) {
      int shift = (prec - 1 - i) * 4;
      hbuf[i] = hex_digits[(unsigned)((kept >> shift) & 0xFULL)];
    }
    hlen = prec;
  } else {
    for (int i = 0; i < 13; ++i) {
      int shift = (12 - i) * 4;
      hbuf[i] = hex_digits[(unsigned)((frac >> shift) & 0xFULL)];
    }
    hlen = 13;
    extra_zeros = prec - 13;
  }

  char ebuf[16];
  int elen = fmt_exp_suffix(ebuf, upper ? 'P' : 'p', exp2, 1);
  int has_dot = (hlen > 0 || extra_zeros > 0 || alt);
  int total = (sign ? 1 : 0) + 2 + 1 + (has_dot ? 1 : 0) + hlen + extra_zeros + elen;
  int pad = width - total;
  if (!left && !zero)
    out_pad(o, ' ', pad);
  if (sign)
    out_ch(o, sign);
  out_bytes(o, upper ? "0X" : "0x", 2u);
  if (!left && zero)
    out_pad(o, '0', pad);
  out_ch(o, hex_digits[lead]);
  if (has_dot)
    out_ch(o, '.');
  out_bytes(o, hbuf, (size_t)hlen);
  out_pad(o, '0', extra_zeros);
  out_bytes(o, ebuf, (size_t)elen);
  if (left)
    out_pad(o, ' ', pad);
}

static int vformat_out(OutBuf *op, const char *fmt, va_list ap) {
  for (const char *p = fmt; *p != '\0'; ++p) {
    if (*p != '%') {
      const char *pct = strchr(p, '%');
      size_t span = pct ? (size_t)(pct - p) : strlen(p);
      out_bytes(op, p, span);
      if (!pct)
        break;
      p = pct;
    }
    ++p;
    if (*p == '\0')
      break;
    if (*p == '%') {
      out_ch(op, '%');
      continue;
    }

    int left = 0;
    int zero = 0;
    int plus = 0;
    int space = 0;
    int alt = 0;
    while (*p == '-' || *p == '0' || *p == '+' || *p == ' ' || *p == '#') {
      if (*p == '-')
        left = 1;
      if (*p == '0')
        zero = 1;
      if (*p == '+')
        plus = 1;
      if (*p == ' ')
        space = 1;
      if (*p == '#')
        alt = 1;
      ++p;
    }
    if (left)
      zero = 0;
    if (plus)
      space = 0;

    int width = 0;
    if (*p == '*') {
      ++p;
      width = va_arg(ap, int);
      if (width < 0) {
        left = 1;
        zero = 0;
        width = (width == (-2147483647 - 1)) ? 2147483647 : -width;
      }
    } else {
      while (*p >= '0' && *p <= '9') {
        width = width * 10 + (*p - '0');
        ++p;
      }
    }

    int prec = -1;
    if (*p == '.') {
      ++p;
      if (*p == '*') {
        ++p;
        prec = va_arg(ap, int);
        if (prec < 0)
          prec = -1;
      } else {
        prec = 0;
        while (*p >= '0' && *p <= '9') {
          prec = prec * 10 + (*p - '0');
          ++p;
        }
      }
    }

    /* 0=int, 1=long, 2=long long, 3=size_t/ptrdiff_t(z), 4=short(h), 5=char(hh), 6=intmax_t(j), 7=ptrdiff_t(t) */
    int len_mod = 0;
    if (*p == 'l') {
      ++p;
      if (*p == 'l') {
        len_mod = 2;
        ++p;
      } else {
        len_mod = 1;
      }
    } else if (*p == 'h') {
      ++p;
      if (*p == 'h') {
        len_mod = 5;
        ++p;
      } else {
        len_mod = 4;
      }
    } else if (*p == 'z') {
      len_mod = 3;
      ++p;
    } else if (*p == 'j') {
      len_mod = 6;
      ++p;
    } else if (*p == 't') {
      len_mod = 7;
      ++p;
    }

    char spec = *p;
    if (spec == '\0')
      break;

    char tmp[32];
    int n = 0;
    char sign = 0;
    const char *prefix = "";
    int prefix_len = 0;

    if (spec == 'c') {
      char ch = (char)va_arg(ap, int);
      int pad = width - 1;
      if (!left)
        out_pad(op, ' ', pad);
      out_ch(op, ch);
      if (left)
        out_pad(op, ' ', pad);
      continue;
    }
    if (spec == 's') {
      const char *s = va_arg(ap, const char *);
      if (!s)
        s = "(null)";
      size_t slen = (prec >= 0) ? strnlen(s, (size_t)prec) : strlen(s);
      int pad = (slen < (size_t)width) ? (width - (int)slen) : 0;
      if (!left)
        out_pad(op, ' ', pad);
      out_bytes(op, s, slen);
      if (left)
        out_pad(op, ' ', pad);
      continue;
    }
    if (spec == 'f' || spec == 'F') {
      double dv = va_arg(ap, double);
      fmt_float(op, dv, width, prec, left, zero, plus, space, alt, spec == 'F');
      continue;
    }
    if (spec == 'e' || spec == 'E') {
      double dv = va_arg(ap, double);
      fmt_float_exp(op, dv, width, prec, left, zero, plus, space, alt, spec == 'E');
      continue;
    }
    if (spec == 'g' || spec == 'G') {
      double dv = va_arg(ap, double);
      fmt_float_gen(op, dv, width, prec, left, zero, plus, space, alt, spec == 'G');
      continue;
    }
    if (spec == 'a' || spec == 'A') {
      double dv = va_arg(ap, double);
      fmt_float_hex(op, dv, width, prec, left, zero, plus, space, alt, spec == 'A');
      continue;
    }

    unsigned long long uval = 0;
    if (spec == 'd' || spec == 'i') {
      long long sval = 0;
      if (len_mod == 2)
        sval = va_arg(ap, long long);
      else if (len_mod == 1)
        sval = va_arg(ap, long);
      else if (len_mod == 3 || len_mod == 7)
        sval = (long long)va_arg(ap, ptrdiff_t);
      else if (len_mod == 4)
        sval = (short)va_arg(ap, int);
      else if (len_mod == 5)
        sval = (signed char)va_arg(ap, int);
      else if (len_mod == 6)
        sval = (long long)va_arg(ap, intmax_t);
      else
        sval = va_arg(ap, int);
      if (sval < 0) {
        sign = '-';
        uval = (unsigned long long)(-(sval + 1)) + 1ULL;
      } else {
        if (plus)
          sign = '+';
        else if (space)
          sign = ' ';
        uval = (unsigned long long)sval;
      }
      n = fmt_u64_dec(tmp, uval);
    } else if (spec == 'u' || spec == 'o' || spec == 'x' || spec == 'X') {
      if (len_mod == 2)
        uval = va_arg(ap, unsigned long long);
      else if (len_mod == 1)
        uval = va_arg(ap, unsigned long);
      else if (len_mod == 3 || len_mod == 7)
        uval = (unsigned long long)va_arg(ap, size_t);
      else if (len_mod == 4)
        uval = (unsigned short)va_arg(ap, unsigned int);
      else if (len_mod == 5)
        uval = (unsigned char)va_arg(ap, unsigned int);
      else if (len_mod == 6)
        uval = (unsigned long long)va_arg(ap, uintmax_t);
      else
        uval = va_arg(ap, unsigned int);
      if (spec == 'u') {
        n = fmt_u64_dec(tmp, uval);
      } else if (spec == 'o') {
        n = fmt_oct(tmp, uval);
      } else {
        n = fmt_hex(tmp, uval, spec == 'X');
        if (alt && uval != 0ULL) {
          prefix = (spec == 'X') ? "0X" : "0x";
          prefix_len = 2;
        }
      }
    } else if (spec == 'p') {
      uval = (uintptr_t)va_arg(ap, void *);
      prefix = "0x";
      prefix_len = 2;
      n = fmt_hex(tmp, uval, 0);
    } else {
      out_ch(op, '%');
      out_ch(op, spec);
      continue;
    }
    int zprec = (prec > n) ? (prec - n) : 0;
    if (prec == 0 && uval == 0) {
      n = 0;
      zprec = 0;
    }
    if (spec == 'o' && alt) {
      if (n == 0 || (uval != 0ULL && zprec == 0))
        zprec = 1;
    }
    if (prec >= 0)
      zero = 0;
    int total = (sign ? 1 : 0) + prefix_len + zprec + n;
    int pad = width - total;
    if (!left && !zero)
      out_pad(op, ' ', pad);
    if (sign)
      out_ch(op, sign);
    out_bytes(op, prefix, (size_t)prefix_len);
    if (!left && zero)
      out_pad(op, '0', pad);
    out_pad(op, '0', zprec);
    for (int i = n - 1; i >= 0; --i)
      out_ch(op, tmp[i]);
    if (left)
      out_pad(op, ' ', pad);
  }
  return (int)op->pos;
}

int vsnprintf(char *buf, size_t size, const char *fmt, va_list ap) {
  OutBuf o = {buf, size, 0u, 0u, NULL};
  int ret = vformat_out(&o, fmt, ap);
  if (size > 0u) {
    size_t term = (o.pos < size) ? o.pos : (size - 1u);
    buf[term] = '\0';
  }
  return ret;
}

int snprintf(char *buf, size_t size, const char *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  int ret = vsnprintf(buf, size, fmt, ap);
  va_end(ap);
  return ret;
}

int vsprintf(char *buf, const char *fmt, va_list ap) {
  return vsnprintf(buf, (size_t)0x7FFFFFFFu, fmt, ap);
}

int sprintf(char *buf, const char *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  int ret = vsnprintf(buf, (size_t)0x7FFFFFFFu, fmt, ap);
  va_end(ap);
  return ret;
}

int vprintf(const char *fmt, va_list ap) {
  char chunk[128];
  OutBuf o = {chunk, sizeof(chunk), 0u, 0u, _rustauto_write};
  int ret = vformat_out(&o, fmt, ap);
  out_flush(&o);
  return ret;
}

int printf(const char *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  int ret = vprintf(fmt, ap);
  va_end(ap);
  return ret;
}

int vfprintf(FILE *stream, const char *fmt, va_list ap) {
  if (!fmt || (stream != stdout && stream != stderr))
    return EOF;
  char chunk[128];
  OutBuf o = {chunk, sizeof(chunk), 0u, 0u, _rustauto_write};
  int ret = vformat_out(&o, fmt, ap);
  out_flush(&o);
  return ret;
}

int fprintf(FILE *stream, const char *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  int ret = vfprintf(stream, fmt, ap);
  va_end(ap);
  return ret;
}

static int scan_isspace(int c) {
  return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\f' || c == '\v';
}

static int scan_digit_val(int c) {
  if (c >= '0' && c <= '9')
    return c - '0';
  if (c >= 'a' && c <= 'f')
    return c - 'a' + 10;
  if (c >= 'A' && c <= 'F')
    return c - 'A' + 10;
  return 36;
}

static double scan_pow10_d(double v, int e10) {
  static const double pow10_small[23] = {
      1e0,  1e1,  1e2,  1e3,  1e4,  1e5,  1e6,  1e7,
      1e8,  1e9,  1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
      1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
  };
  if (e10 == 0 || v == 0.0)
    return v;
  if (e10 > 0) {
    if (e10 > 350)
      return (double)INFINITY;
    while (e10 >= 256) { v *= 1e256; e10 -= 256; }
    if (e10 >= 128) { v *= 1e128; e10 -= 128; }
    if (e10 >= 64)  { v *= 1e64;  e10 -= 64; }
    if (e10 >= 32)  { v *= 1e32;  e10 -= 32; }
    if (e10 >= 16)  { v *= 1e16;  e10 -= 16; }
    if (e10 > 0)    { v *= pow10_small[e10]; }
    return v;
  }
  int ne = -e10;
  if (ne > 350)
    return 0.0;
  while (ne >= 256) { v /= 1e256; ne -= 256; }
  if (ne >= 128) { v /= 1e128; ne -= 128; }
  if (ne >= 64)  { v /= 1e64;  ne -= 64; }
  if (ne >= 32)  { v /= 1e32;  ne -= 32; }
  if (ne >= 16)  { v /= 1e16;  ne -= 16; }
  if (ne > 0)    { v /= pow10_small[ne]; }
  return v;
}

int vsscanf(const char *str, const char *fmt, va_list ap) {
  if (!str || !fmt)
    return EOF;
  const char *s = str;
  const char *p = fmt;
  int assigned = 0;

  while (*p != '\0') {
    if (scan_isspace((unsigned char)*p)) {
      while (scan_isspace((unsigned char)*p))
        ++p;
      while (scan_isspace((unsigned char)*s))
        ++s;
      continue;
    }
    if (*p != '%') {
      if (*s == '\0')
        return assigned > 0 ? assigned : EOF;
      if (*s != *p)
        return assigned;
      ++s;
      ++p;
      continue;
    }
    ++p;
    if (*p == '%') {
      if (*s == '\0')
        return assigned > 0 ? assigned : EOF;
      if (*s != '%')
        return assigned;
      ++s;
      ++p;
      continue;
    }

    int suppress = 0;
    if (*p == '*') {
      suppress = 1;
      ++p;
    }

    int width = 0;
    int has_width = 0;
    while (*p >= '0' && *p <= '9') {
      has_width = 1;
      width = width * 10 + (*p - '0');
      ++p;
    }

    /* Length modifiers: 0=default, 1=hh, 2=h, 3=l, 4=ll, 5=z, 6=t, 7=j */
    int len_mod = 0;
    if (*p == 'h') {
      ++p;
      if (*p == 'h') { len_mod = 1; ++p; }
      else { len_mod = 2; }
    } else if (*p == 'l') {
      ++p;
      if (*p == 'l') { len_mod = 4; ++p; }
      else { len_mod = 3; }
    } else if (*p == 'z') {
      len_mod = 5;
      ++p;
    } else if (*p == 't') {
      len_mod = 6;
      ++p;
    } else if (*p == 'j') {
      len_mod = 7;
      ++p;
    }

    char spec = *p;
    if (spec == '\0')
      break;
    ++p;

    if (spec == 'n') {
      if (!suppress) {
        ptrdiff_t count = s - str;
        switch (len_mod) {
          case 1: *va_arg(ap, signed char *) = (signed char)count; break;
          case 2: *va_arg(ap, short *) = (short)count; break;
          case 3: *va_arg(ap, long *) = (long)count; break;
          case 4: *va_arg(ap, long long *) = (long long)count; break;
          case 5: *va_arg(ap, size_t *) = (size_t)count; break;
          case 6: *va_arg(ap, ptrdiff_t *) = count; break;
          case 7: *va_arg(ap, intmax_t *) = (intmax_t)count; break;
          default: *va_arg(ap, int *) = (int)count; break;
        }
      }
      continue;
    }

    if (spec == 'c') {
      int count = has_width ? width : 1;
      if (*s == '\0')
        return assigned > 0 ? assigned : EOF;
      char *out = suppress ? NULL : va_arg(ap, char *);
      int i = 0;
      for (; i < count && *s != '\0'; ++i, ++s) {
        if (out)
          out[i] = *s;
      }
      if (i < count)
        return assigned > 0 ? assigned : EOF;
      if (!suppress)
        ++assigned;
      continue;
    }

    if (spec == '[') {
      int invert = 0;
      if (*p == '^') {
        invert = 1;
        ++p;
      }
      uint8_t table[256];
      memset(table, 0, sizeof(table));
      int first = 1;
      while (*p != '\0' && (*p != ']' || first)) {
        first = 0;
        unsigned char c1 = (unsigned char)*p++;
        if (*p == '-' && p[1] != '\0' && p[1] != ']') {
          ++p;
          unsigned char c2 = (unsigned char)*p++;
          unsigned char lo = c1 < c2 ? c1 : c2;
          unsigned char hi = c1 < c2 ? c2 : c1;
          for (unsigned int c = lo; c <= hi; ++c)
            table[c] = 1u;
        } else {
          table[c1] = 1u;
        }
      }
      if (*p == ']')
        ++p;
      if (*s == '\0')
        return assigned > 0 ? assigned : EOF;
      char *out = suppress ? NULL : va_arg(ap, char *);
      int n = 0;
      while (*s != '\0' && (!has_width || n < width)) {
        int in_set = table[(unsigned char)*s] != 0u;
        if (invert ? in_set : !in_set)
          break;
        if (out)
          out[n] = *s;
        ++n;
        ++s;
      }
      if (n == 0)
        return assigned;
      if (out)
        out[n] = '\0';
      if (!suppress)
        ++assigned;
      continue;
    }

    /* All remaining conversions skip leading whitespace. */
    while (scan_isspace((unsigned char)*s))
      ++s;
    if (*s == '\0')
      return assigned > 0 ? assigned : EOF;

    if (spec == 's') {
      char *out = suppress ? NULL : va_arg(ap, char *);
      int n = 0;
      while (*s != '\0' && !scan_isspace((unsigned char)*s) && (!has_width || n < width)) {
        if (out)
          out[n] = *s;
        ++n;
        ++s;
      }
      if (n == 0)
        return assigned;
      if (out)
        out[n] = '\0';
      if (!suppress)
        ++assigned;
      continue;
    }

    if (spec == 'd' || spec == 'i' || spec == 'u' || spec == 'o' ||
        spec == 'x' || spec == 'X' || spec == 'p') {
      int base = 10;
      int is_signed = (spec == 'd' || spec == 'i');
      if (spec == 'i') base = 0;
      else if (spec == 'o') base = 8;
      else if (spec == 'x' || spec == 'X' || spec == 'p') base = 16;

      int rem = has_width ? width : 0x7FFFFFFF;
      int neg = 0;
      if (rem > 0 && (*s == '-' || *s == '+')) {
        neg = (*s == '-');
        ++s;
        --rem;
      }
      int any = 0;
      if (base == 0) {
        if (rem >= 2 && s[0] == '0' && (s[1] == 'x' || s[1] == 'X')) {
          base = 16;
          if (rem >= 3 && scan_digit_val((unsigned char)s[2]) < 16) {
            s += 2;
            rem -= 2;
          } else {
            /* "0x" with no hex digit consumes '0' */
            ++s;
            --rem;
            any = 1;
          }
        } else if (rem >= 1 && s[0] == '0') {
          base = 8;
        } else {
          base = 10;
        }
      } else if (base == 16 && rem >= 2 && s[0] == '0' && (s[1] == 'x' || s[1] == 'X')) {
        if (rem >= 3 && scan_digit_val((unsigned char)s[2]) < 16) {
          s += 2;
          rem -= 2;
        } else {
          ++s;
          --rem;
          any = 1;
        }
      }

      unsigned long long uval = 0ULL;
      while (rem > 0) {
        int d = scan_digit_val((unsigned char)*s);
        if (d >= base)
          break;
        any = 1;
        uval = uval * (unsigned long long)base + (unsigned long long)d;
        ++s;
        --rem;
      }
      if (!any)
        return assigned;

      if (!suppress) {
        unsigned long long final_u = neg ? (0ULL - uval) : uval;
        if (spec == 'p') {
          *va_arg(ap, void **) = (void *)(uintptr_t)final_u;
        } else if (is_signed) {
          long long sval = (long long)final_u;
          switch (len_mod) {
            case 1: *va_arg(ap, signed char *) = (signed char)sval; break;
            case 2: *va_arg(ap, short *) = (short)sval; break;
            case 3: *va_arg(ap, long *) = (long)sval; break;
            case 4: *va_arg(ap, long long *) = sval; break;
            case 5: *va_arg(ap, ptrdiff_t *) = (ptrdiff_t)sval; break;
            case 6: *va_arg(ap, ptrdiff_t *) = (ptrdiff_t)sval; break;
            case 7: *va_arg(ap, intmax_t *) = (intmax_t)sval; break;
            default: *va_arg(ap, int *) = (int)sval; break;
          }
        } else {
          switch (len_mod) {
            case 1: *va_arg(ap, unsigned char *) = (unsigned char)final_u; break;
            case 2: *va_arg(ap, unsigned short *) = (unsigned short)final_u; break;
            case 3: *va_arg(ap, unsigned long *) = (unsigned long)final_u; break;
            case 4: *va_arg(ap, unsigned long long *) = final_u; break;
            case 5: *va_arg(ap, size_t *) = (size_t)final_u; break;
            case 6: *va_arg(ap, size_t *) = (size_t)final_u; break;
            case 7: *va_arg(ap, uintmax_t *) = (uintmax_t)final_u; break;
            default: *va_arg(ap, unsigned int *) = (unsigned int)final_u; break;
          }
        }
        ++assigned;
      }
      continue;
    }

    if (spec == 'f' || spec == 'F' || spec == 'e' || spec == 'E' ||
        spec == 'g' || spec == 'G' || spec == 'a' || spec == 'A') {
      int rem = has_width ? width : 0x7FFFFFFF;
      int neg = 0;
      if (rem > 0 && (*s == '-' || *s == '+')) {
        neg = (*s == '-');
        ++s;
        --rem;
      }
      uint64_t mant = 0ULL;
      int sig_digits = 0;
      int exp10 = 0;
      int any = 0;
      int saw_dot = 0;
      while (rem > 0) {
        if (*s == '.' && !saw_dot) {
          saw_dot = 1;
          ++s;
          --rem;
          continue;
        }
        if (*s < '0' || *s > '9')
          break;
        any = 1;
        int d = *s - '0';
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
        ++s;
        --rem;
      }
      if (!any)
        return assigned;

      if (rem > 0 && (*s == 'e' || *s == 'E')) {
        const char *ep = s + 1;
        int erem = rem - 1;
        int eneg = 0;
        if (erem > 0 && (*ep == '-' || *ep == '+')) {
          eneg = (*ep == '-');
          ++ep;
          --erem;
        }
        if (erem > 0 && *ep >= '0' && *ep <= '9') {
          int e = 0;
          while (erem > 0 && *ep >= '0' && *ep <= '9') {
            if (e < 100000)
              e = e * 10 + (*ep - '0');
            ++ep;
            --erem;
          }
          exp10 += eneg ? -e : e;
          s = ep;
        }
      }

      double val = (mant == 0ULL) ? 0.0 : scan_pow10_d((double)mant, exp10);
      if (neg)
        val = -val;
      if (!suppress) {
        if (len_mod == 3 || len_mod == 4)
          *va_arg(ap, double *) = val;
        else
          *va_arg(ap, float *) = (float)val;
        ++assigned;
      }
      continue;
    }

    /* Unsupported specifier: stop matching. */
    return assigned;
  }

  return assigned;
}

int sscanf(const char *str, const char *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  int ret = vsscanf(str, fmt, ap);
  va_end(ap);
  return ret;
}

#if defined(__TRICORE__) || defined(__RH850__)
#if !defined(__cplusplus) && defined(__STDC_VERSION__) && __STDC_VERSION__ >= 201112L
_Static_assert(sizeof(SEGGER_RTT_BUFFER_UP) == 24u, "SEGGER_RTT_BUFFER_UP must be 24 bytes on 32-bit targets");
_Static_assert(sizeof(SEGGER_RTT_BUFFER_DOWN) == 24u, "SEGGER_RTT_BUFFER_DOWN must be 24 bytes on 32-bit targets");
_Static_assert(sizeof(SEGGER_RTT_CB) == 72u, "SEGGER_RTT_CB must be 72 bytes on 32-bit targets");
#endif
#endif

static char g_rtt_up_buf[RUSTAUTO_RTT_BUFFER_SIZE];
static char g_rtt_down_buf[RUSTAUTO_RTT_DOWN_BUFFER_SIZE];
static rustauto_spinlock_t g_rtt_up_lock = RUSTAUTO_SPINLOCK_INIT;
static rustauto_spinlock_t g_rtt_down_lock = RUSTAUTO_SPINLOCK_INIT;
volatile uint32_t _rustauto_rtt_dropped = 0u;

SEGGER_RTT_CB _SEGGER_RTT = {
    {'S', 'E', 'G', 'G', 'E', 'R', ' ', 'R', 'T', 'T', 0, 0, 0, 0, 0, 0},
    1,
    1,
    {
        {
            "Terminal",
            g_rtt_up_buf,
            (uint32_t)sizeof(g_rtt_up_buf),
            0u,
            0u,
            0u,
        },
    },
    {
        {
            "Terminal",
            g_rtt_down_buf,
            (uint32_t)sizeof(g_rtt_down_buf),
            0u,
            0u,
            0u,
        },
    },
};

static int rtt_putc_default(int c) {
  unsigned char byte = (unsigned char)(c & 0xFF);
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_rtt_up_lock);

  SEGGER_RTT_BUFFER_UP *up = &_SEGGER_RTT.aUp[0];
  uint32_t size = up->SizeOfBuffer;
  if (size > 1u && up->pBuffer != NULL) {
    uint32_t wr = __atomic_load_n(&up->WrOff, __ATOMIC_RELAXED);
    uint32_t rd = __atomic_load_n(&up->RdOff, __ATOMIC_ACQUIRE);
    if (wr >= size)
      wr = 0u;
    if (rd >= size)
      rd = 0u;

    uint32_t next_wr = wr + 1u;
    if (next_wr >= size)
      next_wr = 0u;

    /* SEGGER_RTT_MODE_NO_BLOCK_SKIP (Flags == 0): host owns RdOff, so drop the
     * incoming byte when full rather than mutating RdOff. */
    if (next_wr == rd) {
      ++_rustauto_rtt_dropped;
    } else {
      up->pBuffer[wr] = (char)byte;
      __atomic_store_n(&up->WrOff, next_wr, __ATOMIC_RELEASE);
    }
  }

  rustauto_spin_unlock_irqrestore(&g_rtt_up_lock, irq_state);
  return (int)byte;
}

__attribute__((weak, alias("rtt_putc_default"))) int _rustauto_putc(int c);

/* Opaque volatile pointers prevent compiler optimization or LTO from folding the weak check. */
static int (*const volatile g_rtt_putc_cur)(int) = _rustauto_putc;
static int (*const volatile g_rtt_putc_def)(int) = rtt_putc_default;

static inline int rustauto_putc_is_overridden(void) {
  return g_rtt_putc_cur != g_rtt_putc_def;
}

__attribute__((weak)) size_t _rustauto_write(const char *buf, size_t len) {
  if (!buf || len == 0u)
    return 0u;

  if (rustauto_putc_is_overridden()) {
    for (size_t i = 0u; i < len; ++i) {
      if (_rustauto_putc((unsigned char)buf[i]) == EOF)
        return i;
    }
    return len;
  }

  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_rtt_up_lock);

  SEGGER_RTT_BUFFER_UP *up = &_SEGGER_RTT.aUp[0];
  uint32_t size = up->SizeOfBuffer;
  if (size > 1u && up->pBuffer != NULL) {
    uint32_t wr = __atomic_load_n(&up->WrOff, __ATOMIC_RELAXED);
    uint32_t rd = __atomic_load_n(&up->RdOff, __ATOMIC_ACQUIRE);
    if (wr >= size)
      wr = 0u;
    if (rd >= size)
      rd = 0u;

    uint32_t cap = size - 1u;
    uint32_t used = (wr >= rd) ? (wr - rd) : (size - rd + wr);
    uint32_t free_space = cap - used;
    uint32_t n = (len < (size_t)free_space) ? (uint32_t)len : free_space;
    /* SEGGER_RTT_MODE_NO_BLOCK_SKIP (Flags == 0): host owns RdOff, so drop
     * excess incoming bytes rather than mutating RdOff. */
    if (len > (size_t)n)
      _rustauto_rtt_dropped += (uint32_t)(len - (size_t)n);

    if (n > 0u) {
      uint32_t tail = size - wr;
      uint32_t first = (n < tail) ? n : tail;
      memcpy(up->pBuffer + wr, buf, first);
      uint32_t second = n - first;
      if (second > 0u)
        memcpy(up->pBuffer, buf + first, second);

      uint32_t new_wr = wr + n;
      if (new_wr >= size)
        new_wr -= size;
      __atomic_store_n(&up->WrOff, new_wr, __ATOMIC_RELEASE);
    }
  }

  rustauto_spin_unlock_irqrestore(&g_rtt_up_lock, irq_state);
  return len;
}

int putchar(int c) { return _rustauto_putc(c); }

int puts(const char *s) {
  if (!s)
    return EOF;
  size_t len = strlen(s);
  char tmp[128];
  if (len < sizeof(tmp)) {
    if (len > 0u)
      memcpy(tmp, s, len);
    tmp[len] = '\n';
    if (_rustauto_write(tmp, len + 1u) < len + 1u)
      return EOF;
    return '\n';
  }
  if (_rustauto_write(s, len) < len)
    return EOF;
  char nl = '\n';
  if (_rustauto_write(&nl, 1u) < 1u)
    return EOF;
  return '\n';
}

static int rtt_getc_default(void) {
  int result = EOF;
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_rtt_down_lock);

  SEGGER_RTT_BUFFER_DOWN *down = &_SEGGER_RTT.aDown[0];
  uint32_t size = down->SizeOfBuffer;
  if (size > 1u && down->pBuffer != NULL) {
    uint32_t wr = __atomic_load_n(&down->WrOff, __ATOMIC_ACQUIRE);
    uint32_t rd = __atomic_load_n(&down->RdOff, __ATOMIC_RELAXED);
    if (rd >= size)
      rd = 0u;
    /* Host owns WrOff; treat out-of-range WrOff or empty buffer as non-blocking EOF. */
    if (wr < size && rd != wr) {
      unsigned char byte = (unsigned char)down->pBuffer[rd];
      uint32_t next_rd = rd + 1u;
      if (next_rd >= size)
        next_rd = 0u;
      __atomic_store_n(&down->RdOff, next_rd, __ATOMIC_RELEASE);
      result = (int)byte;
    }
  }

  rustauto_spin_unlock_irqrestore(&g_rtt_down_lock, irq_state);
  return result;
}

__attribute__((weak, alias("rtt_getc_default"))) int _rustauto_getc(void);

/* Opaque volatile pointers prevent compiler optimization or LTO from folding the weak check. */
static int (*const volatile g_rtt_getc_cur)(void) = _rustauto_getc;
static int (*const volatile g_rtt_getc_def)(void) = rtt_getc_default;

static inline int rustauto_getc_is_overridden(void) {
  return g_rtt_getc_cur != g_rtt_getc_def;
}

__attribute__((weak)) size_t _rustauto_read(char *buf, size_t len) {
  if (!buf || len == 0u)
    return 0u;

  if (rustauto_getc_is_overridden()) {
    size_t n = 0u;
    for (; n < len; ++n) {
      int ch = _rustauto_getc();
      if (ch == EOF)
        break;
      buf[n] = (char)(unsigned char)ch;
    }
    return n;
  }

  size_t read_count = 0u;
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_rtt_down_lock);

  SEGGER_RTT_BUFFER_DOWN *down = &_SEGGER_RTT.aDown[0];
  uint32_t size = down->SizeOfBuffer;
  if (size > 1u && down->pBuffer != NULL) {
    uint32_t wr = __atomic_load_n(&down->WrOff, __ATOMIC_ACQUIRE);
    uint32_t rd = __atomic_load_n(&down->RdOff, __ATOMIC_RELAXED);
    if (rd >= size)
      rd = 0u;
    if (wr < size && rd != wr) {
      uint32_t avail = (wr >= rd) ? (wr - rd) : (size - rd + wr);
      uint32_t n = (len < (size_t)avail) ? (uint32_t)len : avail;
      if (n > 0u) {
        uint32_t tail = size - rd;
        uint32_t first = (n < tail) ? n : tail;
        memcpy(buf, down->pBuffer + rd, first);
        uint32_t second = n - first;
        if (second > 0u)
          memcpy(buf + first, down->pBuffer, second);

        uint32_t new_rd = rd + n;
        if (new_rd >= size)
          new_rd -= size;
        __atomic_store_n(&down->RdOff, new_rd, __ATOMIC_RELEASE);
        read_count = (size_t)n;
      }
    }
  }

  rustauto_spin_unlock_irqrestore(&g_rtt_down_lock, irq_state);
  return read_count;
}

struct _rustauto_file {
  int fd;
};

static struct _rustauto_file g_stdin_file = {0};
static struct _rustauto_file g_stdout_file = {1};
static struct _rustauto_file g_stderr_file = {2};
FILE *const stdin = &g_stdin_file;
FILE *const stdout = &g_stdout_file;
FILE *const stderr = &g_stderr_file;

int fputc(int c, FILE *stream) {
  if (stream != stdout && stream != stderr)
    return EOF;
  return _rustauto_putc(c);
}

int fputs(const char *s, FILE *stream) {
  if (!s || (stream != stdout && stream != stderr))
    return EOF;
  size_t len = strlen(s);
  if (len == 0u)
    return 0;
  if (_rustauto_write(s, len) < len)
    return EOF;
  return 0;
}

size_t fwrite(const void *ptr, size_t size, size_t nmemb, FILE *stream) {
  if (!ptr || size == 0u || nmemb == 0u || (stream != stdout && stream != stderr))
    return 0u;
  if (nmemb > SIZE_MAX / size)
    return 0u;
  size_t total = size * nmemb;
  size_t written = _rustauto_write((const char *)ptr, total);
  return written / size;
}

size_t fread(void *ptr, size_t size, size_t nmemb, FILE *stream) {
  if (!ptr || size == 0u || nmemb == 0u || stream != stdin)
    return 0u;
  if (nmemb > SIZE_MAX / size)
    return 0u;
  size_t total = size * nmemb;
  size_t got = _rustauto_read((char *)ptr, total);
  return got / size;
}

int fflush(FILE *stream) {
  if (stream == NULL || stream == stdout || stream == stderr)
    return 0;
  return EOF;
}

int getchar(void) { return _rustauto_getc(); }

char *fgets(char *buf, int size, FILE *stream) {
  if (!buf || size <= 0)
    return NULL;
  if (stream != NULL && stream != stdin)
    return NULL;
  if (size == 1) {
    buf[0] = '\0';
    return buf;
  }

  if (rustauto_getc_is_overridden()) {
    int i = 0;
    while (i + 1 < size) {
      int ch = _rustauto_getc();
      if (ch == EOF)
        break;
      buf[i++] = (char)(unsigned char)ch;
      if (ch == '\n')
        break;
    }
    if (i == 0)
      return NULL;
    buf[i] = '\0';
    return buf;
  }

  uint32_t max_bytes = (uint32_t)(size - 1);
  uint32_t copied = 0u;
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_rtt_down_lock);

  SEGGER_RTT_BUFFER_DOWN *down = &_SEGGER_RTT.aDown[0];
  uint32_t buf_size = down->SizeOfBuffer;
  if (buf_size > 1u && down->pBuffer != NULL) {
    uint32_t wr = __atomic_load_n(&down->WrOff, __ATOMIC_ACQUIRE);
    uint32_t rd = __atomic_load_n(&down->RdOff, __ATOMIC_RELAXED);
    if (rd >= buf_size)
      rd = 0u;
    if (wr < buf_size && rd != wr) {
      uint32_t avail = (wr >= rd) ? (wr - rd) : (buf_size - rd + wr);
      uint32_t limit = (max_bytes < avail) ? max_bytes : avail;
      uint32_t tail = buf_size - rd;
      uint32_t first = (limit < tail) ? limit : tail;
      const char *seg1 = down->pBuffer + rd;
      const char *nl = (const char *)memchr(seg1, '\n', first);
      if (nl != NULL) {
        copied = (uint32_t)(nl - seg1) + 1u;
        memcpy(buf, seg1, copied);
      } else {
        memcpy(buf, seg1, first);
        copied = first;
        uint32_t rem = limit - first;
        if (rem > 0u) {
          const char *seg2 = down->pBuffer;
          nl = (const char *)memchr(seg2, '\n', rem);
          uint32_t second = (nl != NULL) ? ((uint32_t)(nl - seg2) + 1u) : rem;
          memcpy(buf + first, seg2, second);
          copied += second;
        }
      }

      uint32_t new_rd = rd + copied;
      if (new_rd >= buf_size)
        new_rd -= buf_size;
      __atomic_store_n(&down->RdOff, new_rd, __ATOMIC_RELEASE);
    }
  }

  rustauto_spin_unlock_irqrestore(&g_rtt_down_lock, irq_state);
  if (copied == 0u)
    return NULL;
  buf[copied] = '\0';
  return buf;
}
