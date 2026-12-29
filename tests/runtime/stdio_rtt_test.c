#include <assert.h>
#include <pthread.h>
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
  HostRttUp aDown[1];
} HostRttCb;

extern HostRttCb _SEGGER_RTT;
extern volatile uint32_t _rustauto_rtt_dropped;
extern int _rustauto_putc(int c);
extern size_t _rustauto_write(const char *buf, size_t len);
extern int _rustauto_getc(void);
extern size_t _rustauto_read(char *buf, size_t len);
extern int ra_putchar(int c);
extern int ra_puts(const char *s);
extern int ra_getchar(void);
typedef struct _rustauto_file RaFile;
extern RaFile *const ra_stdin;
extern RaFile *const ra_stdout;
extern RaFile *const ra_stderr;
extern char *ra_fgets(char *buf, int size, RaFile *stream);
extern int ra_printf(const char *fmt, ...);
extern int ra_vprintf(const char *fmt, va_list ap);
extern int ra_fprintf(RaFile *stream, const char *fmt, ...);
extern int ra_vfprintf(RaFile *stream, const char *fmt, va_list ap);
extern int ra_fputc(int c, RaFile *stream);
extern int ra_fputs(const char *s, RaFile *stream);
extern size_t ra_fwrite(const void *ptr, size_t size, size_t nmemb, RaFile *stream);
extern size_t ra_fread(void *ptr, size_t size, size_t nmemb, RaFile *stream);
extern int ra_fflush(RaFile *stream);
extern void ra_assert_fail(const char *expr, const char *file, int line, const char *func);

/* Minimal linker symbols referenced by crt_start.c when compiled on host. */
void (*__init_array_start[1])(void) = {0};
void (*__init_array_end[1])(void) = {0};
void (*__fini_array_start[1])(void) = {0};
void (*__fini_array_end[1])(void) = {0};

static jmp_buf g_abort_jmp;
static int g_abort_called = 0;

static volatile uint32_t g_irq_save_count = 0u;
static volatile uint32_t g_irq_restore_count = 0u;

uint32_t rustauto_test_irq_disable_save(void) {
  __atomic_fetch_add(&g_irq_save_count, 1u, __ATOMIC_RELAXED);
  return 1u;
}

void rustauto_test_irq_restore(uint32_t state) {
  (void)state;
  __atomic_fetch_add(&g_irq_restore_count, 1u, __ATOMIC_RELAXED);
}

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
  assert(_SEGGER_RTT.MaxNumDownBuffers == 1);
  assert(_SEGGER_RTT.aUp[0].SizeOfBuffer == 1024u);
  assert(_SEGGER_RTT.aUp[0].pBuffer != NULL);
  assert(strcmp(_SEGGER_RTT.aUp[0].sName, "Terminal") == 0);
  assert(_SEGGER_RTT.aDown[0].SizeOfBuffer == 256u);
  assert(_SEGGER_RTT.aDown[0].pBuffer != NULL);
  assert(strcmp(_SEGGER_RTT.aDown[0].sName, "Terminal") == 0);
  assert(_SEGGER_RTT.aDown[0].Flags == 0u);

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

static void reset_rtt_state(uint32_t rd, uint32_t wr) {
  HostRttUp *up = &_SEGGER_RTT.aUp[0];
  uint32_t size = up->SizeOfBuffer;
  for (uint32_t i = 0u; i < size; ++i)
    up->pBuffer[i] = (char)('a' + (i % 26u));
  up->RdOff = rd;
  up->WrOff = wr;
}

static void check_write_parity_case(uint32_t init_rd, uint32_t init_wr, size_t write_len) {
  char payload[4200];
  assert(write_len <= sizeof(payload));
  for (size_t i = 0u; i < write_len; ++i)
    payload[i] = (char)(33 + (int)((i * 31u + init_wr) % 90u));

  /* Reference run via per-byte _rustauto_putc. */
  reset_rtt_state(init_rd, init_wr);
  for (size_t i = 0u; i < write_len; ++i)
    assert(_rustauto_putc((unsigned char)payload[i]) == (unsigned char)payload[i]);
  uint32_t exp_wr = _SEGGER_RTT.aUp[0].WrOff;
  uint32_t exp_rd = _SEGGER_RTT.aUp[0].RdOff;
  char exp_out[2048];
  size_t exp_got = drain_rtt(exp_out, sizeof(exp_out));

  /* Batched run via _rustauto_write from identical initial state. */
  reset_rtt_state(init_rd, init_wr);
  size_t ret = _rustauto_write(payload, write_len);
  assert(ret == write_len);
  uint32_t act_wr = _SEGGER_RTT.aUp[0].WrOff;
  uint32_t act_rd = _SEGGER_RTT.aUp[0].RdOff;
  char act_out[2048];
  size_t act_got = drain_rtt(act_out, sizeof(act_out));

  assert(act_wr == exp_wr);
  assert(act_rd == exp_rd);
  assert(act_got == exp_got);
  assert(memcmp(act_out, exp_out, act_got) == 0);
}

