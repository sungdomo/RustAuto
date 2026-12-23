#include <stdint.h>

__attribute__((noinline)) static uint32_t crc32_ieee(const uint8_t *data, unsigned len) {
  uint32_t crc = 0xFFFFFFFFu;
  for (unsigned i = 0; i < len; ++i) {
    crc ^= data[i];
    for (int b = 0; b < 8; ++b) {
      uint32_t mask = -(crc & 1u);
      crc = (crc >> 1) ^ (0xEDB88320u & mask);
    }
  }
  return ~crc;
}

__attribute__((noinline)) static void xtea_enc(uint32_t v[2], const uint32_t k[4]) {
  uint32_t v0 = v[0], v1 = v[1], sum = 0;
  const uint32_t delta = 0x9E3779B9u;
  for (unsigned i = 0; i < 32u; ++i) {
    v0 += (((v1 << 4) ^ (v1 >> 5)) + v1) ^ (sum + k[sum & 3u]);
    sum += delta;
    v1 += (((v0 << 4) ^ (v0 >> 5)) + v0) ^ (sum + k[(sum >> 11) & 3u]);
  }
  v[0] = v0;
  v[1] = v1;
}

unsigned rust_main(void) {
  static const uint8_t msg[] = "RustAuto-TriCore-RH850-LLVM22";
  uint32_t crc = crc32_ieee(msg, (unsigned)(sizeof(msg) - 1u));
  uint32_t key[4] = { 0x01234567u, 0x89ABCDEFu, 0xFEDCBA98u, 0x76543210u };
  uint32_t blk[2] = { crc, crc ^ 0xA5A55A5Au };
  xtea_enc(blk, key);
  return blk[0] ^ blk[1] ^ crc;
}
