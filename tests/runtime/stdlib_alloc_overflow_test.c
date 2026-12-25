#include <assert.h>
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Contiguous 64 KiB static heap backing __HEAP_BEGIN .. __HEAP_END. */
__asm__(
    ".bss\n"
    ".balign 16\n"
    ".globl __HEAP_BEGIN\n"
    "__HEAP_BEGIN:\n"
    ".space 65536\n"
    ".globl __HEAP_END\n"
    "__HEAP_END:\n"
    ".previous\n");

/* Symbols provided by runtime/c/src/stdlib.c compiled with ra_* prefixes. */
extern void *ra_malloc(size_t size);
extern void *ra_calloc(size_t nmemb, size_t size);
extern void *ra_realloc(void *ptr, size_t size);
extern void ra_free(void *ptr);

static void test_zero_size_preserves_errno(void) {
  errno = EINVAL;
  assert(ra_malloc(0u) == NULL);
  assert(errno == EINVAL);

  errno = EINVAL;
  assert(ra_calloc(0u, 16u) == NULL);
  assert(errno == EINVAL);

  errno = EINVAL;
  assert(ra_calloc(16u, 0u) == NULL);
  assert(errno == EINVAL);

  errno = EINVAL;
  assert(ra_realloc(NULL, 0u) == NULL);
  assert(errno == EINVAL);
}

static void test_overflow_sizes_rejected(void) {
  const size_t bad_sizes[] = {
      SIZE_MAX,
      SIZE_MAX - 1u,
      SIZE_MAX - 6u,
      SIZE_MAX - 7u,
  };
  const size_t n_bad = sizeof(bad_sizes) / sizeof(bad_sizes[0]);

  unsigned char marker[64];
  memset(marker, 0x41, sizeof(marker));

  void *ok = ra_malloc(sizeof(marker));
  assert(ok != NULL);
  assert(((uintptr_t)ok & 7u) == 0u);
  memcpy(ok, marker, sizeof(marker));

  for (size_t i = 0; i < n_bad; ++i) {
    size_t sz = bad_sizes[i];

    errno = 0;
    assert(ra_malloc(sz) == NULL);
    assert(errno == ENOMEM);

    errno = 0;
    assert(ra_calloc(1u, sz) == NULL);
    assert(errno == ENOMEM);

    errno = 0;
    assert(ra_calloc(sz, 1u) == NULL);
    assert(errno == ENOMEM);

    errno = 0;
    assert(ra_realloc(NULL, sz) == NULL);
    assert(errno == ENOMEM);

    errno = 0;
    assert(ra_realloc(ok, sz) == NULL);
    assert(errno == ENOMEM);
    assert(memcmp(ok, marker, sizeof(marker)) == 0);
  }

  /* Multiplication overflow and exact SIZE_MAX product in calloc. */
  errno = 0;
  assert(ra_calloc(SIZE_MAX, 2u) == NULL);
  assert(errno == ENOMEM);

  errno = 0;
  assert(ra_calloc(3u, SIZE_MAX / 3u) == NULL);
  assert(errno == ENOMEM);

  /* Live allocation and allocator state must remain intact after rejected calls. */
  assert(memcmp(ok, marker, sizeof(marker)) == 0);
  void *grown = ra_realloc(ok, 128u);
  assert(grown != NULL);
  assert(memcmp(grown, marker, sizeof(marker)) == 0);
  ra_free(grown);
}

static void test_normal_alloc_operations(void) {
  unsigned char *z = (unsigned char *)ra_calloc(8u, 16u);
  assert(z != NULL);
  for (size_t i = 0; i < 128u; ++i)
    assert(z[i] == 0u);

  for (size_t i = 0; i < 128u; ++i)
    z[i] = (unsigned char)(i ^ 0x5Au);

  /* Shrink in place. */
  unsigned char *shrunk = (unsigned char *)ra_realloc(z, 32u);
  assert(shrunk == z);
  for (size_t i = 0; i < 32u; ++i)
    assert(shrunk[i] == (unsigned char)(i ^ 0x5Au));

  /* Grow back into coalesced next free block or new block. */
  unsigned char *regrown = (unsigned char *)ra_realloc(shrunk, 256u);
  assert(regrown != NULL);
  for (size_t i = 0; i < 32u; ++i)
    assert(regrown[i] == (unsigned char)(i ^ 0x5Au));

  /* realloc(ptr, 0) frees and returns NULL. */
  errno = EINVAL;
  assert(ra_realloc(regrown, 0u) == NULL);
  assert(errno == EINVAL);
}

int main(void) {
  test_zero_size_preserves_errno();
  test_overflow_sizes_rejected();
  test_normal_alloc_operations();
  printf("stdlib_alloc_overflow_test: PASS\n");
  return 0;
}
