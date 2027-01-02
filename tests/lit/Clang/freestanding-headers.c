// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -Wall -Werror -c %s -o %t.tc37.o
// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc49x -ffreestanding -Wall -Werror -c %s -o %t.tc49.o
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -Wall -Werror -c %s -o %t.rh.o
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -ffreestanding -Wall -Werror -c %s -o %t.fxu.o

#include <float.h>
#include <limits.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

_Static_assert(CHAR_BIT == 8, "CHAR_BIT must be 8");
_Static_assert(sizeof(void *) == 4, "pointer must be 32-bit");
_Static_assert(sizeof(int) == 4, "int must be 32-bit");
_Static_assert(sizeof(long) == 4, "long must be 32-bit");
_Static_assert(sizeof(long long) == 8, "long long must be 64-bit");
_Static_assert(sizeof(float) == 4, "float must be 32-bit");
_Static_assert(sizeof(double) == 8, "double must be 64-bit");
_Static_assert(sizeof(size_t) == 4, "size_t must be 32-bit");
_Static_assert(sizeof(ptrdiff_t) == 4, "ptrdiff_t must be 32-bit");
_Static_assert(sizeof(intptr_t) == 4, "intptr_t must be 32-bit");
_Static_assert(sizeof(uint64_t) == 8, "uint64_t must be 64-bit");
_Static_assert(sizeof(_Atomic uint64_t) == 8, "_Atomic uint64_t must be 64-bit");
_Static_assert(_Alignof(_Atomic uint64_t) == 8,
               "_Atomic uint64_t must be 8-byte aligned (MaxAtomicPromoteWidth=64)");
_Static_assert(FLT_MANT_DIG == 24, "IEEE-754 binary32");
_Static_assert(DBL_MANT_DIG == 53, "IEEE-754 binary64");

int freestanding_va_sum(int n, ...) {
  va_list ap;
  va_start(ap, n);
  int acc = 0;
  for (int i = 0; i < n; ++i)
    acc += va_arg(ap, int);
  va_end(ap);
  return acc;
}
