#include <stdint.h>

struct S1 { uint8_t a; };
struct S2 { uint8_t a, b; };
struct S3 { uint8_t a, b, c; };
struct S4 { uint16_t a, b; };
struct S5 { uint8_t a[5]; };
struct S6 { uint16_t a, b, c; };
struct S7 { uint8_t a[7]; };
struct S8 { uint32_t a, b; };
struct S12 { uint32_t a, b, c; };
struct S16 { uint32_t a[4]; };
struct S32 { uint32_t a[8]; };
struct Nested { struct S3 inner; uint32_t tag; struct S5 tail; };

__attribute__((noinline)) static struct S1 f1(struct S1 x) { x.a ^= 0x5Au; return x; }
__attribute__((noinline)) static struct S2 f2(struct S2 x) {
  struct S2 r = { (uint8_t)(x.b + 3u), (uint8_t)(x.a ^ 0x11u) };
  return r;
}
__attribute__((noinline)) static struct S3 f3(struct S3 x) {
  x.a = (uint8_t)(x.a + x.c);
  x.b = (uint8_t)(x.b ^ 0x33u);
  return x;
}
__attribute__((noinline)) static struct S4 f4(struct S4 x) {
  struct S4 r = { (uint16_t)(x.a + 7u), (uint16_t)(x.b ^ x.a) };
  return r;
}
__attribute__((noinline)) static struct S5 f5(struct S5 x) {
  for (int i = 0; i < 5; ++i) x.a[i] = (uint8_t)(x.a[i] + (uint8_t)(i * 3 + 1));
  return x;
}
__attribute__((noinline)) static struct S6 f6(struct S6 x) {
  x.a = (uint16_t)(x.a + x.c);
  x.b = (uint16_t)(x.b + 0x102u);
  x.c = (uint16_t)(x.c ^ x.a);
  return x;
}
__attribute__((noinline)) static struct S7 f7(struct S7 x) {
  for (int i = 0; i < 7; ++i) x.a[i] = (uint8_t)(x.a[i] ^ (uint8_t)(0xA0u + i));
  return x;
}
__attribute__((noinline)) static struct S8 f8(struct S8 x) {
  struct S8 r = { x.a * 3u + x.b, x.b ^ (x.a >> 5) };
  return r;
}
__attribute__((noinline)) static struct S12 f12(struct S12 x) {
  struct S12 r = { x.a + x.b, x.b ^ x.c, x.c * 5u + x.a };
  return r;
}
__attribute__((noinline)) static struct S16 f16(struct S16 x) {
  struct S16 r;
  for (int i = 0; i < 4; ++i) r.a[i] = x.a[(i + 1) & 3] + (uint32_t)(i * 17);
  return r;
}
__attribute__((noinline)) static struct S32 f32(struct S32 x) {
  struct S32 r;
  for (int i = 0; i < 8; ++i) r.a[i] = x.a[7 - i] ^ (x.a[i] + (uint32_t)i);
  return r;
}
__attribute__((noinline)) static struct Nested fnest(struct Nested n) {
  n.inner = f3(n.inner);
  n.tail = f5(n.tail);
  n.tag += (uint32_t)n.inner.a + (uint32_t)n.tail.a[4];
  return n;
}

unsigned rust_main(void) {
  uint32_t acc = 0;
  struct S1 r1 = f1((struct S1){ 0x12u });
  struct S2 r2 = f2((struct S2){ 0x34u, 0x56u });
  struct S3 r3 = f3((struct S3){ 1u, 2u, 3u });
  struct S4 r4 = f4((struct S4){ 100u, 200u });
  struct S5 r5 = f5((struct S5){ { 1u, 2u, 3u, 4u, 5u } });
  struct S6 r6 = f6((struct S6){ 10u, 20u, 30u });
  struct S7 r7 = f7((struct S7){ { 9u, 8u, 7u, 6u, 5u, 4u, 3u } });
  struct S8 r8 = f8((struct S8){ 0x12345678u, 0x9ABCDEF0u });
  struct S12 r12 = f12((struct S12){ 11u, 22u, 33u });
  struct S16 r16 = f16((struct S16){ { 101u, 202u, 303u, 404u } });
  struct S32 r32 = f32((struct S32){ { 1u, 2u, 4u, 8u, 16u, 32u, 64u, 128u } });
  struct Nested rn = fnest((struct Nested){ { 5u, 6u, 7u }, 0x100u, { { 2u, 4u, 6u, 8u, 10u } } });

  acc = acc * 131u + r1.a;
  acc = acc * 131u + ((uint32_t)r2.a << 8) + r2.b;
  acc = acc * 131u + r3.a + r3.b + r3.c;
  acc = acc * 131u + r4.a + r4.b;
  for (int i = 0; i < 5; ++i) acc = acc * 131u + r5.a[i];
  acc = acc * 131u + r6.a + r6.b + r6.c;
  for (int i = 0; i < 7; ++i) acc = acc * 131u + r7.a[i];
  acc = acc * 131u + (r8.a ^ r8.b);
  acc = acc * 131u + r12.a + r12.b + r12.c;
  for (int i = 0; i < 4; ++i) acc = acc * 131u + r16.a[i];
  for (int i = 0; i < 8; ++i) acc = acc * 131u + r32.a[i];
  acc = acc * 131u + rn.tag + rn.inner.b + rn.tail.a[0];
  return acc;
}
