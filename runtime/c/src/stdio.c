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

static int fmt_uint(char *tmp, unsigned long long val, unsigned base, int upper) {
  const char *digits = upper ? "0123456789ABCDEF" : "0123456789abcdef";
  int n = 0;
  if (val == 0) {
    tmp[n++] = '0';
    return n;
  }
  while (val != 0) {
    tmp[n++] = digits[val % base];
    val /= base;
  }
  return n;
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
    while (*p == '-' || *p == '0') {
      if (*p == '-')
        left = 1;
      if (*p == '0')
        zero = 1;
      ++p;
    }
    if (left)
      zero = 0;

    int width = 0;
    while (*p >= '0' && *p <= '9') {
      width = width * 10 + (*p - '0');
      ++p;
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
      int pad = width - slen;
      if (!left)
        out_pad(&o, ' ', pad);
      for (int i = 0; i < slen; ++i)
        out_ch(&o, s[i]);
      if (left)
        out_pad(&o, ' ', pad);
      continue;
    }

    unsigned long long uval = 0;
    unsigned base = 10u;
    int upper = 0;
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
        uval = (unsigned long long)sval;
      }
      base = 10u;
    } else if (spec == 'u' || spec == 'x' || spec == 'X') {
      if (len_mod == 2)
        uval = va_arg(ap, unsigned long long);
      else if (len_mod == 1)
        uval = va_arg(ap, unsigned long);
      else if (len_mod == 3)
        uval = va_arg(ap, size_t);
      else
        uval = va_arg(ap, unsigned int);
      if (spec == 'x' || spec == 'X') {
        base = 16u;
        upper = (spec == 'X');
      }
    } else if (spec == 'p') {
      uval = (uintptr_t)va_arg(ap, void *);
      base = 16u;
      prefix = "0x";
      prefix_len = 2;
    } else {
      out_ch(&o, '%');
      out_ch(&o, spec);
      continue;
    }

    n = fmt_uint(tmp, uval, base, upper);
    int total = (sign ? 1 : 0) + prefix_len + n;
    int pad = width - total;
    if (!left && !zero)
      out_pad(&o, ' ', pad);
    if (sign)
      out_ch(&o, sign);
    for (int i = 0; i < prefix_len; ++i)
      out_ch(&o, prefix[i]);
    if (!left && zero)
      out_pad(&o, '0', pad);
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
