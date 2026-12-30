#ifndef _RUSTAUTO_DECIMAL_FLOAT_H
#define _RUSTAUTO_DECIMAL_FLOAT_H

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

#define RUSTAUTO_DECFLOAT_OVERFLOW  (1u << 0)
#define RUSTAUTO_DECFLOAT_UNDERFLOW (1u << 1)

/*
 * Scale non-negative finite double `v` by 10^e10 using a shared 23-entry
 * pow10 table and binary exponentiation cascade.
 *
 * When `range_flags` is non-NULL, it is cleared and updated with
 * RUSTAUTO_DECFLOAT_OVERFLOW or RUSTAUTO_DECFLOAT_UNDERFLOW on range errors.
 */
double __rustauto_scale_pow10_d(double v, int e10, unsigned int *range_flags);

/*
 * Parse an unsigned decimal floating-point literal (optional '.', up to 19
 * significant mantissa digits, and optional signed 'e'/'E' exponent) from `s`,
 * consuming at most `max_chars` characters (pass SIZE_MAX for unlimited).
 *
 * Returns 1 if at least one mantissa digit was parsed (writing the end pointer
 * to `*end_out` and non-negative magnitude to `*val_out`), or 0 if no digits
 * were found (leaving `*end_out = s` and `*val_out = 0.0`).
 *
 * When `range_flags` is non-NULL, it is cleared and set to
 * RUSTAUTO_DECFLOAT_OVERFLOW or RUSTAUTO_DECFLOAT_UNDERFLOW on range errors.
 */
int __rustauto_parse_decimal_double(const char *s,
                                    size_t max_chars,
                                    const char **end_out,
                                    double *val_out,
                                    unsigned int *range_flags);

#ifdef __cplusplus
}
#endif

#endif /* _RUSTAUTO_DECIMAL_FLOAT_H */
