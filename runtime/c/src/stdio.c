#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

typedef struct {
  char *buf;
  size_t size;
  size_t pos;
} OutBuf;

static void out_ch(OutBuf *o, char ch) {
  if (o->pos + 1u < o->size)
    o->buf[o->pos] = ch;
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

  double aval = fabs(val);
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

  char ibuf[32];
  int ilen = fmt_u64_dec(ibuf, ipart);
  char fbuf[16];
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

int vsnprintf(char *buf, size_t size, const char *fmt, va_list ap) {
  OutBuf o = {buf, size, 0u};
  for (const char *p = fmt; *p != '\0'; ++p) {
    if (*p != '%') {
      out_ch(&o, *p);
      continue;
    }
    ++p;
    if (*p == '\0')
      break;
    if (*p == '%') {
      out_ch(&o, '%');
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
        out_pad(&o, ' ', pad);
      out_ch(&o, ch);
      if (left)
        out_pad(&o, ' ', pad);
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
        out_pad(&o, ' ', pad);
      for (int i = 0; i < slen; ++i)
        out_ch(&o, s[i]);
      if (left)
        out_pad(&o, ' ', pad);
      continue;
    }
    if (spec == 'f' || spec == 'F') {
      double dv = va_arg(ap, double);
      fmt_float(&o, dv, width, prec, left, zero, plus, space, spec == 'F');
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
        sval = (long long)va_arg(ap, size_t);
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
      out_ch(&o, '%');
      out_ch(&o, spec);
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
      out_pad(&o, ' ', pad);
    if (sign)
      out_ch(&o, sign);
    for (int i = 0; i < prefix_len; ++i)
      out_ch(&o, prefix[i]);
    if (!left && zero)
      out_pad(&o, '0', pad);
    out_pad(&o, '0', zprec);
    for (int i = n - 1; i >= 0; --i)
      out_ch(&o, tmp[i]);
    if (left)
      out_pad(&o, ' ', pad);
  }
  if (size > 0u) {
    size_t term = (o.pos < size) ? o.pos : (size - 1u);
    buf[term] = '\0';
  }
  return (int)o.pos;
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

__attribute__((weak)) int _rustauto_putc(int c) { return c & 0xFF; }

int putchar(int c) { return _rustauto_putc(c); }

int puts(const char *s) {
  if (!s)
    return EOF;
  while (*s != '\0') {
    if (_rustauto_putc((unsigned char)*s) == EOF)
      return EOF;
    ++s;
  }
  return _rustauto_putc('\n');
}
