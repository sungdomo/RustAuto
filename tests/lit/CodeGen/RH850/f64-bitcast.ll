; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -verify-machineinstrs < %s | %FileCheck %s --check-prefix=FPU
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g3m -O2 -verify-machineinstrs < %s | %FileCheck %s --check-prefix=FPU
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -mattr=-fpu -O2 -verify-machineinstrs < %s | %FileCheck %s --check-prefix=SOFT

; Direct f64 -> i64 bitcast must lower through GPR64 subregisters without
; allocating a stack frame or emitting stack stores/loads.
define i64 @f64_to_i64(double %x) {
; FPU-LABEL: f64_to_i64:
; FPU-NOT: prepare
; FPU-NOT: add -{{[0-9]+}}, r3
; FPU-NOT: addi -{{[0-9]+}}, r3
; FPU-NOT: st.w
; FPU-NOT: st.dw
; FPU-NOT: ld.w
; FPU-NOT: ld.dw
; FPU: jmp [r31]
; SOFT-LABEL: f64_to_i64:
; SOFT: jmp [r31]
  %bits = bitcast double %x to i64
  ret i64 %bits
}

; Direct i64 -> f64 bitcast must assemble a GPR64 pair without stack spills.
define double @i64_to_f64(i64 %x) {
; FPU-LABEL: i64_to_f64:
; FPU-NOT: prepare
; FPU-NOT: add -{{[0-9]+}}, r3
; FPU-NOT: addi -{{[0-9]+}}, r3
; FPU-NOT: st.w
; FPU-NOT: st.dw
; FPU-NOT: ld.w
; FPU-NOT: ld.dw
; FPU: jmp [r31]
; SOFT-LABEL: i64_to_f64:
; SOFT: jmp [r31]
  %val = bitcast i64 %x to double
  ret double %val
}

; Little-endian word ordering: low 32 bits come from the even subregister (r6).
define i32 @f64_lo_word(double %x) {
; FPU-LABEL: f64_lo_word:
; FPU-NOT: prepare
; FPU-NOT: st.w
; FPU-NOT: st.dw
; FPU-NOT: ld.w
; FPU-NOT: ld.dw
; FPU: mov r6, r10
; FPU: jmp [r31]
; SOFT-LABEL: f64_lo_word:
; SOFT: jmp [r31]
  %bits = bitcast double %x to i64
  %lo = trunc i64 %bits to i32
  ret i32 %lo
}

; Little-endian word ordering: high 32 bits come from the odd subregister (r7).
define i32 @f64_hi_word(double %x) {
; FPU-LABEL: f64_hi_word:
; FPU-NOT: prepare
; FPU-NOT: st.w
; FPU-NOT: st.dw
; FPU-NOT: ld.w
; FPU-NOT: ld.dw
; FPU: mov r7, r10
; FPU: jmp [r31]
; SOFT-LABEL: f64_hi_word:
; SOFT: jmp [r31]
  %bits = bitcast double %x to i64
  %shr = lshr i64 %bits, 32
  %hi = trunc i64 %shr to i32
  ret i32 %hi
}

; Reassembling from 32-bit low/high halves preserves even=lo, odd=hi ordering.
define double @f64_from_parts(i32 %lo, i32 %hi) {
; FPU-LABEL: f64_from_parts:
; FPU-NOT: prepare
; FPU-NOT: st.w
; FPU-NOT: st.dw
; FPU-NOT: ld.w
; FPU-NOT: ld.dw
; FPU: jmp [r31]
; SOFT-LABEL: f64_from_parts:
; SOFT: jmp [r31]
  %z_lo = zext i32 %lo to i64
  %z_hi = zext i32 %hi to i64
  %sh_hi = shl nuw i64 %z_hi, 32
  %bits = or i64 %sh_hi, %z_lo
  %val = bitcast i64 %bits to double
  ret double %val
}

; Sign-bit manipulation (as in math.c copysign) must stay register-only.
define double @f64_copysign_bits(double %x, double %y) {
; FPU-LABEL: f64_copysign_bits:
; FPU-NOT: prepare
; FPU-NOT: st.w
; FPU-NOT: st.dw
; FPU-NOT: ld.w
; FPU-NOT: ld.dw
; FPU: jmp [r31]
; SOFT-LABEL: f64_copysign_bits:
; SOFT: jmp [r31]
  %xb = bitcast double %x to i64
  %yb = bitcast double %y to i64
  %mag = and i64 %xb, 9223372036854775807
  %sgn = and i64 %yb, -9223372036854775808
  %res = or i64 %mag, %sgn
  %out = bitcast i64 %res to double
  ret double %out
}

; Live FPU arithmetic result bitcast to i64 must stay register-only.
define i64 @f64_fpu_add_then_bits(double %x, double %y) {
; FPU-LABEL: f64_fpu_add_then_bits:
; FPU-NOT: prepare
; FPU-NOT: st.w
; FPU-NOT: st.dw
; FPU-NOT: ld.w
; FPU-NOT: ld.dw
; FPU: addf.d r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; FPU-NOT: st.w
; FPU-NOT: st.dw
; FPU-NOT: ld.w
; FPU-NOT: ld.dw
; FPU: jmp [r31]
; SOFT-LABEL: f64_fpu_add_then_bits:
; SOFT: __adddf3
; SOFT: dispose 0, {lp}, [lp]
  %sum = fadd double %x, %y
  %bits = bitcast double %sum to i64
  ret i64 %bits
}

; Bitcast i64 values feeding FPU arithmetic must stay register-only.
define double @f64_bits_then_fpu_add(i64 %a, i64 %b) {
; FPU-LABEL: f64_bits_then_fpu_add:
; FPU-NOT: prepare
; FPU-NOT: st.w
; FPU-NOT: st.dw
; FPU-NOT: ld.w
; FPU-NOT: ld.dw
; FPU: addf.d r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; FPU: jmp [r31]
; SOFT-LABEL: f64_bits_then_fpu_add:
; SOFT: __adddf3
; SOFT: dispose 0, {lp}, [lp]
  %fa = bitcast i64 %a to double
  %fb = bitcast i64 %b to double
  %sum = fadd double %fa, %fb
  ret double %sum
}
