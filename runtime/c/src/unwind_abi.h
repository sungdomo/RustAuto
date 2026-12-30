#ifndef _RUSTAUTO_UNWIND_ABI_H
#define _RUSTAUTO_UNWIND_ABI_H

#include <cstddef>
#include <cstdint>

/* Itanium _Unwind_Exception header (offsets: class @0, cleanup @8, private @12/16). */
struct UnwindException {
  uint64_t exception_class;
  void (*exception_cleanup)(int reason, UnwindException *exc);
  uint32_t private_1;
  uint32_t private_2;
};

static_assert(offsetof(UnwindException, exception_class) == 0u,
              "UnwindException::exception_class offset mismatch");

#endif
