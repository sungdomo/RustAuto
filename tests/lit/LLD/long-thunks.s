# RUN: %llvm-mc -triple=tricore-unknown-none-eabi -mcpu=tc37x -filetype=obj %repo/tests/codegen/tricore_long_thunk.s -o %t.tc.o
# RUN: %lld -flavor gnu -T%repo/tests/codegen/tricore_long_thunk.x %t.tc.o -o %t.tc.elf
# RUN: %llvm-objdump -d --mcpu=tc37x %t.tc.elf | %FileCheck %s --check-prefix=TC
# RUN: %llvm-mc -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj %repo/tests/codegen/rh850_long_thunk.s -o %t.rh.o
# RUN: %lld -flavor gnu -T%repo/tests/codegen/rh850_long_thunk.x %t.rh.o -o %t.rh.elf
# RUN: %llvm-objdump -d --mcpu=rh850g4mh %t.rh.elf | %FileCheck %s --check-prefix=RH

# TC-LABEL: <__TriCoreThunk_far_target>:
# TC: movh.a a3
# TC: lea a3
# TC: ji a3

# RH-LABEL: <__RH850Thunk_far_target>:
# RH: mov 4194304, r1
# RH: jmp [r1]