static void test_rustauto_write_parity_with_putc(void) {
  const uint32_t size = _SEGGER_RTT.aUp[0].SizeOfBuffer;
  const uint32_t cap = size - 1u;

  /* NULL / zero-length writes must be no-ops. */
  reset_rtt_state(17u, 42u);
  assert(_rustauto_write(NULL, 16u) == 0u);
  assert(_rustauto_write("abc", 0u) == 0u);
  assert(_SEGGER_RTT.aUp[0].RdOff == 17u);
  assert(_SEGGER_RTT.aUp[0].WrOff == 42u);

  /* Zero-length, partial, wrap-around, exact-capacity, overflow-by-1, partial-full drop, multi-buffer overflow. */
  check_write_parity_case(0u, 0u, 0u);
  check_write_parity_case(0u, 0u, 1u);
  check_write_parity_case(0u, 0u, 64u);
  check_write_parity_case(10u, 50u, 100u);
  check_write_parity_case(900u, 990u, 100u);
  check_write_parity_case(0u, 0u, cap);
  check_write_parity_case(333u, 333u, cap);
  check_write_parity_case(0u, 0u, size);
  check_write_parity_case(500u, 500u, size);
  check_write_parity_case(20u, 900u, 200u);
  check_write_parity_case(950u, 100u, 900u);
  check_write_parity_case(1000u, 999u, 50u);
  check_write_parity_case(0u, 0u, (size_t)size * 3u + 73u);
  check_write_parity_case(777u, 999u, (size_t)size * 4u + 19u);
  check_write_parity_case(0u, cap, (size_t)size * 2u);
}

static void test_vprintf_and_puts_batched(void) {
  reset_rtt_state(0u, 0u);
  assert(ra_puts(NULL) == EOF);

  /* Long formatted string (> 128B stack chunk) exercises multiple flushes + remainder. */
  char long_str[300];
  for (size_t i = 0u; i < sizeof(long_str) - 1u; ++i)
    long_str[i] = (char)('0' + (i % 10u));
  long_str[sizeof(long_str) - 1u] = '\0';

  int n = ra_printf("[%s]", long_str);
  assert(n == (int)(sizeof(long_str) - 1u + 2u));

  char out[512];
  size_t got = drain_rtt(out, sizeof(out));
  assert(got == (size_t)n);
  assert(out[0] == '[');
  assert(memcmp(out + 1, long_str, sizeof(long_str) - 1u) == 0);
  assert(out[got - 1u] == ']');

  /* Long puts (> 128B) and short puts. */
  assert(ra_puts(long_str) == '\n');
  got = drain_rtt(out, sizeof(out));
  assert(got == sizeof(long_str));
  assert(memcmp(out, long_str, sizeof(long_str) - 1u) == 0);
  assert(out[got - 1u] == '\n');

  assert(ra_puts("short") == '\n');
  got = drain_rtt(out, sizeof(out));
  assert(got == 6u);
  assert(strcmp(out, "short\n") == 0);
}

#define CONC_THREADS 4u
#define CONC_CHUNKS_PER_THREAD 15u
#define CONC_CHUNK_LEN 16u
#define CONC_ROUNDS 50u

typedef struct {
  unsigned int tid;
  pthread_barrier_t *start_barrier;
  pthread_barrier_t *end_barrier;
} ConcArg;

static void *conc_writer_thread(void *arg) {
  ConcArg *ca = (ConcArg *)arg;
  char chunk[CONC_CHUNK_LEN];
  memset(chunk, (int)('A' + ca->tid), sizeof(chunk));

  for (unsigned int r = 0u; r < CONC_ROUNDS; ++r) {
    pthread_barrier_wait(ca->start_barrier);
    for (unsigned int c = 0u; c < CONC_CHUNKS_PER_THREAD; ++c)
      assert(_rustauto_write(chunk, sizeof(chunk)) == sizeof(chunk));
    pthread_barrier_wait(ca->end_barrier);
  }
  return NULL;
}

