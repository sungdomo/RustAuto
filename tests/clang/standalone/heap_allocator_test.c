#include <errno.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static void fill_pattern(uint8_t *p, size_t n, uint8_t seed) {
  for (size_t i = 0; i < n; ++i)
    p[i] = (uint8_t)(seed + (uint8_t)(i * 13u));
}

static int check_pattern(const uint8_t *p, size_t n, uint8_t seed) {
  for (size_t i = 0; i < n; ++i) {
    if (p[i] != (uint8_t)(seed + (uint8_t)(i * 13u)))
      return 0;
  }
  return 1;
}

static int is_aligned8(const void *p) { return (((uintptr_t)p) & 7u) == 0u; }

int main(void) {
  /* 1. Zero-size and NULL edge cases */
  errno = 0;
  if (malloc(0u) != NULL)
    return 1;
  if (calloc(0u, 16u) != NULL)
    return 2;
  if (calloc(16u, 0u) != NULL)
    return 3;
  if (calloc(0u, 0u) != NULL)
    return 4;
  if (realloc(NULL, 0u) != NULL)
    return 5;
  free(NULL);

  /* 2. Alignment across varied request sizes */
  const size_t align_sizes[] = {1u,  2u,  3u,  7u,   8u,   9u,   15u,
                                16u, 17u, 24u, 31u,  32u,  33u,  48u,
                                63u, 64u, 65u, 127u, 128u, 255u, 257u};
  const size_t n_align = sizeof(align_sizes) / sizeof(align_sizes[0]);
  uint8_t *align_ptrs[sizeof(align_sizes) / sizeof(align_sizes[0])];
  for (size_t i = 0; i < n_align; ++i) {
    align_ptrs[i] = (uint8_t *)malloc(align_sizes[i]);
    if (!align_ptrs[i] || !is_aligned8(align_ptrs[i]))
      return 10;
    fill_pattern(align_ptrs[i], align_sizes[i], (uint8_t)(i + 1u));
  }
  for (size_t i = 0; i < n_align; ++i) {
    if (!check_pattern(align_ptrs[i], align_sizes[i], (uint8_t)(i + 1u)))
      return 11;
    free(align_ptrs[i]);
  }

  /* 3. calloc zero-initialization on reused dirty memory & overflow guard */
  uint8_t *dirty = (uint8_t *)malloc(128u);
  if (!dirty)
    return 20;
  memset(dirty, 0xA5, 128u);
  free(dirty);

  uint8_t *zeroed = (uint8_t *)calloc(16u, 8u);
  if (!zeroed || !is_aligned8(zeroed))
    return 21;
  for (size_t i = 0; i < 128u; ++i) {
    if (zeroed[i] != 0u)
      return 22;
  }
  free(zeroed);

  errno = 0;
  if (calloc(((size_t)-1) / 2u + 2u, 2u) != NULL || errno != ENOMEM)
    return 23;

  /* 4. OOM errno=ENOMEM and realloc original pointer preservation */
  uint8_t *orig = (uint8_t *)malloc(96u);
  if (!orig || !is_aligned8(orig))
    return 30;
  fill_pattern(orig, 96u, 0x5Au);

  errno = 0;
  if (malloc((size_t)-1) != NULL || errno != ENOMEM)
    return 31;

  errno = 0;
  if (malloc((size_t)1u << 28) != NULL || errno != ENOMEM)
    return 32;

  errno = 0;
  if (realloc(orig, (size_t)-1) != NULL || errno != ENOMEM)
    return 33;
  if (!check_pattern(orig, 96u, 0x5Au))
    return 34;

  errno = 0;
  if (realloc(orig, (size_t)1u << 28) != NULL || errno != ENOMEM)
    return 35;
  if (!check_pattern(orig, 96u, 0x5Au))
    return 36;

  /* realloc(ptr, 0) frees and returns NULL */
  if (realloc(orig, 0u) != NULL)
    return 37;

  /* 5. realloc(NULL, size) behaves like malloc(size) */
  uint8_t *from_null = (uint8_t *)realloc(NULL, 64u);
  if (!from_null || !is_aligned8(from_null))
    return 40;
  fill_pattern(from_null, 64u, 0x33u);
  if (!check_pattern(from_null, 64u, 0x33u))
    return 41;
  free(from_null);

  /* 6. Shrink splitting with free physical successor coalescing */
  uint8_t *s_a = (uint8_t *)malloc(3072u);
  uint8_t *s_b = (uint8_t *)malloc(3072u);
  uint8_t *s_c = (uint8_t *)malloc(3072u);
  if (!s_a || !s_b || !s_c)
    return 50;
  fill_pattern(s_a, 64u, 0x71u);
  fill_pattern(s_c, 64u, 0x73u);
  free(s_b);

  /* Shrink s_a: remainder (~3000 B) must coalesce with freed s_b (3072 B). */
  uint8_t *s_a2 = (uint8_t *)realloc(s_a, 64u);
  if (s_a2 != s_a)
    return 51;
  if (!check_pattern(s_a2, 64u, 0x71u))
    return 52;

  /* Requesting 5500 B must succeed inside the coalesced (remainder + s_b) hole. */
  uint8_t *s_big = (uint8_t *)malloc(5500u);
  if (!s_big || !is_aligned8(s_big))
    return 53;
  fill_pattern(s_big, 5500u, 0x77u);
  if (!check_pattern(s_a2, 64u, 0x71u) || !check_pattern(s_c, 64u, 0x73u) ||
      !check_pattern(s_big, 5500u, 0x77u))
    return 54;
  free(s_big);
  free(s_c);
  free(s_a2);

  /* 7. In-place successor expansion (with split and exact-ish follow-up) */
  uint8_t *e_a = (uint8_t *)malloc(64u);
  uint8_t *e_b = (uint8_t *)malloc(256u);
  uint8_t *e_guard = (uint8_t *)malloc(32u);
  if (!e_a || !e_b || !e_guard)
    return 60;
  fill_pattern(e_a, 64u, 0x91u);
  fill_pattern(e_guard, 32u, 0x92u);
  free(e_b);

  uint8_t *e_a2 = (uint8_t *)realloc(e_a, 128u);
  if (e_a2 != e_a || !check_pattern(e_a2, 64u, 0x91u))
    return 61;
  fill_pattern(e_a2, 128u, 0x93u);

  uint8_t *e_a3 = (uint8_t *)realloc(e_a2, 280u);
  if (e_a3 != e_a || !check_pattern(e_a3, 128u, 0x93u))
    return 62;
  if (!check_pattern(e_guard, 32u, 0x92u))
    return 63;

  /* 8. Allocate-copy-free fallback when successor is allocated */
  uint8_t *e_a4 = (uint8_t *)realloc(e_a3, 512u);
  if (!e_a4 || e_a4 == e_a3 || !is_aligned8(e_a4))
    return 64;
  if (!check_pattern(e_a4, 128u, 0x93u) || !check_pattern(e_guard, 32u, 0x92u))
    return 65;
  free(e_a4);
  free(e_guard);

  /* 9. Interleaved mixed-size allocation & coalescing (prev, next, both) */
  const size_t mix_sizes[32] = {
      8u,   24u,  40u,  64u,  16u,  96u,  32u,  128u, 12u,  48u,  80u,
      192u, 20u,  56u,  112u, 256u, 8u,   36u,  72u,  144u, 28u,  60u,
      104u, 208u, 16u,  44u,  88u,  176u, 24u,  52u,  100u, 224u};
  uint8_t *mix[32];
  for (size_t i = 0; i < 32u; ++i) {
    mix[i] = (uint8_t *)malloc(mix_sizes[i]);
    if (!mix[i] || !is_aligned8(mix[i]))
      return 70;
    fill_pattern(mix[i], mix_sizes[i], (uint8_t)(0xB0u + i));
  }

  /* Free every 3rd block, then neighbors to trigger forward, backward, 3-way */
  for (size_t i = 0; i < 32u; i += 3u) {
    if (!check_pattern(mix[i], mix_sizes[i], (uint8_t)(0xB0u + i)))
      return 71;
    free(mix[i]);
    mix[i] = NULL;
  }
  for (size_t i = 2u; i < 32u; i += 3u) {
    if (!check_pattern(mix[i], mix_sizes[i], (uint8_t)(0xB0u + i)))
      return 72;
    free(mix[i]);
    mix[i] = NULL;
  }
  /* Reallocate some holes with different sizes */
  for (size_t i = 0; i < 32u; i += 3u) {
    size_t sz = mix_sizes[(i + 5u) & 31u];
    mix[i] = (uint8_t *)malloc(sz);
    if (!mix[i] || !is_aligned8(mix[i]))
      return 73;
    fill_pattern(mix[i], sz, (uint8_t)(0xD0u + i));
  }
  /* Free middle blocks (triggers 3-way coalescing where both sides are free) */
  for (size_t i = 1u; i < 32u; i += 3u) {
    if (!check_pattern(mix[i], mix_sizes[i], (uint8_t)(0xB0u + i)))
      return 74;
    free(mix[i]);
    mix[i] = NULL;
  }
  for (size_t i = 0; i < 32u; i += 3u) {
    size_t sz = mix_sizes[(i + 5u) & 31u];
    if (!check_pattern(mix[i], sz, (uint8_t)(0xD0u + i)))
      return 75;
    free(mix[i]);
    mix[i] = NULL;
  }

  /* Verify full coalescing of the 16 KiB heap */
  uint8_t *full = (uint8_t *)malloc(12288u);
  if (!full || !is_aligned8(full))
    return 80;
  fill_pattern(full, 12288u, 0xEEu);
  if (!check_pattern(full, 12288u, 0xEEu))
    return 81;
  free(full);

  return 0;
}
