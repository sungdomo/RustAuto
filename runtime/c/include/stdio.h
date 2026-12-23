#ifndef _RUSTAUTO_STDIO_H
#define _RUSTAUTO_STDIO_H

#include <stdarg.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

#define EOF (-1)

int vsnprintf(char *buf, size_t size, const char *fmt, va_list ap);
int snprintf(char *buf, size_t size, const char *fmt, ...);
int vsprintf(char *buf, const char *fmt, va_list ap);
int sprintf(char *buf, const char *fmt, ...);

int _rustauto_putc(int c);
int putchar(int c);
int puts(const char *s);

#ifdef __cplusplus
}
#endif

#endif