static void test_rustauto_write_concurrent_chunk_integrity(void) {
  pthread_barrier_t start_barrier;
  pthread_barrier_t end_barrier;
  assert(pthread_barrier_init(&start_barrier, NULL, CONC_THREADS + 1u) == 0);
  assert(pthread_barrier_init(&end_barrier, NULL, CONC_THREADS + 1u) == 0);

  pthread_t threads[CONC_THREADS];
  ConcArg args[CONC_THREADS];
  for (unsigned int t = 0u; t < CONC_THREADS; ++t) {
    args[t].tid = t;
    args[t].start_barrier = &start_barrier;
    args[t].end_barrier = &end_barrier;
    assert(pthread_create(&threads[t], NULL, conc_writer_thread, &args[t]) == 0);
  }

  const size_t expected_total = CONC_THREADS * CONC_CHUNKS_PER_THREAD * CONC_CHUNK_LEN;
  char out[1024];

  for (unsigned int r = 0u; r < CONC_ROUNDS; ++r) {
    reset_rtt_state(0u, 0u);
    pthread_barrier_wait(&start_barrier);
    pthread_barrier_wait(&end_barrier);

    size_t got = drain_rtt(out, sizeof(out));
    assert(got == expected_total);

    size_t counts[CONC_THREADS] = {0u};
    for (size_t off = 0u; off < got; off += CONC_CHUNK_LEN) {
      char tag = out[off];
      assert(tag >= 'A' && tag < (char)('A' + CONC_THREADS));
      for (size_t j = 1u; j < CONC_CHUNK_LEN; ++j)
        assert(out[off + j] == tag);
      counts[(unsigned int)(tag - 'A')] += CONC_CHUNK_LEN;
    }
    for (unsigned int t = 0u; t < CONC_THREADS; ++t)
      assert(counts[t] == CONC_CHUNKS_PER_THREAD * CONC_CHUNK_LEN);
  }

  for (unsigned int t = 0u; t < CONC_THREADS; ++t)
    assert(pthread_join(threads[t], NULL) == 0);

  pthread_barrier_destroy(&start_barrier);
  pthread_barrier_destroy(&end_barrier);
}

static size_t feed_rtt_down(const char *src, size_t len) {
  HostRttUp *down = &_SEGGER_RTT.aDown[0];
  uint32_t size = down->SizeOfBuffer;
  uint32_t wr = down->WrOff;
  uint32_t rd = down->RdOff;
  size_t pushed = 0u;
  while (pushed < len) {
    uint32_t next_wr = (wr + 1u < size) ? (wr + 1u) : 0u;
    if (next_wr == rd)
      break;
    down->pBuffer[wr] = src[pushed++];
    wr = next_wr;
  }
  down->WrOff = wr;
  return pushed;
}

