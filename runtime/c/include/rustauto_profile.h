#ifndef _RUSTAUTO_PROFILE_H
#define _RUSTAUTO_PROFILE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Status codes returned by hardened RustAuto profile runtime functions. */
#define RUSTAUTO_PROF_OK 0
#define RUSTAUTO_PROF_ERR_NULL (-1)
#define RUSTAUTO_PROF_ERR_TOO_SMALL (-2)
#define RUSTAUTO_PROF_ERR_INVALID (-3)
#define RUSTAUTO_PROF_ERR_SINK (-4)

/* User callback invoked by rustauto_profile_stream for each emitted chunk.
 * Must return 0 on success or a non-zero value to abort streaming. */
typedef int (*rustauto_profile_sink_fn)(const uint8_t *chunk, size_t len,
                                        void *ctx);

/* Freestanding LLVM Raw Profile v10 runtime API (for -fprofile-instr-generate
 * -fcoverage-mapping -fcoverage-mcdc and Rust -C instrument-coverage=mcdc). */
uint64_t __llvm_profile_get_size_for_buffer(void);
int __llvm_profile_write_buffer(char *Buffer);
void __llvm_profile_reset_counters(void);
uint64_t __llvm_profile_get_magic(void);
uint64_t __llvm_profile_get_version(void);

/* Hardened bounds-checked, streaming, and SMP/ISR-synchronized runtime API. */
int rustauto_profile_write_buffer(uint8_t *buf, size_t buf_len,
                                  size_t *written_out);
int rustauto_profile_stream(uint8_t *scratch, size_t scratch_len,
                            rustauto_profile_sink_fn sink, void *ctx,
                            size_t *total_written_out);
void rustauto_profile_reset_counters(void);

extern int __llvm_profile_runtime;

#ifdef __cplusplus
}
#endif

#endif /* _RUSTAUTO_PROFILE_H */
