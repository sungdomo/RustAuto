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

typedef struct _rustauto_file RaFile;
extern HostRttCb _SEGGER_RTT;
extern RaFile *const ra_stdin;
extern int ra_printf(const char *fmt, ...);
extern int ra_puts(const char *s);
extern int ra_getchar(void);
extern char *ra_fgets(char *buf, int size, RaFile *stream);
extern size_t _rustauto_write(const char *buf, size_t len);
extern size_t _rustauto_read(char *buf, size_t len);

static char g_custom_buf[128];
static size_t g_custom_len = 0;

static const char *g_custom_in = "XYZ";
static size_t g_custom_in_pos = 0;

/* Strong user override must replace weak RTT _rustauto_putc cleanly. */
int _rustauto_putc(int c) {
  if (g_custom_len + 1 < sizeof(g_custom_buf)) {
    g_custom_buf[g_custom_len++] = (char)c;
    g_custom_buf[g_custom_len] = '\0';
  }
  return c & 0xFF;
}

/* Strong user override must replace weak RTT _rustauto_getc cleanly. */
int _rustauto_getc(void) {
  if (g_custom_in[g_custom_in_pos] == '\0')
    return EOF;
  return (unsigned char)g_custom_in[g_custom_in_pos++];
}

int main(void) {
  int n = ra_printf("custom=%d", 99);
  assert(n == 9);
  assert(strcmp(g_custom_buf, "custom=99") == 0);
  /* Default RTT ring buffer must remain untouched when overridden. */
  assert(_SEGGER_RTT.aUp[0].WrOff == 0u);
  assert(_SEGGER_RTT.aUp[0].RdOff == 0u);

  /* ra_puts and _rustauto_write must also route through strong _rustauto_putc. */
  assert(ra_puts(" ok") == '\n');
  assert(_rustauto_write("batch!", 6u) == 6u);
  assert(_rustauto_write(NULL, 4u) == 0u);
  assert(_rustauto_write("ignored", 0u) == 0u);
  assert(strcmp(g_custom_buf, "custom=99 ok\nbatch!") == 0);
  assert(_SEGGER_RTT.aUp[0].WrOff == 0u);
  assert(_SEGGER_RTT.aUp[0].RdOff == 0u);

  /* ra_getchar and _rustauto_read must route through strong _rustauto_getc. */
  assert(ra_getchar() == 'X');
  char in_buf[8] = {0};
  assert(_rustauto_read(in_buf, sizeof(in_buf)) == 2u);
  assert(memcmp(in_buf, "YZ", 2u) == 0);
  assert(ra_getchar() == EOF);
  assert(_SEGGER_RTT.aDown[0].RdOff == 0u);

  /* ra_fgets must also route through strong _rustauto_getc without touching aDown[0]. */
  _SEGGER_RTT.aDown[0].pBuffer[0] = 'R';
  _SEGGER_RTT.aDown[0].pBuffer[1] = 'T';
  _SEGGER_RTT.aDown[0].pBuffer[2] = '\n';
  _SEGGER_RTT.aDown[0].RdOff = 0u;
  _SEGGER_RTT.aDown[0].WrOff = 3u;

  g_custom_in = "line1\nline2tail";
  g_custom_in_pos = 0u;
  char line_buf[16] = {0};
  assert(ra_fgets(line_buf, (int)sizeof(line_buf), ra_stdin) == line_buf);
  assert(strcmp(line_buf, "line1\n") == 0);
  assert(ra_fgets(line_buf, 6, ra_stdin) == line_buf);
  assert(strcmp(line_buf, "line2") == 0);
  assert(ra_fgets(line_buf, (int)sizeof(line_buf), ra_stdin) == line_buf);
  assert(strcmp(line_buf, "tail") == 0);
  assert(ra_fgets(line_buf, (int)sizeof(line_buf), ra_stdin) == NULL);
  assert(_SEGGER_RTT.aDown[0].RdOff == 0u);
  assert(_SEGGER_RTT.aDown[0].WrOff == 3u);

  printf("stdio_rtt_override_test: PASS\n");
  return 0;
}
