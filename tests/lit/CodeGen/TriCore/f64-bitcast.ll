; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -verify-machineinstrs < %s | %FileCheck %s --check-prefix=TC49X
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 -verify-machineinstrs < %s | %FileCheck %s --check-prefix=TC37X

; Direct f64 -> i64 bitcast must lower through ExtRegs subregisters without
; allocating a stack frame or emitting stack stores/loads.
define i64 @f64_to_i64(double %x) {
; TC49X-LABEL: f64_to_i64:
; TC49X-NOT: sub.a a10
; TC49X-NOT: st.w
; TC49X-NOT: st.d
; TC49X-NOT: ld.w
; TC49X-NOT: ld.d
; TC49X: ret
; TC37X-LABEL: f64_to_i64:
; TC37X: ret
  %bits = bitcast double %x to i64
  ret i64 %bits
}

; Direct i64 -> f64 bitcast must assemble an ExtRegs pair without stack spills.
define double @i64_to_f64(i64 %x) {
; TC49X-LABEL: i64_to_f64:
; TC49X-NOT: sub.a a10
; TC49X-NOT: st.w
; TC49X-NOT: st.d
; TC49X-NOT: ld.w
; TC49X-NOT: ld.d
; TC49X: ret
; TC37X-LABEL: i64_to_f64:
; TC37X: ret
  %val = bitcast i64 %x to double
  ret double %val
}

; Little-endian word ordering: low 32 bits come from the even subregister (d4).
define i32 @f64_lo_word(double %x) {
; TC49X-LABEL: f64_lo_word:
; TC49X-NOT: sub.a a10
; TC49X-NOT: st.w
; TC49X-NOT: st.d
; TC49X-NOT: ld.w
; TC49X-NOT: ld.d
; TC49X: mov d2, d4
; TC49X: ret
; TC37X-LABEL: f64_lo_word:
; TC37X: ret
  %bits = bitcast double %x to i64
  %lo = trunc i64 %bits to i32
  ret i32 %lo
}

; Little-endian word ordering: high 32 bits come from the odd subregister (d5).
define i32 @f64_hi_word(double %x) {
; TC49X-LABEL: f64_hi_word:
; TC49X-NOT: sub.a a10
; TC49X-NOT: st.w
; TC49X-NOT: st.d
; TC49X-NOT: ld.w
; TC49X-NOT: ld.d
; TC49X: mov d2, d5
; TC49X: ret
; TC37X-LABEL: f64_hi_word:
; TC37X: ret
  %bits = bitcast double %x to i64
  %shr = lshr i64 %bits, 32
  %hi = trunc i64 %shr to i32
  ret i32 %hi
}

; Reassembling from 32-bit low/high halves preserves even=lo, odd=hi ordering.
define double @f64_from_parts(i32 %lo, i32 %hi) {
; TC49X-LABEL: f64_from_parts:
; TC49X-NOT: sub.a a10
; TC49X-NOT: st.w
; TC49X-NOT: st.d
; TC49X-NOT: ld.w
; TC49X-NOT: ld.d
; TC49X: ret
; TC37X-LABEL: f64_from_parts:
; TC37X: ret
  %z_lo = zext i32 %lo to i64
  %z_hi = zext i32 %hi to i64
  %sh_hi = shl nuw i64 %z_hi, 32
  %bits = or i64 %sh_hi, %z_lo
  %val = bitcast i64 %bits to double
  ret double %val
}

; Sign-bit manipulation (as in math.c copysign) must stay register-only.
define double @f64_copysign_bits(double %x, double %y) {
; TC49X-LABEL: f64_copysign_bits:
; TC49X-NOT: sub.a a10
; TC49X-NOT: st.w
; TC49X-NOT: st.d
; TC49X-NOT: ld.w
; TC49X-NOT: ld.d
; TC49X: ret
; TC37X-LABEL: f64_copysign_bits:
; TC37X: ret
  %xb = bitcast double %x to i64
  %yb = bitcast double %y to i64
  %mag = and i64 %xb, 9223372036854775807
  %sgn = and i64 %yb, -9223372036854775808
  %res = or i64 %mag, %sgn
  %out = bitcast i64 %res to double
  ret double %out
}

; Live DFPU arithmetic result bitcast to i64 must stay register-only.
define i64 @f64_dfpu_add_then_bits(double %x, double %y) {
; TC49X-LABEL: f64_dfpu_add_then_bits:
; TC49X-NOT: sub.a a10
; TC49X-NOT: st.w
; TC49X-NOT: st.d
; TC49X-NOT: ld.w
; TC49X-NOT: ld.d
; TC49X: add.df e{{[0-9]+}}, e{{[0-9]+}}, e{{[0-9]+}}
; TC49X-NOT: st.w
; TC49X-NOT: st.d
; TC49X-NOT: ld.w
; TC49X-NOT: ld.d
; TC49X: ret
; TC37X-LABEL: f64_dfpu_add_then_bits:
; TC37X: call __adddf3
; TC37X: ret
  %sum = fadd double %x, %y
  %bits = bitcast double %sum to i64
  ret i64 %bits
}

; Bitcast i64 values feeding DFPU arithmetic must stay register-only.
define double @f64_bits_then_dfpu_add(i64 %a, i64 %b) {
; TC49X-LABEL: f64_bits_then_dfpu_add:
; TC49X-NOT: sub.a a10
; TC49X-NOT: st.w
; TC49X-NOT: st.d
; TC49X-NOT: ld.w
; TC49X-NOT: ld.d
; TC49X: add.df e{{[0-9]+}}, e{{[0-9]+}}, e{{[0-9]+}}
; TC49X: ret
; TC37X-LABEL: f64_bits_then_dfpu_add:
; TC37X: call __adddf3
; TC37X: ret
  %fa = bitcast i64 %a to double
  %fb = bitcast i64 %b to double
  %sum = fadd double %fa, %fb
  ret double %sum
}
