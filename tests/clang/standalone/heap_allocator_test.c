#include <errno.h>
#include <malloc.h>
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

static int is_aligned(const void *p, size_t alignment) {
  return (((uintptr_t)p) & (alignment - 1u)) == 0u;
}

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

  /* 10. memalign and aligned_alloc alignment, non-multiple size, and prefix split */
  uint8_t *nudger = (uint8_t *)malloc(16u);
  if (!nudger)
    return 90;
  fill_pattern(nudger, 16u, 0x21u);

  const size_t over_aligns[] = {8u, 16u, 32u, 64u, 128u, 256u, 512u};
  const size_t n_over = sizeof(over_aligns) / sizeof(over_aligns[0]);
  uint8_t *over_ptrs[sizeof(over_aligns) / sizeof(over_aligns[0])];
  for (size_t i = 0u; i < n_over; ++i) {
    size_t al = over_aligns[i];
    size_t sz = al < 32u ? 32u : al;
    over_ptrs[i] = (uint8_t *)aligned_alloc(al, sz);
    if (!over_ptrs[i] || !is_aligned(over_ptrs[i], al))
      return 91;
    fill_pattern(over_ptrs[i], sz, (uint8_t)(0x40u + i));
  }

  uint8_t *ma_nonmult = (uint8_t *)memalign(128u, 19u);
  if (!ma_nonmult || !is_aligned(ma_nonmult, 128u))
    return 92;
  fill_pattern(ma_nonmult, 19u, 0x5Au);

  if (!check_pattern(nudger, 16u, 0x21u) ||
      !check_pattern(ma_nonmult, 19u, 0x5Au))
    return 93;
  for (size_t i = 0u; i < n_over; ++i) {
    size_t al = over_aligns[i];
    size_t sz = al < 32u ? 32u : al;
    if (!check_pattern(over_ptrs[i], sz, (uint8_t)(0x40u + i)))
      return 94;
    free(over_ptrs[i]);
  }
  free(ma_nonmult);
  free(nudger);

  /* 11. Fragmented-bin reuse and O(1) guaranteed-bin jump */
  uint8_t *frag_slots[12];
  uint8_t *frag_guards[12];
  for (size_t i = 0u; i < 12u; ++i) {
    frag_slots[i] = (uint8_t *)malloc(64u);
    frag_guards[i] = (uint8_t *)malloc(16u);
    if (!frag_slots[i] || !frag_guards[i])
      return 100;
    fill_pattern(frag_guards[i], 16u, (uint8_t)(0x60u + i));
  }
  for (size_t i = 0u; i < 12u; ++i) {
    free(frag_slots[i]);
    frag_slots[i] = NULL;
  }

  uint8_t *frag_aa = (uint8_t *)aligned_alloc(64u, 64u);
  uint8_t *frag_ma = (uint8_t *)memalign(128u, 48u);
  if (!frag_aa || !is_aligned(frag_aa, 64u) || !frag_ma ||
      !is_aligned(frag_ma, 128u))
    return 101;
  fill_pattern(frag_aa, 64u, 0x6Cu);
  fill_pattern(frag_ma, 48u, 0x6Du);

  for (size_t i = 0u; i < 12u; ++i) {
    if (!check_pattern(frag_guards[i], 16u, (uint8_t)(0x60u + i)))
      return 102;
  }
  if (!check_pattern(frag_aa, 64u, 0x6Cu) ||
      !check_pattern(frag_ma, 48u, 0x6Du))
    return 103;
  free(frag_ma);
  free(frag_aa);
  for (size_t i = 0u; i < 12u; ++i)
    free(frag_guards[i]);

  /* 12. Near-OOM fallback when only lower bins (< guaranteed_bin) hold a fit */
  uint8_t *cand_aligned = (uint8_t *)aligned_alloc(128u, 128u);
  uint8_t *cand_guard = (uint8_t *)malloc(16u);
  if (!cand_aligned || !is_aligned(cand_aligned, 128u) || !cand_guard)
    return 110;
  fill_pattern(cand_guard, 16u, 0xA1u);

  uint8_t *decoys[12];
  uint8_t *dguards[12];
  for (size_t i = 0u; i < 12u; ++i) {
    decoys[i] = (uint8_t *)malloc(128u);
    dguards[i] = (uint8_t *)malloc(16u);
    if (!decoys[i] || !dguards[i])
      return 111;
    fill_pattern(dguards[i], 16u, (uint8_t)(0xA2u + i));
  }

  /* Drain all blocks >= 256 B so fit_bin and guaranteed_bin are empty. */
  uint8_t *drain[80];
  size_t n_drain = 0u;
  while (n_drain < 80u) {
    uint8_t *blk = (uint8_t *)malloc(256u);
    if (!blk)
      break;
    drain[n_drain++] = blk;
  }

  /* Free aligned candidate first, then unaligned decoys so it sits > 4 deep. */
  free(cand_aligned);
  for (size_t i = 0u; i < 12u; ++i) {
    if (!is_aligned(decoys[i], 128u)) {
      free(decoys[i]);
      decoys[i] = NULL;
    }
  }

  uint8_t *fallback = (uint8_t *)aligned_alloc(128u, 128u);
  if (!fallback || !is_aligned(fallback, 128u))
    return 112;
  fill_pattern(fallback, 128u, 0xCCu);
  if (!check_pattern(fallback, 128u, 0xCCu) ||
      !check_pattern(cand_guard, 16u, 0xA1u))
    return 113;

  free(fallback);
  for (size_t i = 0u; i < n_drain; ++i)
    free(drain[i]);
  for (size_t i = 0u; i < 12u; ++i) {
    if (decoys[i])
      free(decoys[i]);
    if (!check_pattern(dguards[i], 16u, (uint8_t)(0xA2u + i)))
      return 114;
    free(dguards[i]);
  }
  free(cand_guard);

  /* Verify full coalescing after aligned allocation tests */
  uint8_t *full2 = (uint8_t *)malloc(12288u);
  if (!full2 || !is_aligned8(full2))
    return 115;
  fill_pattern(full2, 12288u, 0xEFu);
  if (!check_pattern(full2, 12288u, 0xEFu))
    return 116;
  free(full2);

  return 0;
}
