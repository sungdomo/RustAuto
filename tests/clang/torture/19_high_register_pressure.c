#include <stdint.h>

__attribute__((noinline)) static uint32_t pressure(uint32_t s) {
  uint32_t v0 = s + 1u, v1 = s + 2u, v2 = s + 3u, v3 = s + 4u;
  uint32_t v4 = s ^ 5u, v5 = s ^ 6u, v6 = s ^ 7u, v7 = s ^ 8u;
  uint32_t v8 = s * 9u, v9 = s * 11u, v10 = s * 13u, v11 = s * 15u;
  uint32_t v12 = (s << 1) + 17u, v13 = (s << 2) + 19u, v14 = (s >> 1) + 23u, v15 = (s >> 2) + 29u;
  uint32_t v16 = v0 ^ v8, v17 = v1 ^ v9, v18 = v2 ^ v10, v19 = v3 ^ v11;

  for (uint32_t i = 0; i < 5u; ++i) {
    if ((i ^ s) & 1u) {
      v0 += v12; v1 ^= v13; v2 += v14; v3 ^= v15;
      v4 += v16; v5 ^= v17; v6 += v18; v7 ^= v19;
    } else {
      v8 += v0; v9 ^= v1; v10 += v2; v11 ^= v3;
      v12 += v4; v13 ^= v5; v14 += v6; v15 ^= v7;
    }
    v16 = (v16 << 3) ^ v0 ^ v8;
    v17 = (v17 >> 1) + v1 + v9;
    v18 = (v18 << 2) ^ v2 ^ v10;
    v19 = (v19 >> 2) + v3 + v11;
  }
  return v0 + v1 + v2 + v3 + v4 + v5 + v6 + v7 + v8 + v9 +
         v10 + v11 + v12 + v13 + v14 + v15 + v16 + v17 + v18 + v19;
}

unsigned rust_main(void) {
  return pressure(0x13572468u) ^ pressure(0x9BDF0246u);
}
