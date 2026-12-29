; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 < %s | %FileCheck %s --check-prefix=TC49X
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -filetype=obj %s -o %t.o
; RUN: %llvm-objdump -d %t.o | %FileCheck %s --check-prefix=OBJ

; Non-trivial f64 literals from bench_dfpu must be pooled in .rodata and loaded
; via ld.d instead of materialized inline with dual movh/addi pairs.
define double @pool_f64_dfpu(double %x, double %y) minsize optsize {
  %a = fmul double %x, 9.995000e-01
  %b = fmul double %y, -2.500000e-02
  %c = fadd double %a, %b
  ret double %c
}

; TC49X-LABEL: pool_f64_dfpu:
; TC49X-NOT: mov.d
; TC49X-NOT: mov.a
; TC49X: movh.a [[A:a[0-9]+]], hi:.LCPI0_
; TC49X: lea [[B:a[0-9]+]], {{\[}}[[A]]{{\]}}lo:.LCPI0_
; TC49X: ld.d e{{[0-9]+}}, {{\[}}[[B]]{{\]}}0
; TC49X: ret

; Zero and single-instruction f64/f32 literals must remain inline without
; constant-pool loads.
define double @inline_small_f64(double %x) minsize optsize {
  %a = fadd double %x, 0.000000e+00
  %b = fmul double %a, 1.024000e+03
  ret double %b
}

; TC49X-LABEL: inline_small_f64:
; TC49X-NOT: .LCPI
; TC49X: movh d{{[0-9]+}}, 16528
; TC49X: ret

define float @inline_small_f32(float %x) minsize optsize {
  %a = fmul float %x, 1.024000e+03
  ret float %a
}

; TC49X-LABEL: inline_small_f32:
; TC49X-NOT: .LCPI
; TC49X: movh d{{[0-9]+}}, 17536
; TC49X: ret

; Multi-instruction f32 literals pool under minsize/optsize.
define float @pool_f32_minsize(float %x) minsize optsize {
  %a = fmul float %x, 0x3FF3C0CA40000000
  ret float %a
}

; TC49X-LABEL: pool_f32_minsize:
; TC49X-NOT: mov.d
; TC49X-NOT: mov.a
; TC49X: movh.a [[A:a[0-9]+]], hi:.LCPI
; TC49X: ld.w d{{[0-9]+}}, {{\[}}[[A]]{{\]}}lo:.LCPI
; TC49X: ret

; Large stack-frame word access (offset >= 512, <= 1020) lowers via BOL and
; compresses to 16-bit SP-relative ld.w/st.w when D15 is allocated via hints.
define void @bol_sp_compress(i32 %x, ptr %out) minsize optsize {
  %slot = alloca i32, align 4
  %pad = alloca [140 x i32], align 4
  %p0 = getelementptr inbounds [140 x i32], ptr %pad, i32 0, i32 0
  store volatile i32 %x, ptr %p0, align 4
  store volatile i32 %x, ptr %slot, align 4
  %v = load volatile i32, ptr %slot, align 4
  store i32 %v, ptr %out, align 4
  ret void
}

; TC49X-LABEL: bol_sp_compress:
; TC49X: st.w [a10]560, d15
; TC49X: ld.w d15, [a10]560
; TC49X: ret
; OBJ-LABEL: <bol_sp_compress>:
; OBJ: 78 8c        st.w [a10]560, d15
; OBJ: 58 8c        ld.w d15, [a10]560

; Base pointer with multiple small-offset loads/stores is hinted to A15 so
; TriCoreCompressInstPass compresses them into 16-bit [a15]off forms.
define i32 @hint_a15_struct_loads(ptr %p) minsize optsize {
  %p1 = getelementptr inbounds i32, ptr %p, i32 1
  %p2 = getelementptr inbounds i32, ptr %p, i32 2
  %p3 = getelementptr inbounds i32, ptr %p, i32 3
  %v1 = load i32, ptr %p1, align 4
  %v2 = load i32, ptr %p2, align 4
  %v3 = load i32, ptr %p3, align 4
  %s1 = add i32 %v1, %v2
  %s2 = add i32 %s1, %v3
  ret i32 %s2
}

; TC49X-LABEL: hint_a15_struct_loads:
; TC49X: ld.w d{{[0-9]+}}, [a15]4
; TC49X: ld.w d{{[0-9]+}}, [a15]8
; TC49X: ld.w d{{[0-9]+}}, [a15]12
; TC49X: ret

