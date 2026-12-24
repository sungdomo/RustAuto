#ifndef _RUSTAUTO_PROFILE_H
#define _RUSTAUTO_PROFILE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Freestanding LLVM Raw Profile v10 runtime API (for -fprofile-instr-generate
 * -fcoverage-mapping -fcoverage-mcdc and Rust -C instrument-coverage). */
uint64_t __llvm_profile_get_size_for_buffer(void);
int __llvm_profile_write_buffer(char *Buffer);
void __llvm_profile_reset_counters(void);
uint64_t __llvm_profile_get_magic(void);
uint64_t __llvm_profile_get_version(void);

extern int __llvm_profile_runtime;

#ifdef __cplusplus
}
#endif

#endif /* _RUSTAUTO_PROFILE_H */
