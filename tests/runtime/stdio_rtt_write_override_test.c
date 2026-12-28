#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

typedef struct {
  const char *sName;
  char *pBuffer;
  uint32_t SizeOfBuffer;
  volatile uint32_t WrOff;
  volatile uint32_t RdOff;
  uint32_t Flags;
} HostRttUp;

typedef struct {
  char acID[16];
  int32_t MaxNumUpBuffers;
  int32_t MaxNumDownBuffers;
  HostRttUp aUp[1];
  HostRttUp aDown[1];
} HostRttCb;

extern HostRttCb _SEGGER_RTT;
extern int ra_printf(const char *fmt, ...);
extern int ra_puts(const char *s);
extern size_t _rustauto_write(const char *buf, size_t len);

static char g_write_buf[256];
static size_t g_write_len = 0u;
static size_t g_write_calls = 0u;

/* Strong user override must replace weak RTT _rustauto_write directly. */
size_t _rustauto_write(const char *buf, size_t len) {
  ++g_write_calls;
  if (!buf || len == 0u)
    return 0u;
  size_t avail = sizeof(g_write_buf) - 1u - g_write_len;
  size_t copy = (len < avail) ? len : avail;
  if (copy > 0u) {
    memcpy(g_write_buf + g_write_len, buf, copy);
    g_write_len += copy;
    g_write_buf[g_write_len] = '\0';
  }
  return len;
}

int main(void) {
  int n = ra_printf("batched=%d ", 123);
  assert(n == 12);
  assert(ra_puts("hello") == '\n');
  assert(_rustauto_write("direct", 6u) == 6u);

  assert(strcmp(g_write_buf, "batched=123 hello\ndirect") == 0);
  /* Each of ra_printf (<128B), ra_puts (<128B), and _rustauto_write is 1 batched call. */
  assert(g_write_calls == 3u);
  /* Default RTT ring buffer must remain untouched when overridden. */
  assert(_SEGGER_RTT.aUp[0].WrOff == 0u);
  assert(_SEGGER_RTT.aUp[0].RdOff == 0u);

  printf("stdio_rtt_write_override_test: PASS\n");
  return 0;
}
