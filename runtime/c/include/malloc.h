#ifndef _RUSTAUTO_MALLOC_H
#define _RUSTAUTO_MALLOC_H

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Newlib / glibc compatible heap diagnostic structures. */
struct mallinfo {
  int arena;    /* total space managed by the heap (bytes) */
  int ordblks;  /* number of free blocks */
  int smblks;   /* unused (0) */
  int hblks;    /* unused (0) */
  int hblkhd;   /* unused (0) */
  int usmblks;  /* peak allocated space high-water mark (bytes) */
  int fsmblks;  /* unused (0) */
  int uordblks; /* total active allocated space (bytes) */
  int fordblks; /* total free space (bytes) */
  int keepcost; /* largest contiguous free block payload (bytes) */
};

struct mallinfo2 {
  size_t arena;    /* total space managed by the heap (bytes) */
  size_t ordblks;  /* number of free blocks */
  size_t smblks;   /* unused (0) */
  size_t hblks;    /* unused (0) */
  size_t hblkhd;   /* unused (0) */
  size_t usmblks;  /* peak allocated space high-water mark (bytes) */
  size_t fsmblks;  /* unused (0) */
  size_t uordblks; /* total active allocated space (bytes) */
  size_t fordblks; /* total free space (bytes) */
  size_t keepcost; /* largest contiguous free block payload (bytes) */
};

void *memalign(size_t alignment, size_t size);

struct mallinfo mallinfo(void);
struct mallinfo2 mallinfo2(void);
void malloc_stats(void);

size_t rustauto_heap_largest_free_block(void);
size_t rustauto_heap_peak_usage(void);

typedef void (*rustauto_oom_hook_t)(size_t requested_size, size_t alignment);
rustauto_oom_hook_t rustauto_set_oom_hook(rustauto_oom_hook_t hook);
rustauto_oom_hook_t rustauto_get_oom_hook(void);

#ifdef __cplusplus
}
#endif

#endif