static void test_rtt_down_getc_read_and_fgets(void) {
  HostRttUp *down = &_SEGGER_RTT.aDown[0];
  const uint32_t size = down->SizeOfBuffer;
  down->WrOff = 0u;
  down->RdOff = 0u;

  /* Empty down buffer is non-blocking and returns EOF / 0 / NULL. */
  assert(_rustauto_getc() == EOF);
  assert(ra_getchar() == EOF);
  char buf[64];
  assert(_rustauto_read(buf, sizeof(buf)) == 0u);
  assert(_rustauto_read(NULL, 8u) == 0u);
  assert(_rustauto_read(buf, 0u) == 0u);
  assert(ra_fgets(buf, (int)sizeof(buf), ra_stdin) == NULL);

  /* Basic getchar / _rustauto_getc. */
  assert(feed_rtt_down("Hi!", 3u) == 3u);
  assert(ra_getchar() == 'H');
  assert(_rustauto_getc() == 'i');
  assert(ra_getchar() == '!');
  assert(ra_getchar() == EOF);
  assert(down->RdOff == 3u);
  assert(down->WrOff == 3u);

  /* Wraparound _rustauto_read across the end of the ring buffer. */
  down->RdOff = size - 4u;
  down->WrOff = size - 4u;
  const char *msg = "0123456789ABCDEF";
  assert(feed_rtt_down(msg, 16u) == 16u);
  assert(down->WrOff == 12u);
  memset(buf, 0, sizeof(buf));
  assert(_rustauto_read(buf, 10u) == 10u);
  assert(memcmp(buf, "0123456789", 10u) == 0);
  assert(down->RdOff == 6u);
  assert(_rustauto_read(buf, 32u) == 6u);
  assert(memcmp(buf, "ABCDEF", 6u) == 0);
  assert(down->RdOff == 12u);
  assert(_rustauto_read(buf, 4u) == 0u);

  /* fgets reads lines through '\n', stops at size-1, and handles EOF. */
  down->RdOff = 0u;
  down->WrOff = 0u;
  assert(feed_rtt_down("cmd1\ncmd2", 9u) == 9u);
  assert(ra_fgets(buf, (int)sizeof(buf), ra_stdin) == buf);
  assert(strcmp(buf, "cmd1\n") == 0);
  assert(ra_fgets(buf, 4, ra_stdin) == buf);
  assert(strcmp(buf, "cmd") == 0);
  assert(ra_fgets(buf, (int)sizeof(buf), ra_stdin) == buf);
  assert(strcmp(buf, "2") == 0);
  assert(ra_fgets(buf, (int)sizeof(buf), ra_stdin) == NULL);
  assert(ra_fgets(buf, 1, ra_stdin) == buf);
  assert(buf[0] == '\0');
  assert(ra_fgets(buf, 0, ra_stdin) == NULL);
  assert(ra_fgets(NULL, 8, ra_stdin) == NULL);

  /* Corrupted host WrOff >= size must not be mutated and returns EOF / 0. */
  down->RdOff = 0u;
  down->WrOff = size + 5u;
  assert(_rustauto_getc() == EOF);
  assert(_rustauto_read(buf, 4u) == 0u);
  assert(down->WrOff == size + 5u);
  down->WrOff = 0u;
}

static int call_vfprintf(RaFile *stream, const char *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  int ret = ra_vfprintf(stream, fmt, ap);
  va_end(ap);
  return ret;
}

