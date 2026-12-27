; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s --check-prefix=ASM
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 -verify-machineinstrs -filetype=asm %s -o /dev/null
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -filetype=obj %s -o %t.o
; RUN: %llvm-objdump -r %t.o | %FileCheck %s --check-prefix=RELOC

@sda_i8  = global i8  1, section ".sdata", align 1
@sda_i16 = global i16 2, section ".sdata", align 2
@sda_i32 = global i32 3, section ".sdata", align 4
@sda_f32 = global float 1.5, section ".sdata", align 4
@sda_f64 = global double 2.5, section ".sdata", align 8
@sda_a1  = constant i32 10, section ".sdata2", align 4
@sda_a8  = global i16 20, section ".sdata3", align 2
@sda_a9  = global i8 30, section ".sdata4", align 1

@z_i8  = global i8  4, section ".zdata", align 1
@z_i16 = global i16 5, section ".zdata", align 2
@z_i32 = global i32 6, section ".zdata", align 4
@z_f32 = global float 3.5, section ".zdata", align 4
@z_f64 = global double 4.5, section ".zbss", align 8

@reg_i8  = global i8  7, align 1
@reg_i16 = global i16 8, align 2
@reg_i32 = global i32 9, align 4
@reg_f32 = global float 5.5, align 4
@reg_f64 = global double 6.5, align 8
@reg_arr = global [8 x i32] zeroinitializer, align 4

; === 1. SDA BOL loads and stores ===

; ASM-LABEL: sda_i8_sext:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: ld.b d2, [a0]sda_i8
; ASM: ret
define i32 @sda_i8_sext() {
  %v = load i8, ptr @sda_i8, align 1
  %r = sext i8 %v to i32
  ret i32 %r
}

; ASM-LABEL: sda_i8_zext:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: ld.bu d2, [a0]sda_i8
; ASM: ret
define i32 @sda_i8_zext() {
  %v = load i8, ptr @sda_i8, align 1
  %r = zext i8 %v to i32
  ret i32 %r
}

; ASM-LABEL: sda_i8_store:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: st.b [a0]sda_i8, d4
; ASM: ret
define void @sda_i8_store(i8 %x) {
  store i8 %x, ptr @sda_i8, align 1
  ret void
}

; ASM-LABEL: sda_i16_sext:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: ld.h d2, [a0]sda_i16
; ASM: ret
define i32 @sda_i16_sext() {
  %v = load i16, ptr @sda_i16, align 2
  %r = sext i16 %v to i32
  ret i32 %r
}

; ASM-LABEL: sda_i16_zext:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: ld.hu d2, [a0]sda_i16
; ASM: ret
define i32 @sda_i16_zext() {
  %v = load i16, ptr @sda_i16, align 2
  %r = zext i16 %v to i32
  ret i32 %r
}

; ASM-LABEL: sda_i16_store:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: st.h [a0]sda_i16, d4
; ASM: ret
define void @sda_i16_store(i16 %x) {
  store i16 %x, ptr @sda_i16, align 2
  ret void
}

; ASM-LABEL: sda_i32_load_store_optsize:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: ld.w d{{[0-9]+}}, [a0]sda_i32
; ASM: st.w [a0]sda_i32, d{{[0-9]+}}
; ASM: ret
define i32 @sda_i32_load_store_optsize(i32 %d) minsize optsize {
  %v = load i32, ptr @sda_i32, align 4
  %n = add i32 %v, %d
  store i32 %n, ptr @sda_i32, align 4
  ret i32 %n
}

; ASM-LABEL: sda_a1_a8_a9_loads:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM-DAG: ld.w d{{[0-9]+}}, [a1]sda_a1
; ASM-DAG: ld.h d{{[0-9]+}}, [a8]sda_a8
; ASM-DAG: ld.bu d{{[0-9]+}}, [a9]sda_a9
; ASM: ret
define i32 @sda_a1_a8_a9_loads() {
  %v1 = load i32, ptr @sda_a1, align 4
  %v8 = load i16, ptr @sda_a8, align 2
  %e8 = sext i16 %v8 to i32
  %v9 = load i8, ptr @sda_a9, align 1
  %e9 = zext i8 %v9 to i32
  %s0 = add i32 %v1, %e8
  %s1 = add i32 %s0, %e9
  ret i32 %s1
}

; ASM-LABEL: sda_f32_load_store:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: ld.w d{{[0-9]+}}, [a0]sda_f32
; ASM: st.w [a0]sda_f32, d{{[0-9]+}}
; ASM: ret
define float @sda_f32_load_store(float %x) minsize optsize {
  %v = load float, ptr @sda_f32, align 4
  %r = fadd float %v, %x
  store float %r, ptr @sda_f32, align 4
  ret float %r
}

