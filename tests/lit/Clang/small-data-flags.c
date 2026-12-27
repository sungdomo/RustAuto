// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -O2 -G 8 -S %s -o - | %FileCheck %s --check-prefix=TC-SDA
// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -O2 -msmall-data=8 -S %s -o - | %FileCheck %s --check-prefix=TC-SDA
// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -O2 --default-near-size=8 -S %s -o - | %FileCheck %s --check-prefix=TC-SDA
// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -O2 -Xsdata=8 -S %s -o - | %FileCheck %s --check-prefix=TC-SDA
// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -O2 -S %s -o - | %FileCheck %s --check-prefix=TC-DEFAULT

// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 -G 8 -S %s -o - | %FileCheck %s --check-prefix=RH-SDA
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 -msmall-data=8 -S %s -o - | %FileCheck %s --check-prefix=RH-SDA
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 --default-near-size=8 -S %s -o - | %FileCheck %s --check-prefix=RH-SDA
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 -Xsdata=8 -S %s -o - | %FileCheck %s --check-prefix=RH-SDA
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 -S %s -o - | %FileCheck %s --check-prefix=RH-DEFAULT

#include <stdint.h>

int32_t small4 = 42;
int64_t small8 = 0x123456789LL;
int32_t small_bss = 0;
const int32_t small_ro = 7;
int32_t large16[4] = {1, 2, 3, 4};
__attribute__((section(".custom_sec"))) int32_t explicit_sec = 9;

const int32_t *get_ro(void) { return &small_ro; }

int32_t read_all(void) {
  return small4 + (int32_t)small8 + small_bss + large16[0] + explicit_sec;
}

// TC-SDA-LABEL: get_ro:
// TC-SDA: lea {{a[0-9]+}}, [a1]small_ro
// TC-SDA-LABEL: read_all:
// TC-SDA-DAG: lea {{a[0-9]+}}, [a0]small4
// TC-SDA-DAG: lea {{a[0-9]+}}, [a0]small8
// TC-SDA-DAG: lea {{a[0-9]+}}, [a0]small_bss
// TC-SDA-DAG: movh{{(\.a)?}} {{[ad][0-9]+}}, hi:large16
// TC-SDA-DAG: movh{{(\.a)?}} {{[ad][0-9]+}}, hi:explicit_sec
// TC-SDA-DAG: .section .sdata,"aw",@progbits
// TC-SDA-DAG: .section .sbss,"aw",@nobits
// TC-SDA-DAG: .section .sdata2,"a",@progbits
// TC-SDA-DAG: .section .custom_sec,"aw",@progbits

// TC-DEFAULT-LABEL: get_ro:
// TC-DEFAULT-NOT: [a1]small_ro
// TC-DEFAULT: movh{{(\.a)?}} {{[ad][0-9]+}}, hi:small_ro
// TC-DEFAULT-LABEL: read_all:
// TC-DEFAULT-NOT: [a0]small4
// TC-DEFAULT: movh{{(\.a)?}} {{[ad][0-9]+}}, hi:small4

// RH-SDA-LABEL: read_all:
// RH-SDA-NOT: addi {{small4|small8|small_bss}}, gp
// RH-SDA-DAG: ld.w small4[gp], r{{[0-9]+}}
// RH-SDA-DAG: ld.w small8[gp], r{{[0-9]+}}
// RH-SDA-DAG: ld.w small_bss[gp], r{{[0-9]+}}
// RH-SDA-DAG: mov large16, r{{[0-9]+}}
// RH-SDA-DAG: mov explicit_sec, r{{[0-9]+}}
// RH-SDA-DAG: .section .sdata,"aw",@progbits
// RH-SDA-DAG: .section .sbss,"aw",@nobits
// RH-SDA-DAG: .section .custom_sec,"aw",@progbits

// RH-DEFAULT-LABEL: read_all:
// RH-DEFAULT-NOT: small4[gp]
// RH-DEFAULT-NOT: addi small4, gp
// RH-DEFAULT: mov small4, r{{[0-9]+}}
