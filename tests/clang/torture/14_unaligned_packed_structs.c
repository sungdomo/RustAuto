#include <stdint.h>

struct __attribute__((packed)) CanFrame {
  uint8_t flags;
  uint16_t id;
  uint8_t dlc;
  uint32_t ts;
  uint64_t payload;
  uint16_t crc;
  uint8_t seq;
};

__attribute__((noinline)) static uint32_t digest_frame(const struct CanFrame *f) {
  uint32_t h = (uint32_t)f->flags * 37u;
  h = (h ^ f->id) * 131u;
  h = (h + f->dlc) ^ f->ts;
  h = h * 17u + (uint32_t)(f->payload & 0xFFFFFFFFULL);
  h = h ^ (uint32_t)(f->payload >> 32);
  h = (h + f->crc) * 31u + f->seq;
  return h;
}

unsigned rust_main(void) {
  uint8_t raw[32];
  for (unsigned i = 0; i < 32u; ++i) raw[i] = (uint8_t)(i * 19u + 7u);
  struct CanFrame f;
  f.flags = raw[0];
  f.id = (uint16_t)(raw[1] | ((uint16_t)raw[2] << 8));
  f.dlc = raw[3];
  f.ts = 0x11223344u;
  f.payload = 0x0102030405060708ULL;
  f.crc = 0xABCDu;
  f.seq = 0x5Au;

  uint32_t h = digest_frame(&f);
  f.id = (uint16_t)(f.id + 0x123u);
  f.ts ^= 0x55AA55AAu;
  f.payload += 0x0011002200330044ULL;
  h ^= digest_frame(&f) * 3u;
  return h + (uint32_t)sizeof(struct CanFrame);
}