; ASM-LABEL: sda_f64_load_store:
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: lea [[A:a[0-9]+]], [a0]sda_f64
; ASM: ld.d e{{[0-9]+}}, {{\[}}[[A]]{{\]}}0
; ASM: st.d {{\[}}[[A]]{{\]}}0, e{{[0-9]+}}
; ASM: ret
define double @sda_f64_load_store(double %x) {
  %v = load double, ptr @sda_f64, align 8
  %r = fadd double %v, %x
  store double %r, ptr @sda_f64, align 8
  ret double %r
}

; ASM-LABEL: sda_atomic_ops:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: ld.w d{{[0-9]+}}, [a0]sda_i32
; ASM: st.w [a0]sda_i32, d{{[0-9]+}}
; ASM: ret
define i32 @sda_atomic_ops(i32 %x) {
  %v = load atomic i32, ptr @sda_i32 acquire, align 4
  store atomic i32 %x, ptr @sda_i32 release, align 4
  ret i32 %v
}

; === 2. ABS18 (.zdata / .zbss) loads and stores ===

; ASM-LABEL: abs18_i8_sext_zext_store:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM-DAG: ld.b d{{[0-9]+}}, z_i8
; ASM-DAG: st.b z_i8, d{{[0-9]+}}
; ASM: ret
define i32 @abs18_i8_sext_zext_store(i8 %x) {
  %v = load i8, ptr @z_i8, align 1
  store i8 %x, ptr @z_i8, align 1
  %r = sext i8 %v to i32
  ret i32 %r
}

; ASM-LABEL: abs18_i8_zext:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: ld.bu d2, z_i8
; ASM: ret
define i32 @abs18_i8_zext() minsize optsize {
  %v = load i8, ptr @z_i8, align 1
  %r = zext i8 %v to i32
  ret i32 %r
}

; ASM-LABEL: abs18_i16_sext_store:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: ld.h d{{[0-9]+}}, z_i16
; ASM: st.h z_i16, d{{[0-9]+}}
; ASM: ret
define i32 @abs18_i16_sext_store(i16 %x) {
  %v = load i16, ptr @z_i16, align 2
  store i16 %x, ptr @z_i16, align 2
  %r = sext i16 %v to i32
  ret i32 %r
}

; ASM-LABEL: abs18_i16_zext:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: ld.hu d2, z_i16
; ASM: ret
define i32 @abs18_i16_zext() {
  %v = load i16, ptr @z_i16, align 2
  %r = zext i16 %v to i32
  ret i32 %r
}

; ASM-LABEL: abs18_i32_optsize:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: ld.w d{{[0-9]+}}, z_i32
; ASM: st.w z_i32, d{{[0-9]+}}
; ASM: ret
define i32 @abs18_i32_optsize(i32 %x) minsize optsize {
  %v = load i32, ptr @z_i32, align 4
  store i32 %x, ptr @z_i32, align 4
  ret i32 %v
}

; ASM-LABEL: abs18_f32_load_store:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: ld.w d{{[0-9]+}}, z_f32
; ASM: st.w z_f32, d{{[0-9]+}}
; ASM: ret
define float @abs18_f32_load_store(float %x) {
  %v = load float, ptr @z_f32, align 4
  %r = fadd float %v, %x
  store float %r, ptr @z_f32, align 4
  ret float %r
}

; ASM-LABEL: abs18_f64_load_store:
; ASM-NOT: lea
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: ld.d e{{[0-9]+}}, z_f64
; ASM: st.d z_f64, e{{[0-9]+}}
; ASM: ret
define double @abs18_f64_load_store(double %x) {
  %v = load double, ptr @z_f64, align 8
  %r = fadd double %v, %x
  store double %r, ptr @z_f64, align 8
  ret double %r
}

; === 3. Regular global and constant-pool folded BOL loads and stores ===

; ASM-LABEL: reg_i8_sext_store:
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: movh.a [[A:a[0-9]+]], hi:reg_i8
; ASM: ld.b d{{[0-9]+}}, {{\[}}[[A]]{{\]}}lo:reg_i8
; ASM: st.b {{\[}}[[A]]{{\]}}lo:reg_i8, d{{[0-9]+}}
; ASM: ret
define i32 @reg_i8_sext_store(i8 %x) {
  %v = load i8, ptr @reg_i8, align 1
  store i8 %x, ptr @reg_i8, align 1
  %r = sext i8 %v to i32
  ret i32 %r
}

