// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -mabi=ccrh -std=c11 -O2 -ffreestanding -fno-builtin -S %s -o - | %filecheck %s --check-prefix=CCRH
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -std=c11 -O2 -ffreestanding -fno-builtin -S %s -o - | %filecheck %s --check-prefix=EABI

#include <stdarg.h>
#include <stdint.h>

typedef struct {
  uint32_t a;
  uint32_t b;
} Pair;

// CCRH-LABEL: _ccrh_i32_i64:
// CCRH-DAG: r7
// CCRH-DAG: r8
// EABI-LABEL: ccrh_i32_i64:
// EABI-DAG: r8
// EABI-DAG: r9
int64_t ccrh_i32_i64(int32_t a, int64_t b) { return (int64_t)a + b; }

// CCRH-LABEL: _ccrh_make_pair:
// CCRH: [r6]
// EABI-LABEL: ccrh_make_pair:
// EABI-DAG: r10
// EABI-DAG: r11
Pair ccrh_make_pair(uint32_t a, uint32_t b) {
  Pair p = {a + 3u, b + 5u};
  return p;
}

// CCRH-LABEL: _ccrh_vararg_sum:
// CCRH-DAG: st.w r7
// CCRH-DAG: st.w r8
// CCRH-DAG: st.w r9
// EABI-LABEL: ccrh_vararg_sum:
// EABI-NOT: st.w r7
// EABI-NOT: st.w r8
// EABI-NOT: st.w r9
uint32_t ccrh_vararg_sum(uint32_t n, ...) {
  va_list ap;
  va_start(ap, n);
  uint32_t s = 0;
  for (uint32_t i = 0; i < n; ++i) {
    s += va_arg(ap, uint32_t);
  }
  va_end(ap);
  return s;
}
