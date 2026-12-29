#ifndef _RUSTAUTO_STDIO_H
#define _RUSTAUTO_STDIO_H

#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define EOF (-1)

#ifndef RUSTAUTO_RTT_BUFFER_SIZE
#define RUSTAUTO_RTT_BUFFER_SIZE 1024u
#endif

#ifndef RUSTAUTO_RTT_DOWN_BUFFER_SIZE
#define RUSTAUTO_RTT_DOWN_BUFFER_SIZE 256u
#endif

typedef struct {
  const char *sName;
  char *pBuffer;
  uint32_t SizeOfBuffer;
  volatile uint32_t WrOff;
  volatile uint32_t RdOff;
  uint32_t Flags;
} SEGGER_RTT_BUFFER_UP;

typedef struct {
  const char *sName;
  char *pBuffer;
  uint32_t SizeOfBuffer;
  volatile uint32_t WrOff;
  volatile uint32_t RdOff;
  uint32_t Flags;
} SEGGER_RTT_BUFFER_DOWN;

typedef struct {
  char acID[16];
  int32_t MaxNumUpBuffers;
  int32_t MaxNumDownBuffers;
  SEGGER_RTT_BUFFER_UP aUp[1];
  SEGGER_RTT_BUFFER_DOWN aDown[1];
} SEGGER_RTT_CB;

extern SEGGER_RTT_CB _SEGGER_RTT;

typedef struct _rustauto_file FILE;
extern FILE *const stdin;
extern FILE *const stdout;
extern FILE *const stderr;

int vsnprintf(char *buf, size_t size, const char *fmt, va_list ap);
int snprintf(char *buf, size_t size, const char *fmt, ...);
int vsprintf(char *buf, const char *fmt, va_list ap);
int sprintf(char *buf, const char *fmt, ...);
int vprintf(const char *fmt, va_list ap);
int printf(const char *fmt, ...);
int vfprintf(FILE *stream, const char *fmt, va_list ap);
int fprintf(FILE *stream, const char *fmt, ...);
int vsscanf(const char *str, const char *fmt, va_list ap);
int sscanf(const char *str, const char *fmt, ...);

int _rustauto_putc(int c);
size_t _rustauto_write(const char *buf, size_t len);
int _rustauto_getc(void);
size_t _rustauto_read(char *buf, size_t len);
int putchar(int c);
int puts(const char *s);
int fputc(int c, FILE *stream);
int fputs(const char *s, FILE *stream);
size_t fwrite(const void *ptr, size_t size, size_t nmemb, FILE *stream);
size_t fread(void *ptr, size_t size, size_t nmemb, FILE *stream);
int fflush(FILE *stream);
int getchar(void);
char *fgets(char *buf, int size, FILE *stream);

#ifdef __cplusplus
}
#endif

#endif