; Base pointer with small byte (1..15) and even halfword (2..30) offsets is
; hinted to A15 so TriCoreCompressInstPass compresses them into 16-bit forms.
define i32 @hint_a15_byte_halfword_loads(ptr %p) minsize optsize {
  %b1 = getelementptr inbounds i8, ptr %p, i32 1
  %b2 = getelementptr inbounds i8, ptr %p, i32 3
  %h1 = getelementptr inbounds i16, ptr %p, i32 2
  %h2 = getelementptr inbounds i16, ptr %p, i32 3
  %vb1 = load i8, ptr %b1, align 1
  %vb2 = load i8, ptr %b2, align 1
  %vh1 = load i16, ptr %h1, align 2
  %vh2 = load i16, ptr %h2, align 2
  %zb1 = zext i8 %vb1 to i32
  %zb2 = zext i8 %vb2 to i32
  %sh1 = sext i16 %vh1 to i32
  %sh2 = sext i16 %vh2 to i32
  %s1 = add i32 %zb1, %zb2
  %s2 = add i32 %s1, %sh1
  %s3 = add i32 %s2, %sh2
  ret i32 %s3
}

; TC49X-LABEL: hint_a15_byte_halfword_loads:
; TC49X: ld.bu d{{[0-9]+}}, [a15]1
; TC49X: ld.bu d{{[0-9]+}}, [a15]3
; TC49X: ld.h d{{[0-9]+}}, [a15]4
; TC49X: ld.h d{{[0-9]+}}, [a15]6
; TC49X: ret
; OBJ-LABEL: <hint_a15_byte_halfword_loads>:
; OBJ: 08 1{{[0-9a-f]}}        ld.bu d{{[0-9]+}}, [a15]1
; OBJ: 08 3{{[0-9a-f]}}        ld.bu d{{[0-9]+}}, [a15]3
; OBJ: 88 2{{[0-9a-f]}}        ld.h d{{[0-9]+}}, [a15]4
; OBJ: 88 3{{[0-9a-f]}}        ld.h d{{[0-9]+}}, [a15]6

define void @hint_a15_byte_halfword_stores(ptr %p, i8 %b, i16 %h) minsize optsize {
  %b1 = getelementptr inbounds i8, ptr %p, i32 1
  %b2 = getelementptr inbounds i8, ptr %p, i32 2
  %h1 = getelementptr inbounds i16, ptr %p, i32 2
  %h2 = getelementptr inbounds i16, ptr %p, i32 3
  store volatile i8 %b, ptr %b1, align 1
  store volatile i8 %b, ptr %b2, align 1
  store volatile i16 %h, ptr %h1, align 2
  store volatile i16 %h, ptr %h2, align 2
  ret void
}

; TC49X-LABEL: hint_a15_byte_halfword_stores:
; TC49X: st.b [a15]1, d{{[0-9]+}}
; TC49X: st.b [a15]2, d{{[0-9]+}}
; TC49X: st.h [a15]4, d{{[0-9]+}}
; TC49X: st.h [a15]6, d{{[0-9]+}}
; TC49X: ret
; OBJ-LABEL: <hint_a15_byte_halfword_stores>:
; OBJ: 28 1{{[0-9a-f]}}        st.b [a15]1, d{{[0-9]+}}
; OBJ: 28 2{{[0-9a-f]}}        st.b [a15]2, d{{[0-9]+}}
; OBJ: a8 2{{[0-9a-f]}}        st.h [a15]4, d{{[0-9]+}}
; OBJ: a8 3{{[0-9a-f]}}        st.h [a15]6, d{{[0-9]+}}

; Spilled/reloaded address registers (ST32_a/LD32_a) are hinted to A15 even at
; stack offset 0 with a 4-byte frame, compressing to 16-bit SP-relative forms.
define ptr @hint_a15_sp_addr_spill(ptr %p0) minsize optsize {
  %r0 = call ptr asm sideeffect "", "=a"()
  call void asm sideeffect "", "~{a2},~{a4},~{a5},~{a6},~{a7},~{a12},~{a13},~{a14},~{a15}"()
  %o0 = call ptr asm sideeffect "", "=a,a"(ptr %r0)
  ret ptr %o0
}

; TC49X-LABEL: hint_a15_sp_addr_spill:
; TC49X: st.a [a10]0, a15
; TC49X: ld.a a15, [a10]0
; TC49X: ret
; OBJ-LABEL: <hint_a15_sp_addr_spill>:
; OBJ: f8 00        st.a [a10]0, a15
; OBJ: d8 00        ld.a a15, [a10]0