static void test_standard_streams_io(void) {
  reset_rtt_state(0u, 0u);
  HostRttUp *down = &_SEGGER_RTT.aDown[0];
  down->RdOff = 0u;
  down->WrOff = 0u;

  /* Standard stream pointers are distinct and non-NULL. */
  assert(ra_stdin != NULL && ra_stdout != NULL && ra_stderr != NULL);
  assert(ra_stdin != ra_stdout && ra_stdin != ra_stderr && ra_stdout != ra_stderr);

  /* fprintf / vfprintf on stdout and stderr. */
  assert(ra_fprintf(ra_stdout, "out=%d ", 7) == 6);
  assert(ra_fprintf(ra_stderr, "err=%s ", "warn") == 9);
  assert(call_vfprintf(ra_stdout, "v=%#x ", 0x1au) == 7);
  assert(call_vfprintf(ra_stderr, "e=%.1e", 25.0) == 9);

  char out[512];
  size_t got = drain_rtt(out, sizeof(out));
  assert(got == 31u);
  assert(strcmp(out, "out=7 err=warn v=0x1a e=2.5e+01") == 0);

  /* fputs (no trailing newline) and fputc on stdout and stderr. */
  assert(ra_fputs("alpha", ra_stdout) == 0);
  assert(ra_fputc(':', ra_stdout) == ':');
  assert(ra_fputs("beta", ra_stderr) == 0);
  assert(ra_fputc('!', ra_stderr) == '!');
  assert(ra_fputs("", ra_stdout) == 0);
  got = drain_rtt(out, sizeof(out));
  assert(got == 11u);
  assert(strcmp(out, "alpha:beta!") == 0);

  /* fwrite on stdout and stderr (single-byte and multi-byte items). */
  const char wdata[] = "ABCDEFGH";
  assert(ra_fwrite(wdata, 1u, 4u, ra_stdout) == 4u);
  assert(ra_fwrite(wdata + 4, 2u, 2u, ra_stderr) == 2u);
  got = drain_rtt(out, sizeof(out));
  assert(got == 8u);
  assert(strcmp(out, "ABCDEFGH") == 0);

  /* fread on stdin via RTT down buffer (complete items and partial item truncation). */
  assert(feed_rtt_down("1234567", 7u) == 7u);
  char rbuf[16];
  memset(rbuf, 0, sizeof(rbuf));
  assert(ra_fread(rbuf, 2u, 2u, ra_stdin) == 2u);
  assert(memcmp(rbuf, "1234", 4u) == 0);
  assert(ra_fread(rbuf, 2u, 4u, ra_stdin) == 1u); /* 3 bytes left -> 1 complete 2-byte item */
  assert(memcmp(rbuf, "56", 2u) == 0);
  assert(ra_fread(rbuf, 1u, 4u, ra_stdin) == 0u); /* 3rd byte was consumed by _rustauto_read */

  /* fflush succeeds for NULL, stdout, stderr, and fails for stdin. */
  assert(ra_fflush(NULL) == 0);
  assert(ra_fflush(ra_stdout) == 0);
  assert(ra_fflush(ra_stderr) == 0);
  assert(ra_fflush(ra_stdin) == EOF);

  /* Invalid streams and NULL/zero arguments return EOF or 0. */
  assert(ra_fprintf(NULL, "nope") == EOF);
  assert(ra_fprintf(ra_stdin, "nope") == EOF);
  assert(ra_fprintf(ra_stdout, NULL) == EOF);
  assert(call_vfprintf(NULL, "nope") == EOF);
  assert(call_vfprintf(ra_stdin, "nope") == EOF);
  assert(ra_fputc('x', NULL) == EOF);
  assert(ra_fputc('x', ra_stdin) == EOF);
  assert(ra_fputs(NULL, ra_stdout) == EOF);
  assert(ra_fputs("x", NULL) == EOF);
  assert(ra_fputs("x", ra_stdin) == EOF);
  assert(ra_fwrite(NULL, 1u, 4u, ra_stdout) == 0u);
  assert(ra_fwrite(wdata, 0u, 4u, ra_stdout) == 0u);
  assert(ra_fwrite(wdata, 1u, 0u, ra_stdout) == 0u);
  assert(ra_fwrite(wdata, 1u, 4u, NULL) == 0u);
  assert(ra_fwrite(wdata, 1u, 4u, ra_stdin) == 0u);
  assert(ra_fwrite(wdata, SIZE_MAX, 2u, ra_stdout) == 0u);
  assert(ra_fread(NULL, 1u, 4u, ra_stdin) == 0u);
  assert(ra_fread(rbuf, 0u, 4u, ra_stdin) == 0u);
  assert(ra_fread(rbuf, 1u, 0u, ra_stdin) == 0u);
  assert(ra_fread(rbuf, 1u, 4u, NULL) == 0u);
  assert(ra_fread(rbuf, 1u, 4u, ra_stdout) == 0u);
  assert(ra_fread(rbuf, 1u, 4u, ra_stderr) == 0u);
  assert(ra_fread(rbuf, SIZE_MAX, 2u, ra_stdin) == 0u);
}

