; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 < %s | %FileCheck %s --check-prefix=TC49X
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 < %s | %FileCheck %s --check-prefix=TC37X

declare float @llvm.sqrt.f32(float)
declare double @llvm.sqrt.f64(double)
declare float @llvm.floor.f32(float)
declare double @llvm.floor.f64(double)

; --- f32 SETCC: ordered, unordered, constant, and branch ---

define i32 @f32_fcmp_oeq(float %a, float %b) {
  %c = fcmp oeq float %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; TC49X-LABEL: f32_fcmp_oeq:
; TC49X: cmp.f d{{[0-9]+}}, d4, d5
; TC49X: and d{{[0-9]+}}, d{{[0-9]+}}, 2
; TC49X: ne d2, d{{[0-9]+}}, d{{[0-9]+}}
; TC49X: ret
; TC37X-LABEL: f32_fcmp_oeq:
; TC37X: cmp.f d{{[0-9]+}}, d4, d5
; TC37X: and d{{[0-9]+}}, d{{[0-9]+}}, 2
; TC37X: ne d2, d{{[0-9]+}}, d{{[0-9]+}}
; TC37X: ret

define i32 @f32_fcmp_olt(float %a, float %b) {
  %c = fcmp olt float %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; TC49X-LABEL: f32_fcmp_olt:
; TC49X: cmp.f d{{[0-9]+}}, d4, d5
; TC49X: and d{{[0-9]+}}, d{{[0-9]+}}, 1
; TC49X: ne d2, d{{[0-9]+}}, d{{[0-9]+}}
; TC49X: ret

define i32 @f32_fcmp_oge(float %a, float %b) {
  %c = fcmp oge float %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; TC49X-LABEL: f32_fcmp_oge:
; TC49X: cmp.f d{{[0-9]+}}, d4, d5
; TC49X: and d{{[0-9]+}}, d{{[0-9]+}}, 6
; TC49X: ne d2, d{{[0-9]+}}, d{{[0-9]+}}
; TC49X: ret

define i32 @f32_fcmp_ord(float %a, float %b) {
  %c = fcmp ord float %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; TC49X-LABEL: f32_fcmp_ord:
; TC49X: cmp.f d{{[0-9]+}}, d4, d5
; TC49X: and d{{[0-9]+}}, d{{[0-9]+}}, 7
; TC49X: ne d2, d{{[0-9]+}}, d{{[0-9]+}}
; TC49X: ret

define i32 @f32_fcmp_uno(float %a, float %b) {
  %c = fcmp uno float %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; TC49X-LABEL: f32_fcmp_uno:
; TC49X: cmp.f d{{[0-9]+}}, d4, d5
; TC49X: and d{{[0-9]+}}, d{{[0-9]+}}, 8
; TC49X: ne d2, d{{[0-9]+}}, d{{[0-9]+}}
; TC49X: ret

define i32 @f32_fcmp_ueq(float %a, float %b) {
  %c = fcmp ueq float %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; TC49X-LABEL: f32_fcmp_ueq:
; TC49X: cmp.f d{{[0-9]+}}, d4, d5
; TC49X: and d{{[0-9]+}}, d{{[0-9]+}}, 10
; TC49X: ne d2, d{{[0-9]+}}, d{{[0-9]+}}
; TC49X: ret

define i32 @f32_fcmp_une(float %a, float %b) {
  %c = fcmp une float %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; TC49X-LABEL: f32_fcmp_une:
; TC49X: cmp.f d{{[0-9]+}}, d4, d5
; TC49X: and d{{[0-9]+}}, d{{[0-9]+}}, 13
; TC49X: ne d2, d{{[0-9]+}}, d{{[0-9]+}}
; TC49X: ret

define i32 @f32_fcmp_false(float %a, float %b) {
  %c = fcmp false float %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; TC49X-LABEL: f32_fcmp_false:
; TC49X-NOT: cmp.f
; TC49X: mov d2, 0
; TC49X: ret

define i32 @f32_fcmp_true(float %a, float %b) {
  %c = fcmp true float %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; TC49X-LABEL: f32_fcmp_true:
; TC49X-NOT: cmp.f
; TC49X: mov d2, 1
; TC49X: ret

define i32 @f32_br_cc_olt(float %a, float %b, i32 %x, i32 %y) {
  %c = fcmp olt float %a, %b
  br i1 %c, label %then, label %else
then:
  %r1 = add i32 %x, 1
  ret i32 %r1
else:
  %r2 = sub i32 %y, 1
  ret i32 %r2
}

; TC49X-LABEL: f32_br_cc_olt:
; TC49X: cmp.f d{{[0-9]+}}, d4, d5
; TC49X: and d{{[0-9]+}}, d{{[0-9]+}}, 14
; TC49X: ne d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; TC49X: jnz d{{[0-9]+}}, .LBB
; TC49X: ret

define i32 @f32_br_cc_ugt(float %a, float %b, i32 %x, i32 %y) {
  %c = fcmp ugt float %a, %b
  br i1 %c, label %then, label %else
then:
  %r1 = add i32 %x, 2
  ret i32 %r1
else:
  %r2 = sub i32 %y, 2
  ret i32 %r2
}

; TC49X-LABEL: f32_br_cc_ugt:
; TC49X: cmp.f d{{[0-9]+}}, d4, d5
; TC49X: and d{{[0-9]+}}, d{{[0-9]+}}, 3
; TC49X: ne d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; TC49X: jnz d{{[0-9]+}}, .LBB
; TC49X: ret

; --- f64 SETCC: ordered, unordered, constant, and branch ---

define i32 @f64_fcmp_oeq(double %a, double %b) {
  %c = fcmp oeq double %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; TC49X-LABEL: f64_fcmp_oeq:
; TC49X: cmp.df d{{[0-9]+}}, e4, e6
; TC49X: and d{{[0-9]+}}, d{{[0-9]+}}, 2
; TC49X: ne d2, d{{[0-9]+}}, d{{[0-9]+}}
; TC49X: ret
; TC37X-LABEL: f64_fcmp_oeq:
; TC37X-NOT: cmp.df
; TC37X: call __eqdf2
; TC37X: ret

define i32 @f64_fcmp_olt(double %a, double %b) {
  %c = fcmp olt double %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; TC49X-LABEL: f64_fcmp_olt:
; TC49X: cmp.df d{{[0-9]+}}, e4, e6
; TC49X: and d{{[0-9]+}}, d{{[0-9]+}}, 1
; TC49X: ne d2, d{{[0-9]+}}, d{{[0-9]+}}
; TC49X: ret

define i32 @f64_fcmp_oge(double %a, double %b) {
  %c = fcmp oge double %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; TC49X-LABEL: f64_fcmp_oge:
; TC49X: cmp.df d{{[0-9]+}}, e4, e6
; TC49X: and d{{[0-9]+}}, d{{[0-9]+}}, 6
; TC49X: ne d2, d{{[0-9]+}}, d{{[0-9]+}}
; TC49X: ret

define i32 @f64_fcmp_ord(double %a, double %b) {
  %c = fcmp ord double %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; TC49X-LABEL: f64_fcmp_ord:
; TC49X: cmp.df d{{[0-9]+}}, e4, e6
; TC49X: and d{{[0-9]+}}, d{{[0-9]+}}, 7
; TC49X: ne d2, d{{[0-9]+}}, d{{[0-9]+}}
; TC49X: ret

define i32 @f64_fcmp_uno(double %a, double %b) {
  %c = fcmp uno double %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; TC49X-LABEL: f64_fcmp_uno:
; TC49X: cmp.df d{{[0-9]+}}, e4, e6
; TC49X: and d{{[0-9]+}}, d{{[0-9]+}}, 8
; TC49X: ne d2, d{{[0-9]+}}, d{{[0-9]+}}
; TC49X: ret

define i32 @f64_fcmp_ueq(double %a, double %b) {
  %c = fcmp ueq double %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; TC49X-LABEL: f64_fcmp_ueq:
; TC49X: cmp.df d{{[0-9]+}}, e4, e6
; TC49X: and d{{[0-9]+}}, d{{[0-9]+}}, 10
; TC49X: ne d2, d{{[0-9]+}}, d{{[0-9]+}}
; TC49X: ret

define i32 @f64_fcmp_une(double %a, double %b) {
  %c = fcmp une double %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; TC49X-LABEL: f64_fcmp_une:
; TC49X: cmp.df d{{[0-9]+}}, e4, e6
; TC49X: and d{{[0-9]+}}, d{{[0-9]+}}, 13
; TC49X: ne d2, d{{[0-9]+}}, d{{[0-9]+}}
; TC49X: ret

define i32 @f64_fcmp_false(double %a, double %b) {
  %c = fcmp false double %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; TC49X-LABEL: f64_fcmp_false:
; TC49X-NOT: cmp.df
; TC49X: mov d2, 0
; TC49X: ret

define i32 @f64_fcmp_true(double %a, double %b) {
  %c = fcmp true double %a, %b
  %r = zext i1 %c to i32
  ret i32 %r
}

; TC49X-LABEL: f64_fcmp_true:
; TC49X-NOT: cmp.df
; TC49X: mov d2, 1
; TC49X: ret

define i32 @f64_br_cc_olt(double %a, double %b, i32 %x, i32 %y) {
  %c = fcmp olt double %a, %b
  br i1 %c, label %then, label %else
then:
  %r1 = add i32 %x, 1
  ret i32 %r1
else:
  %r2 = sub i32 %y, 1
  ret i32 %r2
}

; TC49X-LABEL: f64_br_cc_olt:
; TC49X: cmp.df d{{[0-9]+}}, e4, e6
; TC49X: and d{{[0-9]+}}, d{{[0-9]+}}, 14
; TC49X: ne d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; TC49X: jnz d{{[0-9]+}}, .LBB
; TC49X: ret

define i32 @f64_br_cc_ugt(double %a, double %b, i32 %x, i32 %y) {
  %c = fcmp ugt double %a, %b
  br i1 %c, label %then, label %else
then:
  %r1 = add i32 %x, 2
  ret i32 %r1
else:
  %r2 = sub i32 %y, 2
  ret i32 %r2
}

; TC49X-LABEL: f64_br_cc_ugt:
; TC49X: cmp.df d{{[0-9]+}}, e4, e6
; TC49X: and d{{[0-9]+}}, d{{[0-9]+}}, 3
; TC49X: ne d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; TC49X: jnz d{{[0-9]+}}, .LBB
; TC49X: ret

; --- Expanded float operations (shared FPExpandOps list) ---

define float @f32_expand_frem(float %a, float %b) {
  %r = frem float %a, %b
  ret float %r
}

; TC49X-LABEL: f32_expand_frem:
; TC49X: call frexpf
; TC49X: call ldexpf
; TC49X: call rintf
; TC49X: ret

define double @f64_expand_frem(double %a, double %b) {
  %r = frem double %a, %b
  ret double %r
}

; TC49X-LABEL: f64_expand_frem:
; TC49X: call frexp
; TC49X: call ldexp
; TC49X: call rint
; TC49X: ret

define float @f32_expand_sqrt(float %a) {
  %r = call float @llvm.sqrt.f32(float %a)
  ret float %r
}

; TC49X-LABEL: f32_expand_sqrt:
; TC49X: call sqrtf
; TC49X: ret
; TC37X-LABEL: f32_expand_sqrt:
; TC37X: call sqrtf
; TC37X: ret

define double @f64_expand_sqrt(double %a) {
  %r = call double @llvm.sqrt.f64(double %a)
  ret double %r
}

; TC49X-LABEL: f64_expand_sqrt:
; TC49X: call sqrt
; TC49X: ret

define float @f32_expand_floor(float %a) {
  %r = call float @llvm.floor.f32(float %a)
  ret float %r
}

; TC49X-LABEL: f32_expand_floor:
; TC49X: call floorf
; TC49X: ret
; TC37X-LABEL: f32_expand_floor:
; TC37X: call floorf
; TC37X: ret

define double @f64_expand_floor(double %a) {
  %r = call double @llvm.floor.f64(double %a)
  ret double %r
}

; TC49X-LABEL: f64_expand_floor:
; TC49X: call floor
; TC49X: ret
