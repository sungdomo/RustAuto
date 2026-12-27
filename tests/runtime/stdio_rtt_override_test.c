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
} HostRttCb;

extern HostRttCb _SEGGER_RTT;
extern int ra_printf(const char *fmt, ...);

static char g_custom_buf[128];
static size_t g_custom_len = 0;

/* Strong user override must replace weak RTT _rustauto_putc cleanly. */
int _rustauto_putc(int c) {
  if (g_custom_len + 1 < sizeof(g_custom_buf)) {
    g_custom_buf[g_custom_len++] = (char)c;
    g_custom_buf[g_custom_len] = '\0';
  }
  return c & 0xFF;
}

int main(void) {
  int n = ra_printf("custom=%d", 99);
  assert(n == 9);
  assert(strcmp(g_custom_buf, "custom=99") == 0);
  /* Default RTT ring buffer must remain untouched when overridden. */
  assert(_SEGGER_RTT.aUp[0].WrOff == 0u);
  assert(_SEGGER_RTT.aUp[0].RdOff == 0u);
  printf("stdio_rtt_override_test: PASS\n");
  return 0;
}
