#include <stdint.h>

__attribute__((noinline)) static void matmul4(
    const uint32_t a[4][4], const uint32_t b[4][4], uint32_t c[4][4]) {
  for (int i = 0; i < 4; ++i) {
    for (int j = 0; j < 4; ++j) {
      uint32_t sum = 0;
      for (int k = 0; k < 4; ++k) sum += a[i][k] * b[k][j];
      c[i][j] = sum;
    }
  }
}

__attribute__((noinline)) static void isort(uint32_t *a, int n) {
  for (int i = 1; i < n; ++i) {
    uint32_t key = a[i];
    int j = i - 1;
    while (j >= 0 && a[j] > key) {
      a[j + 1] = a[j];
      --j;
    }
    a[j + 1] = key;
  }
}

__attribute__((noinline)) static uint32_t fletcher32(const uint16_t *data, int len) {
  uint32_t s1 = 0, s2 = 0;
  for (int i = 0; i < len; ++i) {
    s1 = (s1 + data[i]) % 65535u;
    s2 = (s2 + s1) % 65535u;
  }
  return (s2 << 16) | s1;
}

unsigned rust_main(void) {
  uint32_t a[4][4], b[4][4], c[4][4];
  for (int i = 0; i < 4; ++i) {
    for (int j = 0; j < 4; ++j) {
      a[i][j] = (uint32_t)(i * 7 + j * 3 + 1);
      b[i][j] = (uint32_t)(j * 5 + i * 2 + 3);
    }
  }
  matmul4(a, b, c);
  uint32_t flat[16];
  for (int i = 0; i < 16; ++i) flat[i] = c[i / 4][i % 4];
  isort(flat, 16);
  uint16_t words[16];
  for (int i = 0; i < 16; ++i) words[i] = (uint16_t)(flat[i] & 0xFFFFu);
  return fletcher32(words, 16) ^ flat[0] ^ (flat[15] * 3u);
}
