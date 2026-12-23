// RUN: %clang --target=tricore-unknown-none-eabi -### %s 2>&1 | FileCheck --check-prefix=TC162 %s
// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -### %s 2>&1 | FileCheck --check-prefix=TC162 %s
// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc49x -### %s 2>&1 | FileCheck --check-prefix=TC18 %s
// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc4dx -### %s 2>&1 | FileCheck --check-prefix=TC18 %s
// RUN: %clang --target=rh850-unknown-none-eabi -### %s 2>&1 | FileCheck --check-prefix=G4MH %s
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g3m -### %s 2>&1 | FileCheck --check-prefix=G3M %s
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g3kh -### %s 2>&1 | FileCheck --check-prefix=G3M %s
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -### %s 2>&1 | FileCheck --check-prefix=G4MH %s
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -### %s 2>&1 | FileCheck --check-prefix=FXU %s

// TC162-NOT: warning: multilib
// TC162: clang-runtimes/tricore/tc162/lib/crt0.o
// TC162: clang-runtimes/tricore/tc162/lib/libclang_rt.builtins.a

// TC18-NOT: warning: multilib
// TC18: clang-runtimes/tricore/tc18/lib/crt0.o
// TC18: clang-runtimes/tricore/tc18/lib/libclang_rt.builtins.a

// G3M-NOT: warning: multilib
// G3M: clang-runtimes/rh850/g3m/lib/crt0.o
// G3M: clang-runtimes/rh850/g3m/lib/libclang_rt.builtins.a

// G4MH-NOT: warning: multilib
// G4MH: clang-runtimes/rh850/g4mh/lib/crt0.o
// G4MH: clang-runtimes/rh850/g4mh/lib/libclang_rt.builtins.a

// FXU-NOT: warning: multilib
// FXU: clang-runtimes/rh850/g4mh-fxu/lib/crt0.o
// FXU: clang-runtimes/rh850/g4mh-fxu/lib/libclang_rt.builtins.a

int main(void) { return 0; }