; ASM-LABEL: reg_i16_zext_store:
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: movh.a [[A:a[0-9]+]], hi:reg_i16
; ASM: ld.hu d{{[0-9]+}}, {{\[}}[[A]]{{\]}}lo:reg_i16
; ASM: st.h {{\[}}[[A]]{{\]}}lo:reg_i16, d{{[0-9]+}}
; ASM: ret
define i32 @reg_i16_zext_store(i16 %x) {
  %v = load i16, ptr @reg_i16, align 2
  store i16 %x, ptr @reg_i16, align 2
  %r = zext i16 %v to i32
  ret i32 %r
}

; ASM-LABEL: reg_i32_optsize:
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: movh.a [[A:a[0-9]+]], hi:reg_i32
; ASM: ld.w d{{[0-9]+}}, {{\[}}[[A]]{{\]}}lo:reg_i32
; ASM: st.w {{\[}}[[A]]{{\]}}lo:reg_i32, d{{[0-9]+}}
; ASM: ret
define i32 @reg_i32_optsize(i32 %x) minsize optsize {
  %v = load i32, ptr @reg_i32, align 4
  store i32 %x, ptr @reg_i32, align 4
  ret i32 %v
}

; ASM-LABEL: reg_f32_load_store:
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: movh.a [[A:a[0-9]+]], hi:reg_f32
; ASM: ld.w d{{[0-9]+}}, {{\[}}[[A]]{{\]}}lo:reg_f32
; ASM: st.w {{\[}}[[A]]{{\]}}lo:reg_f32, d{{[0-9]+}}
; ASM: ret
define float @reg_f32_load_store(float %x) minsize optsize {
  %v = load float, ptr @reg_f32, align 4
  %r = fadd float %v, %x
  store float %r, ptr @reg_f32, align 4
  ret float %r
}

; ASM-LABEL: reg_f64_load_store:
; ASM-NOT: mov.d
; ASM-NOT: mov.a
; ASM: movh.a [[A:a[0-9]+]], hi:reg_f64
; ASM: lea [[B:a[0-9]+]], {{\[}}[[A]]{{\]}}lo:reg_f64
; ASM: ld.d e{{[0-9]+}}, {{\[}}[[B]]{{\]}}0
; ASM: st.d {{\[}}[[B]]{{\]}}0, e{{[0-9]+}}
; ASM: ret
define double @reg_f64_load_store(double %x) {
  %v = load double, ptr @reg_f64, align 8
  %r = fadd double %v, %x
  store double %r, ptr @reg_f64, align 8
  ret double %r
}

; === 4. Escaping address materialization remains valid ===

; ASM-LABEL: escape_sda_addr:
; ASM: lea {{a[0-9]+}}, [a0]sda_i32
; ASM: ret
define ptr @escape_sda_addr() {
  ret ptr @sda_i32
}

; ASM-LABEL: escape_abs18_addr:
; ASM: lea {{a[0-9]+}}, z_i32
; ASM: ret
define ptr @escape_abs18_addr() {
  ret ptr @z_i32
}

; ASM-LABEL: escape_reg_addr:
; ASM: movh d{{[0-9]+}}, hi:reg_i32
; ASM: addi d{{[0-9]+}}, d{{[0-9]+}}, lo:reg_i32
; ASM: ret
define ptr @escape_reg_addr() {
  ret ptr @reg_i32
}

; === 5. Variable-indexed global access is NOT folded into symbol relocation ===

; ASM-LABEL: indexed_reg_load:
; ASM: addsc.a
; ASM: ret
define i32 @indexed_reg_load(i32 %idx) {
  %p = getelementptr inbounds [8 x i32], ptr @reg_arr, i32 0, i32 %idx
  %v = load i32, ptr %p, align 4
  ret i32 %v
}

; RELOC-DAG: R_TRICORE_16SM sda_i8
; RELOC-DAG: R_TRICORE_16SM sda_i16
; RELOC-DAG: R_TRICORE_16SM sda_i32
; RELOC-DAG: R_TRICORE_16SB sda_a1
; RELOC-DAG: R_TRICORE_16S2 sda_a8
; RELOC-DAG: R_TRICORE_16S3 sda_a9
; RELOC-DAG: R_TRICORE_18ABS z_i8
; RELOC-DAG: R_TRICORE_18ABS z_i16
; RELOC-DAG: R_TRICORE_18ABS z_i32
; RELOC-DAG: R_TRICORE_18ABS z_f64
; RELOC-DAG: R_TRICORE_HI reg_i32
; RELOC-DAG: R_TRICORE_LO2 reg_i32
