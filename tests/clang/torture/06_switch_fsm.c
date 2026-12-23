#include <stdint.h>
unsigned rust_main(void) {
  uint32_t state = 0, out = 1;
  for (uint32_t i = 0; i < 40; ++i) {
    switch (state) {
    case 0: out += 3; state = 1; break;
    case 1: out ^= (i + 7); state = 2; break;
    case 2: out *= 5; state = 3; break;
    case 3: out += (out >> 4); state = 4; break;
    case 4: out -= (i * 2); state = 5; break;
    default: out ^= 0x55AAu; state = 0; break;
    }
  }
  return out & 0x7FFFFFFFu;
}
