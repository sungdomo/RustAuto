#include <errno.h>
#include <stdint.h>
#include <stdlib.h>
#include <time.h>

static uint32_t g_fake_core_id = 0u;

uint32_t _rustauto_core_id(void) { return g_fake_core_id; }

int main(void) {
  int *slots[4];
  struct tm *tm_slots[4];
  for (uint32_t i = 0; i < 4u; ++i) {
    g_fake_core_id = i;
    slots[i] = &errno;
    errno = (int)(10 + i * 7u);
    time_t t = (time_t)(1700000000LL + (int64_t)i * 86400LL);
    tm_slots[i] = gmtime(&t);
    if (!tm_slots[i])
      return 6;
  }

  for (uint32_t i = 0; i < 4u; ++i) {
    g_fake_core_id = i;
    if (errno != (int)(10 + i * 7u))
      return 1;
    if (tm_slots[i]->tm_mday != (int)(14u + i))
      return 7;
    for (uint32_t j = i + 1u; j < 4u; ++j) {
      if (slots[i] == slots[j])
        return 2;
      if (tm_slots[i] == tm_slots[j])
        return 8;
    }
  }

  /* Verify spinlock-protected heap alloc/realloc/free across simulated cores. */
  g_fake_core_id = 1u;
  uint32_t *a = (uint32_t *)malloc(4u * sizeof(uint32_t));
  g_fake_core_id = 2u;
  uint32_t *b = (uint32_t *)calloc(4u, sizeof(uint32_t));
  if (!a || !b)
    return 3;
  a[0] = 17u;
  a[3] = 25u;
  b[1] = 11u;
  g_fake_core_id = 3u;
  a = (uint32_t *)realloc(a, 8u * sizeof(uint32_t));
  if (!a)
    return 4;
  a[7] = 19u;
  uint32_t sum = a[0] + a[3] + a[7] + b[1] + b[0]; /* 17+25+19+11+0 = 72 */
  free(a);
  free(b);

  /* Check out-of-range core ID wraps cleanly into 0..7. */
  g_fake_core_id = 8u;
  if (&errno != slots[0])
    return 5;
  time_t t0 = (time_t)1700000000LL;
  if (localtime(&t0) != tm_slots[0])
    return 9;
  return (int)sum;
}
