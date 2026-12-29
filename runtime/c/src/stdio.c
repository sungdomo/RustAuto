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
  } else if (o->pos + 1u < o->size) {
    o->buf[o->pos] = ch;
  }
  ++o->pos;
}

static void out_pad(OutBuf *o, char ch, int count) {
  while (count > 0) {
    out_ch(o, ch);
    --count;
  }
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

static void fmt_float(OutBuf *o, double val, int width, int prec, int left,
                      int zero, int plus, int space, int upper) {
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
    const char *s = isnan(aval) ? (upper ? "NAN" : "nan") : (upper ? "INF" : "inf");
    int slen = 3 + (sign ? 1 : 0);
    int pad = width - slen;
    if (!left)
      out_pad(o, ' ', pad);
    if (sign)
      out_ch(o, sign);
    for (int i = 0; i < 3; ++i)
      out_ch(o, s[i]);
    if (left)
      out_pad(o, ' ', pad);
    return;
  }

  char ibuf[320];
  int ilen = 0;
  char fbuf[16];
  if (aval >= 18446744073709551616.0) {
    /* Extract integer digits without (unsigned long long)aval overflow UB. */
    double rem = aval;
    double p10 = 1.0;
    int exp10 = 0;
    while (p10 * 10.0 <= rem && exp10 < 308) {
      p10 *= 10.0;
      ++exp10;
    }
    while (exp10 >= 0 && ilen < (int)sizeof(ibuf)) {
      int digit = 0;
      while (rem >= p10 && digit < 9) {
        rem -= p10;
        ++digit;
      }
      ibuf[ilen++] = (char)('0' + digit);
      p10 /= 10.0;
      --exp10;
    }
    for (int l = 0, r = ilen - 1; l < r; ++l, --r) {
      char tmp_c = ibuf[l];
      ibuf[l] = ibuf[r];
      ibuf[r] = tmp_c;
    }
    for (int i = 0; i < prec; ++i)
      fbuf[i] = '0';
  } else {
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

    ilen = fmt_u64_dec(ibuf, ipart);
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
  }

  int total = (sign ? 1 : 0) + ilen + (prec > 0 ? 1 + prec : 0);
  int pad = width - total;
  if (!left && !zero)
    out_pad(o, ' ', pad);
  if (sign)
    out_ch(o, sign);
  if (!left && zero)
    out_pad(o, '0', pad);
  for (int i = ilen - 1; i >= 0; --i)
    out_ch(o, ibuf[i]);
  if (prec > 0) {
    out_ch(o, '.');
    for (int i = 0; i < prec; ++i)
      out_ch(o, fbuf[i]);
  }
  if (left)
    out_pad(o, ' ', pad);
}

static int vformat_out(OutBuf *op, const char *fmt, va_list ap) {
  for (const char *p = fmt; *p != '\0'; ++p) {
    if (*p != '%') {
      out_ch(op, *p);
      continue;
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
    while (*p == '-' || *p == '0' || *p == '+' || *p == ' ') {
      if (*p == '-')
        left = 1;
      if (*p == '0')
        zero = 1;
      if (*p == '+')
        plus = 1;
      if (*p == ' ')
        space = 1;
      ++p;
    }
    if (left)
      zero = 0;
    if (plus)
      space = 0;

    int width = 0;
    while (*p >= '0' && *p <= '9') {
      width = width * 10 + (*p - '0');
      ++p;
    }

    int prec = -1;
    if (*p == '.') {
      ++p;
      prec = 0;
      while (*p >= '0' && *p <= '9') {
        prec = prec * 10 + (*p - '0');
        ++p;
      }
    }

    int len_mod = 0; /* 0=int, 1=long, 2=long long, 3=size_t */
    if (*p == 'l') {
      ++p;
      if (*p == 'l') {
        len_mod = 2;
        ++p;
      } else {
        len_mod = 1;
      }
    } else if (*p == 'z') {
      len_mod = 3;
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
      int slen = (int)strlen(s);
      if (prec >= 0 && prec < slen)
        slen = prec;
      int pad = width - slen;
      if (!left)
        out_pad(op, ' ', pad);
      for (int i = 0; i < slen; ++i)
        out_ch(op, s[i]);
      if (left)
        out_pad(op, ' ', pad);
      continue;
    }
    if (spec == 'f' || spec == 'F') {
      double dv = va_arg(ap, double);
      fmt_float(op, dv, width, prec, left, zero, plus, space, spec == 'F');
      continue;
    }

    unsigned long long uval = 0;
    if (spec == 'd' || spec == 'i') {
      long long sval = 0;
      if (len_mod == 2)
        sval = va_arg(ap, long long);
      else if (len_mod == 1)
        sval = va_arg(ap, long);
      else if (len_mod == 3)
        sval = (long long)va_arg(ap, ptrdiff_t);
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
    } else if (spec == 'u' || spec == 'x' || spec == 'X') {
      if (len_mod == 2)
        uval = va_arg(ap, unsigned long long);
      else if (len_mod == 1)
        uval = va_arg(ap, unsigned long);
      else if (len_mod == 3)
        uval = va_arg(ap, size_t);
      else
        uval = va_arg(ap, unsigned int);
      if (spec == 'u')
        n = fmt_u64_dec(tmp, uval);
      else
        n = fmt_hex(tmp, uval, spec == 'X');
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
    if (prec >= 0)
      zero = 0;
    int total = (sign ? 1 : 0) + prefix_len + zprec + n;
    int pad = width - total;
    if (!left && !zero)
      out_pad(op, ' ', pad);
    if (sign)
      out_ch(op, sign);
    for (int i = 0; i < prefix_len; ++i)
      out_ch(op, prefix[i]);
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
static rustauto_spinlock_t g_rtt_lock = RUSTAUTO_SPINLOCK_INIT;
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
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_rtt_lock);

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

  rustauto_spin_unlock_irqrestore(&g_rtt_lock, irq_state);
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

  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_rtt_lock);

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

  rustauto_spin_unlock_irqrestore(&g_rtt_lock, irq_state);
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
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_rtt_lock);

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

  rustauto_spin_unlock_irqrestore(&g_rtt_lock, irq_state);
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
  uint32_t irq_state = rustauto_spin_lock_irqsave(&g_rtt_lock);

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

  rustauto_spin_unlock_irqrestore(&g_rtt_lock, irq_state);
  return read_count;
}

struct _rustauto_file {
  int fd;
};

static struct _rustauto_file g_stdin_file = {0};
FILE *const stdin = &g_stdin_file;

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
