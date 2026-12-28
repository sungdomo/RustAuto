// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 -S %s -o - | %FileCheck %s
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -ffreestanding -O2 -S %s -o - | %FileCheck %s
// RUN: %not %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -fsyntax-only -DTEST_BAD_OPT %s 2>&1 | %FileCheck %s --check-prefix=ERR-OPT
// RUN: %not %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -fsyntax-only -DTEST_BAD_ENABLE %s 2>&1 | %FileCheck %s --check-prefix=ERR-ENABLE

#if defined(TEST_BAD_OPT)
// ERR-OPT: error: unsupported option 'bogus=1' in '#pragma interrupt'
#pragma interrupt bad_isr(bogus=1)
void bad_isr(void) {}
#elif defined(TEST_BAD_ENABLE)
// ERR-ENABLE: error: unsupported option 'enable=maybe' in '#pragma interrupt'
#pragma interrupt bad_isr2(enable=maybe)
void bad_isr2(void) {}
#else

volatile float g_fp;

// Basic EI interrupt via bare #pragma interrupt.
// CHECK-LABEL: ccrh_ei_isr:
// CHECK-NOT: stsr 6,
// CHECK: eiret
#pragma interrupt ccrh_ei_isr
void ccrh_ei_isr(void) {
  volatile int x = 1;
  (void)x;
}

// EI interrupt with channel and enable=false after forward declaration.
// CHECK-LABEL: ccrh_ei_chan_isr:
// CHECK-NOT: stsr 6,
// CHECK: eiret
void ccrh_ei_chan_isr(void);
#pragma interrupt ccrh_ei_chan_isr(channel=10, enable=false)
void ccrh_ei_chan_isr(void) {
  volatile int x = 2;
  (void)x;
}

// FE-level interrupt via #pragma interrupt fn(fe).
// CHECK-LABEL: ccrh_fe_isr:
// CHECK-NOT: stsr 6,
// CHECK: feret
#pragma interrupt ccrh_fe_isr(fe)
void ccrh_fe_isr(void) {
  volatile int y = 3;
  (void)y;
}

// Register-banked EI interrupt via #pragma interrupt fn(using=bank).
// CHECK-LABEL: ccrh_bank_isr:
// CHECK: resbank
// CHECK: eiret
#pragma interrupt ccrh_bank_isr(using=bank)
void ccrh_bank_isr(void) {
  volatile int z = 4;
  (void)z;
}

// Nested EI interrupt via #pragma interrupt fn(enable=true).
// CHECK-LABEL: ccrh_nested_isr:
// CHECK: stsr 0, r1, 0
// CHECK: stsr 1, r1, 0
// CHECK: ei
// CHECK: di
// CHECK: ldsr r1, 1, 0
// CHECK: ldsr r1, 0, 0
// CHECK: eiret
#pragma interrupt ccrh_nested_isr(enable=true)
void ccrh_nested_isr(void) {
  volatile int n = 5;
  (void)n;
}

// FPU EI interrupt with channel and fpu=true preserves FPSR.
// CHECK-LABEL: ccrh_fpu_isr:
// CHECK: stsr 6, r1, 0
// CHECK: ldsr r1, 6, 0
// CHECK: eiret
#pragma interrupt ccrh_fpu_isr(channel=20, fpu=true)
void ccrh_fpu_isr(void) {
  g_fp = g_fp + 1.0f;
}

#endif
