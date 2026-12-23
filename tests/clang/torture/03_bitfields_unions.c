#include <stdint.h>
typedef struct {
  uint32_t a : 5;
  int32_t  b : 9;
  uint32_t c : 18;
} BF;
typedef union {
  uint32_t u;
  uint8_t  bytes[4];
} U;
unsigned rust_main(void) {
  BF x = {29u, -137, 0x1ABCDu};
  U u;
  u.u = ((uint32_t)x.a) ^ ((uint32_t)(x.b & 0x1FF) << 5) ^ (x.c << 14);
  return (uint32_t)(u.bytes[0] + (u.bytes[1] << 4) + (u.bytes[2] << 8) + (u.bytes[3] << 12));
}