static void test_fgets_wraparound_and_lock_count(void) {
  HostRttUp *down = &_SEGGER_RTT.aDown[0];
  const uint32_t size = down->SizeOfBuffer;
  char buf[300];

  /* 1. Wraparound line with newline in the second segment (split across wrap). */
  down->RdOff = size - 5u;
  down->WrOff = size - 5u;
  const char *wrapped = "ABCDE12345\nTAIL";
  assert(feed_rtt_down(wrapped, strlen(wrapped)) == strlen(wrapped));
  assert(down->WrOff == strlen(wrapped) - 5u);

  uint32_t s0 = __atomic_load_n(&g_irq_save_count, __ATOMIC_RELAXED);
  uint32_t r0 = __atomic_load_n(&g_irq_restore_count, __ATOMIC_RELAXED);
  assert(ra_fgets(buf, (int)sizeof(buf), ra_stdin) == buf);
  uint32_t s1 = __atomic_load_n(&g_irq_save_count, __ATOMIC_RELAXED);
  uint32_t r1 = __atomic_load_n(&g_irq_restore_count, __ATOMIC_RELAXED);
  assert(strcmp(buf, "ABCDE12345\n") == 0);
  assert(down->RdOff == 6u);
  assert(s1 - s0 == 1u);
  assert(r1 - r0 == 1u);

  /* Remaining "TAIL" without newline. */
  s0 = __atomic_load_n(&g_irq_save_count, __ATOMIC_RELAXED);
  r0 = __atomic_load_n(&g_irq_restore_count, __ATOMIC_RELAXED);
  assert(ra_fgets(buf, (int)sizeof(buf), ra_stdin) == buf);
  s1 = __atomic_load_n(&g_irq_save_count, __ATOMIC_RELAXED);
  r1 = __atomic_load_n(&g_irq_restore_count, __ATOMIC_RELAXED);
  assert(strcmp(buf, "TAIL") == 0);
  assert(down->RdOff == down->WrOff);
  assert(s1 - s0 == 1u);
  assert(r1 - r0 == 1u);

  /* 2. Newline at exact wrap boundary (first byte of segment 2, index 0). */
  down->RdOff = size - 4u;
  down->WrOff = size - 4u;
  assert(feed_rtt_down("WXYZ\nNEXT", 9u) == 9u);
  assert(ra_fgets(buf, (int)sizeof(buf), ra_stdin) == buf);
  assert(strcmp(buf, "WXYZ\n") == 0);
  assert(down->RdOff == 1u);
  assert(ra_fgets(buf, (int)sizeof(buf), ra_stdin) == buf);
  assert(strcmp(buf, "NEXT") == 0);
  assert(down->RdOff == 5u);

  /* 3. Newline at exact end of segment 1 (index size - 1). */
  down->RdOff = size - 4u;
  down->WrOff = size - 4u;
  assert(feed_rtt_down("123\nAFTER", 9u) == 9u);
  assert(ra_fgets(buf, (int)sizeof(buf), ra_stdin) == buf);
  assert(strcmp(buf, "123\n") == 0);
  assert(down->RdOff == 0u);
  assert(ra_fgets(buf, (int)sizeof(buf), ra_stdin) == buf);
  assert(strcmp(buf, "AFTER") == 0);
  assert(down->RdOff == 5u);

  /* 4. Wraparound truncation at size - 1 before newline. */
  down->RdOff = size - 3u;
  down->WrOff = size - 3u;
  assert(feed_rtt_down("abcdefghi\n", 10u) == 10u);
  assert(ra_fgets(buf, 6, ra_stdin) == buf);
  assert(strcmp(buf, "abcde") == 0);
  assert(down->RdOff == 2u);
  assert(ra_fgets(buf, (int)sizeof(buf), ra_stdin) == buf);
  assert(strcmp(buf, "fghi\n") == 0);
  assert(down->RdOff == 7u);

  /* 5. Long wraparound line (200 bytes) still uses exactly 1 lock cycle. */
  down->RdOff = size - 77u;
  down->WrOff = size - 77u;
  char long_line[201];
  for (size_t i = 0u; i < 199u; ++i)
    long_line[i] = (char)('a' + (i % 26u));
  long_line[199] = '\n';
  long_line[200] = '\0';
  assert(feed_rtt_down(long_line, 200u) == 200u);
  s0 = __atomic_load_n(&g_irq_save_count, __ATOMIC_RELAXED);
  r0 = __atomic_load_n(&g_irq_restore_count, __ATOMIC_RELAXED);
  assert(ra_fgets(buf, (int)sizeof(buf), ra_stdin) == buf);
  s1 = __atomic_load_n(&g_irq_save_count, __ATOMIC_RELAXED);
  r1 = __atomic_load_n(&g_irq_restore_count, __ATOMIC_RELAXED);
  assert(strcmp(buf, long_line) == 0);
  assert(s1 - s0 == 1u);
  assert(r1 - r0 == 1u);

  /* 6. Embedded NUL bytes before '\n' are preserved. */
  down->RdOff = size - 2u;
  down->WrOff = size - 2u;
  const char nul_data[8] = {'A', '\0', 'B', '\0', 'C', '\n', 'D', 'E'};
  assert(feed_rtt_down(nul_data, sizeof(nul_data)) == sizeof(nul_data));
  memset(buf, 0x55, sizeof(buf));
  assert(ra_fgets(buf, (int)sizeof(buf), ra_stdin) == buf);
  assert(memcmp(buf, nul_data, 6u) == 0);
  assert(buf[6] == '\0');
  assert(ra_fgets(buf, (int)sizeof(buf), ra_stdin) == buf);
  assert(strcmp(buf, "DE") == 0);

  /* 7. Invalid arguments / size == 1 perform 0 lock cycles; corrupted WrOff returns NULL. */
  s0 = __atomic_load_n(&g_irq_save_count, __ATOMIC_RELAXED);
  r0 = __atomic_load_n(&g_irq_restore_count, __ATOMIC_RELAXED);
  assert(ra_fgets(NULL, 16, ra_stdin) == NULL);
  assert(ra_fgets(buf, 0, ra_stdin) == NULL);
  assert(ra_fgets(buf, -5, ra_stdin) == NULL);
  assert(ra_fgets(buf, 16, ra_stdout) == NULL);
  assert(ra_fgets(buf, 16, ra_stderr) == NULL);
  assert(ra_fgets(buf, 1, ra_stdin) == buf);
  assert(buf[0] == '\0');
  assert(__atomic_load_n(&g_irq_save_count, __ATOMIC_RELAXED) == s0);
  assert(__atomic_load_n(&g_irq_restore_count, __ATOMIC_RELAXED) == r0);

  down->RdOff = 0u;
  down->WrOff = size + 3u;
  assert(ra_fgets(buf, (int)sizeof(buf), ra_stdin) == NULL);
  assert(down->WrOff == size + 3u);
  assert(down->RdOff == 0u);
  down->WrOff = 0u;
}

