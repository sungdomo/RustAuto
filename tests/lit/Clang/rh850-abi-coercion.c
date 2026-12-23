// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -ffreestanding -O2 -S -emit-llvm %s -o - | %FileCheck %s --check-prefixes=CHECK,G4MH
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -ffreestanding -O2 -S -emit-llvm %s -o - | %FileCheck %s --check-prefixes=CHECK,FXU

#include <stdint.h>

struct S1 {
  uint8_t a;
};

struct S2 {
  uint32_t a;
  uint32_t b;
};

struct S3 {
  uint32_t a[4];
};

// CHECK-LABEL: define dso_local {{.*}}i32 @pass_ret_s1(i32{{.*}})
struct S1 pass_ret_s1(struct S1 x) {
  x.a += 1;
  return x;
}

// CHECK-LABEL: define dso_local [2 x i32] @pass_ret_s2([2 x i32]{{.*}})
struct S2 pass_ret_s2(struct S2 x) {
  x.a += x.b;
  return x;
}

// CHECK-LABEL: define dso_local void @pass_ret_s3(ptr{{.*}} sret(%struct.S3){{.*}}, ptr{{.*}})
struct S3 pass_ret_s3(struct S3 x) {
  x.a[0] += x.a[3];
  return x;
}

#if !defined(__RH850__) || !defined(__RH850G4MH__) || !defined(__RH850_FPU__) || !defined(__RH850_HV__)
#error "Missing base RH850 G4MH macros"
#endif

// G4MH-LABEL: define dso_local {{.*}}i32 @arch_id()
// FXU-LABEL: define dso_local {{.*}}i32 @arch_id()
int arch_id(void) {
#if defined(__RH850_SIMD__)
  // FXU: ret i32 405
  return 405;
#else
  // G4MH: ret i32 400
  return 400;
#endif
}
