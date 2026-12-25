// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -mabi=ccrh -std=c11 -O2 -ffreestanding -fno-builtin -S %s -o - | %FileCheck %s --check-prefix=CCRH
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -std=c11 -O2 -ffreestanding -fno-builtin -S %s -o - | %FileCheck %s --check-prefix=EABI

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
// CCRH-DAG: st.w r7, 16[r3]
// CCRH-DAG: st.w r8, 20[r3]
// CCRH-DAG: st.w r9, 24[r3]
// EABI-LABEL: ccrh_vararg_sum:
// EABI: add -4, r3
// EABI-NOT: st.w r7, {{[1-9][0-9]*}}[r3]
// EABI-NOT: st.w r8, {{[0-9]+}}[r3]
// EABI-NOT: st.w r9, {{[1-9][0-9]*}}[r3]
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
