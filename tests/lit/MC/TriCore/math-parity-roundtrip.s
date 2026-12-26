# RUN: %llvm-mc -triple=tricore-unknown-none-eabi -mcpu=tc49x -filetype=obj %s -o %t.o
# RUN: %llvm-objdump -d --mcpu=tc49x %t.o | %FileCheck %s

.text
.globl tricore_math_parity_mc
tricore_math_parity_mc:
# CHECK: 0b 54 e0 20{{.*}}absdif d2, d4, d5
  absdif d2, d4, d5
# CHECK: 0b 40 d0 21{{.*}}abss d2, d4
  abss d2, d4
# CHECK: 4b 04 20 20{{.*}}parity d2, d4
  parity d2, d4
