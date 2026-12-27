#include <assert.h>
#include <setjmp.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

/* Matching layout for runtime/c/include/stdio.h SEGGER RTT structs. */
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
extern volatile uint32_t _rustauto_rtt_dropped;
extern int _rustauto_putc(int c);
extern int ra_putchar(int c);
extern int ra_puts(const char *s);
extern int ra_printf(const char *fmt, ...);
extern int ra_vprintf(const char *fmt, va_list ap);
extern void ra_assert_fail(const char *expr, const char *file, int line, const char *func);

/* Minimal linker symbols referenced by crt_start.c when compiled on host. */
void (*__init_array_start[1])(void) = {0};
void (*__init_array_end[1])(void) = {0};
void (*__fini_array_start[1])(void) = {0};
void (*__fini_array_end[1])(void) = {0};

static jmp_buf g_abort_jmp;
static int g_abort_called = 0;

void ra_abort(void) {
  g_abort_called = 1;
  longjmp(g_abort_jmp, 1);
}

static size_t drain_rtt(char *dst, size_t cap) {
  HostRttUp *up = &_SEGGER_RTT.aUp[0];
  uint32_t size = up->SizeOfBuffer;
  uint32_t rd = up->RdOff;
  uint32_t wr = up->WrOff;
  size_t n = 0;
  while (rd != wr && n + 1 < cap) {
    dst[n++] = up->pBuffer[rd];
    rd = (rd + 1u < size) ? (rd + 1u) : 0u;
  }
  up->RdOff = rd;
  dst[n] = '\0';
  return n;
}

static int call_vprintf(const char *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  int ret = ra_vprintf(fmt, ap);
  va_end(ap);
  return ret;
}

static void test_rtt_header_and_printf(void) {
  assert(memcmp(_SEGGER_RTT.acID, "SEGGER RTT\0\0\0\0\0\0", 16) == 0);
  assert(_SEGGER_RTT.MaxNumUpBuffers == 1);
  assert(_SEGGER_RTT.MaxNumDownBuffers == 0);
  assert(_SEGGER_RTT.aUp[0].SizeOfBuffer == 1024u);
  assert(_SEGGER_RTT.aUp[0].pBuffer != NULL);
  assert(strcmp(_SEGGER_RTT.aUp[0].sName, "Terminal") == 0);

  int n1 = ra_printf("demo=%d hex=0x%x ", 42, 0x2au);
  assert(n1 == 17);
  int n2 = call_vprintf("s=%s", "ok");
  assert(n2 == 4);
  assert(ra_putchar('!') == '!');
  assert(ra_puts("") == '\n');

  char out[256];
  size_t got = drain_rtt(out, sizeof(out));
  assert(got == 23);
  assert(strcmp(out, "demo=42 hex=0x2a s=ok!\n") == 0);
}

static void test_rtt_nonblocking_skip_on_full(void) {
  /* Write more than the 1024-byte ring buffer without a host reader attached. */
  HostRttUp *up = &_SEGGER_RTT.aUp[0];
  const uint32_t size = up->SizeOfBuffer;
  const uint32_t initial_rd = up->RdOff;
  const uint32_t initial_dropped = _rustauto_rtt_dropped;
  const uint32_t overflow = 300u;
  const uint32_t capacity = size - 1u;
  const uint32_t total = capacity + overflow;

  assert(up->Flags == 0u);
  for (uint32_t i = 0; i < total; ++i) {
    char ch = (char)('A' + (i % 26u));
    assert(_rustauto_putc((unsigned char)ch) == (unsigned char)ch);
  }

  /* Target must never mutate host-owned RdOff and must count dropped bytes. */
  assert(up->RdOff == initial_rd);
  assert(_rustauto_rtt_dropped - initial_dropped == overflow);

  char out[2048];
  size_t got = drain_rtt(out, sizeof(out));
  /* Ring buffer holds the oldest SizeOfBuffer - 1 bytes (incoming bytes skipped). */
  assert(got == (size_t)capacity);
  for (size_t i = 0; i < got; ++i) {
    char expected = (char)('A' + ((uint32_t)i % 26u));
    assert(out[i] == expected);
  }

  /* Once the host drains the ring buffer, subsequent writes succeed cleanly. */
  assert(_rustauto_putc('Z') == 'Z');
  assert(_rustauto_rtt_dropped - initial_dropped == overflow);
  got = drain_rtt(out, sizeof(out));
  assert(got == 1u);
  assert(out[0] == 'Z');
}

static void test_assert_fail_emits_location(void) {
  g_abort_called = 0;
  if (setjmp(g_abort_jmp) == 0) {
    ra_assert_fail("x > 0", "foo.c", 123, "check_x");
    assert(0 && "ra_assert_fail must not return");
  }
  assert(g_abort_called == 1);

  char out[256];
  size_t got = drain_rtt(out, sizeof(out));
  assert(got > 0);
  assert(strcmp(out, "Assertion failed: x > 0, file foo.c, line 123, function check_x\n") == 0);
}

int main(void) {
  test_rtt_header_and_printf();
  test_rtt_nonblocking_skip_on_full();
  test_assert_fail_emits_location();
  printf("stdio_rtt_test: PASS\n");
  return 0;
}
