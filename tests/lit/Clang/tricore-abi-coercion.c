// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -ffreestanding -O2 -S -emit-llvm %s -o - | %FileCheck %s --check-prefixes=CHECK,TC37
// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc49x -ffreestanding -O2 -S -emit-llvm %s -o - | %FileCheck %s --check-prefixes=CHECK,TC49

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

// CHECK-LABEL: define dso_local i64 @pass_ret_s2(i64{{.*}})
struct S2 pass_ret_s2(struct S2 x) {
  x.a += x.b;
  return x;
}

struct MixedPI {
  const int *p;
  int n;
};

// CHECK-LABEL: define dso_local i64 @pass_ret_mixed(i64{{.*}})
struct MixedPI pass_ret_mixed(struct MixedPI m) {
  m.n += *m.p;
  return m;
}

// CHECK-LABEL: define dso_local void @pass_ret_s3(ptr{{.*}} sret(%struct.S3){{.*}}, ptr{{.*}})
struct S3 pass_ret_s3(struct S3 x) {
  x.a[0] += x.a[3];
  return x;
}

#if !defined(__TRICORE__) || !defined(__TRICORE_FPU__)
#error "Missing base TriCore macros"
#endif

// TC37-LABEL: define dso_local {{.*}}i32 @arch_id()
// TC49-LABEL: define dso_local {{.*}}i32 @arch_id()
int arch_id(void) {
#if defined(__TC18__) && defined(__TRICORE_DFPU__) && defined(__TRICORE_HV__)
  // TC49: ret i32 18
  return 18;
#elif defined(__TC162__) && !defined(__TRICORE_DFPU__)
  // TC37: ret i32 162
  return 162;
#else
#error "Unexpected TriCore CPU feature macros"
#endif
}
