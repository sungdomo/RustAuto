// RUN: %clang --target=tricore-unknown-none-eabi -### %s 2>&1 | FileCheck --check-prefix=TC162 %s
// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -### %s 2>&1 | FileCheck --check-prefix=TC162 %s
// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc49x -### %s 2>&1 | FileCheck --check-prefix=TC18 %s
// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc4dx -### %s 2>&1 | FileCheck --check-prefix=TC18 %s
// RUN: %clang --target=rh850-unknown-none-eabi -### %s 2>&1 | FileCheck --check-prefix=G4MH %s
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g3m -### %s 2>&1 | FileCheck --check-prefix=G3M %s
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g3kh -### %s 2>&1 | FileCheck --check-prefix=G3M %s
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -### %s 2>&1 | FileCheck --check-prefix=G4MH %s
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -### %s 2>&1 | FileCheck --check-prefix=FXU %s
// RUN: %clang --target=rh850-unknown-none-ccrh -### %s 2>&1 | FileCheck --check-prefix=G4MH_CCRH %s
// RUN: %clang --target=rh850-unknown-none-ccrh -mcpu=rh850g3m -### %s 2>&1 | FileCheck --check-prefix=G3M_CCRH %s
// RUN: %clang --target=rh850-unknown-none-ccrh -mcpu=rh850g3kh -### %s 2>&1 | FileCheck --check-prefix=G3M_CCRH %s
// RUN: %clang --target=rh850-unknown-none-ccrh -mcpu=rh850g4mh -### %s 2>&1 | FileCheck --check-prefix=G4MH_CCRH %s
// RUN: %clang --target=rh850-unknown-none-ccrh -mcpu=rh850g4mh-fxu -### %s 2>&1 | FileCheck --check-prefix=FXU_CCRH %s
// RUN: %clang --target=rh850-unknown-none-eabi -mabi=ccrh -### %s 2>&1 | FileCheck --check-prefix=G4MH_CCRH %s
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g3m -mabi=ccrh -### %s 2>&1 | FileCheck --check-prefix=G3M_CCRH %s
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g3kh -mabi=ccrh -### %s 2>&1 | FileCheck --check-prefix=G3M_CCRH %s
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -mabi=ccrh -### %s 2>&1 | FileCheck --check-prefix=FXU_CCRH %s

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

// G3M_CCRH-NOT: warning: multilib
// G3M_CCRH: clang-runtimes/rh850/g3m-ccrh/lib/crt0.o
// G3M_CCRH: clang-runtimes/rh850/g3m-ccrh/lib/libclang_rt.builtins.a

// G4MH_CCRH-NOT: warning: multilib
// G4MH_CCRH: clang-runtimes/rh850/g4mh-ccrh/lib/crt0.o
// G4MH_CCRH: clang-runtimes/rh850/g4mh-ccrh/lib/libclang_rt.builtins.a

// FXU_CCRH-NOT: warning: multilib
// FXU_CCRH: clang-runtimes/rh850/g4mh-fxu-ccrh/lib/crt0.o
// FXU_CCRH: clang-runtimes/rh850/g4mh-fxu-ccrh/lib/libclang_rt.builtins.a

int main(void) { return 0; }