typedef struct {
  volatile uint32_t stop;
  volatile uint32_t tx_calls;
} TxRxConcState;

static void *tx_background_writer(void *arg) {
  TxRxConcState *st = (TxRxConcState *)arg;
  char msg[64];
  memset(msg, 'T', sizeof(msg));
  while (__atomic_load_n(&st->stop, __ATOMIC_ACQUIRE) == 0u) {
    assert(_rustauto_write(msg, sizeof(msg)) == sizeof(msg));
    __atomic_fetch_add(&st->tx_calls, 1u, __ATOMIC_RELAXED);
  }
  return NULL;
}

static void test_concurrent_tx_rx_execution(void) {
  HostRttUp *down = &_SEGGER_RTT.aDown[0];
  const uint32_t size = down->SizeOfBuffer;
  reset_rtt_state(0u, 0u);
  down->RdOff = 0u;
  down->WrOff = 0u;

  TxRxConcState st = {0u, 0u};
  pthread_t tx_thread;
  assert(pthread_create(&tx_thread, NULL, tx_background_writer, &st) == 0);

  /* Wait until TX thread is actively writing. */
  while (__atomic_load_n(&st.tx_calls, __ATOMIC_RELAXED) == 0u) {
  }

  char expected[129];
  char got[160];
  for (uint32_t round = 0u; round < 300u; ++round) {
    uint32_t start_off = (round * 37u) % size;
    down->RdOff = start_off;
    down->WrOff = start_off;

    size_t len = 32u + (round % 96u);
    for (size_t i = 0u; i + 1u < len; ++i)
      expected[i] = (char)('A' + ((round + i) % 26u));
    expected[len - 1u] = '\n';
    expected[len] = '\0';

    assert(feed_rtt_down(expected, len) == len);
    assert(ra_fgets(got, (int)sizeof(got), ra_stdin) == got);
    assert(strcmp(got, expected) == 0);
    assert(down->RdOff == down->WrOff);

    /* Also exercise _rustauto_read and _rustauto_getc under TX load. */
    assert(feed_rtt_down("RX12", 4u) == 4u);
    assert(_rustauto_read(got, 3u) == 3u);
    assert(memcmp(got, "RX1", 3u) == 0);
    assert(_rustauto_getc() == '2');
    assert(_rustauto_getc() == EOF);
  }

  __atomic_store_n(&st.stop, 1u, __ATOMIC_RELEASE);
  assert(pthread_join(tx_thread, NULL) == 0);
  assert(__atomic_load_n(&st.tx_calls, __ATOMIC_RELAXED) > 0u);
  reset_rtt_state(0u, 0u);
}

int main(void) {
  test_rtt_header_and_printf();
  test_rtt_nonblocking_skip_on_full();
  test_assert_fail_emits_location();
  test_rustauto_write_parity_with_putc();
  test_vprintf_and_puts_batched();
  test_rustauto_write_concurrent_chunk_integrity();
  test_rtt_down_getc_read_and_fgets();
  test_standard_streams_io();
  test_fgets_wraparound_and_lock_count();
  test_concurrent_tx_rx_execution();
  printf("stdio_rtt_test: PASS\n");
  return 0;
}
