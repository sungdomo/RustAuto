#ifndef _RUSTAUTO_TWOWAY_H
#define _RUSTAUTO_TWOWAY_H

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/*
 * Two-Way substring search over a bounded byte buffer that may contain
 * embedded NUL bytes.
 *
 * Returns the 0-based byte offset of the first occurrence of `needle[0..nlen)`
 * within `haystack[0..hlen)`, or `(size_t)-1` if not found.
 */
size_t __rustauto_twoway_find_bytes(const unsigned char *haystack, size_t hlen,
                                    const unsigned char *needle, size_t nlen);

/*
 * Two-Way substring search over a NUL-terminated haystack using lazy chunked
 * NUL-sentinel scanning (avoiding an upfront strlen on `haystack`).
 *
 * Returns a pointer to the first occurrence of `needle[0..nlen)` in
 * `haystack`, or NULL if not found before the terminating NUL byte.
 */
const unsigned char *__rustauto_twoway_find_cstr(const unsigned char *haystack,
                                                 const unsigned char *needle,
                                                 size_t nlen);

#ifdef __cplusplus
}
#endif

#endif /* _RUSTAUTO_TWOWAY_H */
