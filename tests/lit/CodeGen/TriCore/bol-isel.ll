; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -filetype=asm %s -o - | %FileCheck %s
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -show-mc-encoding -filetype=asm %s -o - | %FileCheck %s --check-prefix=ENC

; Verify signed 16-bit constant offsets in [-32768, -513] and [512, 32767]
; select TriCore 32-bit BOL loads/stores directly without an extra `addi`.

; --- i8 loads and stores ---

define signext i8 @load_i8_sext_pos(ptr %p) {
; CHECK-LABEL: load_i8_sext_pos:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: ld.b d2, [a4]1000
; CHECK: ret
entry:
  %gep = getelementptr inbounds i8, ptr %p, i32 1000
  %v = load i8, ptr %gep, align 1
  ret i8 %v
}

define zeroext i8 @load_i8_zext_neg(ptr %p) {
; CHECK-LABEL: load_i8_zext_neg:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: ld.bu d2, [a4]-1000
; CHECK: ret
entry:
  %gep = getelementptr i8, ptr %p, i32 -1000
  %v = load i8, ptr %gep, align 1
  ret i8 %v
}

define void @store_i8_pos(ptr %p, i8 %v) {
; CHECK-LABEL: store_i8_pos:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: st.b [a4]2000, d{{[0-9]+}}
; CHECK: ret
entry:
  %gep = getelementptr inbounds i8, ptr %p, i32 2000
  store i8 %v, ptr %gep, align 1
  ret void
}

; --- i16 loads and stores ---

define signext i16 @load_i16_sext_pos(ptr %p) {
; CHECK-LABEL: load_i16_sext_pos:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: ld.h d2, [a4]1024
; CHECK: ret
entry:
  %gep = getelementptr inbounds i8, ptr %p, i32 1024
  %v = load i16, ptr %gep, align 2
  ret i16 %v
}

define zeroext i16 @load_i16_zext_neg(ptr %p) {
; CHECK-LABEL: load_i16_zext_neg:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: ld.hu d2, [a4]-1024
; CHECK: ret
entry:
  %gep = getelementptr i8, ptr %p, i32 -1024
  %v = load i16, ptr %gep, align 2
  ret i16 %v
}

define void @store_i16_neg(ptr %p, i16 %v) {
; CHECK-LABEL: store_i16_neg:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: st.h [a4]-2048, d{{[0-9]+}}
; CHECK: ret
entry:
  %gep = getelementptr i8, ptr %p, i32 -2048
  store i16 %v, ptr %gep, align 2
  ret void
}

; --- i32 loads and stores ---

define i32 @load_i32_pos(ptr %p) {
; CHECK-LABEL: load_i32_pos:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: ld.w d2, [a4]4096
; CHECK: ret
entry:
  %gep = getelementptr inbounds i8, ptr %p, i32 4096
  %v = load i32, ptr %gep, align 4
  ret i32 %v
}

define void @store_i32_neg(ptr %p, i32 %v) {
; CHECK-LABEL: store_i32_neg:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: st.w [a4]-4096, d{{[0-9]+}}
; CHECK: ret
entry:
  %gep = getelementptr i8, ptr %p, i32 -4096
  store i32 %v, ptr %gep, align 4
  ret void
}

; --- f32 loads and stores ---

define float @load_f32_pos(ptr %p) {
; CHECK-LABEL: load_f32_pos:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: ld.w d2, [a4]1200
; CHECK: ret
entry:
  %gep = getelementptr inbounds i8, ptr %p, i32 1200
  %v = load float, ptr %gep, align 4
  ret float %v
}

define void @store_f32_neg(ptr %p, float %v) {
; CHECK-LABEL: store_f32_neg:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: st.w [a4]-1200, d{{[0-9]+}}
; CHECK: ret
entry:
  %gep = getelementptr i8, ptr %p, i32 -1200
  store float %v, ptr %gep, align 4
  ret void
}

; --- Atomic loads and stores ---

define zeroext i8 @atomic_load_i8_pos(ptr %p) {
; CHECK-LABEL: atomic_load_i8_pos:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: ld.bu d2, [a4]600
; CHECK: ret
entry:
  %gep = getelementptr inbounds i8, ptr %p, i32 600
  %v = load atomic i8, ptr %gep monotonic, align 1
  ret i8 %v
}

define void @atomic_store_i8_neg(ptr %p, i8 %v) {
; CHECK-LABEL: atomic_store_i8_neg:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: st.b [a4]-600, d{{[0-9]+}}
; CHECK: ret
entry:
  %gep = getelementptr i8, ptr %p, i32 -600
  store atomic i8 %v, ptr %gep monotonic, align 1
  ret void
}

define zeroext i16 @atomic_load_i16_pos(ptr %p) {
; CHECK-LABEL: atomic_load_i16_pos:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: ld.hu d2, [a4]700
; CHECK: ret
entry:
  %gep = getelementptr inbounds i8, ptr %p, i32 700
  %v = load atomic i16, ptr %gep monotonic, align 2
  ret i16 %v
}

define void @atomic_store_i16_neg(ptr %p, i16 %v) {
; CHECK-LABEL: atomic_store_i16_neg:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: st.h [a4]-700, d{{[0-9]+}}
; CHECK: ret
entry:
  %gep = getelementptr i8, ptr %p, i32 -700
  store atomic i16 %v, ptr %gep monotonic, align 2
  ret void
}

define i32 @atomic_load_i32_pos(ptr %p) {
; CHECK-LABEL: atomic_load_i32_pos:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: ld.w d2, [a4]800
; CHECK: ret
entry:
  %gep = getelementptr inbounds i8, ptr %p, i32 800
  %v = load atomic i32, ptr %gep monotonic, align 4
  ret i32 %v
}

define void @atomic_store_i32_neg(ptr %p, i32 %v) {
; CHECK-LABEL: atomic_store_i32_neg:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: st.w [a4]-800, d{{[0-9]+}}
; CHECK: ret
entry:
  %gep = getelementptr i8, ptr %p, i32 -800
  store atomic i32 %v, ptr %gep monotonic, align 4
  ret void
}

; --- Boundary checks ---

define i32 @boundary_neg512(ptr %p) {
; CHECK-LABEL: boundary_neg512:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: ld.w d2, [a4]-512
; CHECK: ret
; ENC-LABEL: boundary_neg512:
; ENC: ld.w d2, [a4]-512 {{.*}}# encoding: [0x09,
entry:
  %gep = getelementptr i8, ptr %p, i32 -512
  %v = load i32, ptr %gep, align 4
  ret i32 %v
}

define zeroext i8 @boundary_pos511(ptr %p) {
; CHECK-LABEL: boundary_pos511:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: ld.bu d2, [a4]511
; CHECK: ret
; ENC-LABEL: boundary_pos511:
; ENC: ld.bu d2, [a4]511 {{.*}}# encoding: [0x09,
entry:
  %gep = getelementptr inbounds i8, ptr %p, i32 511
  %v = load i8, ptr %gep, align 1
  ret i8 %v
}

define zeroext i8 @boundary_neg513(ptr %p) {
; CHECK-LABEL: boundary_neg513:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: ld.bu d2, [a4]-513
; CHECK: ret
; ENC-LABEL: boundary_neg513:
; ENC: ld.bu d2, [a4]-513 {{.*}}# encoding: [0x39,
entry:
  %gep = getelementptr i8, ptr %p, i32 -513
  %v = load i8, ptr %gep, align 1
  ret i8 %v
}

define i32 @boundary_pos512(ptr %p) {
; CHECK-LABEL: boundary_pos512:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: ld.w d2, [a4]512
; CHECK: ret
; ENC-LABEL: boundary_pos512:
; ENC: ld.w d2, [a4]512 {{.*}}# encoding: [0x19,
entry:
  %gep = getelementptr inbounds i8, ptr %p, i32 512
  %v = load i32, ptr %gep, align 4
  ret i32 %v
}

define i32 @boundary_neg32768(ptr %p) {
; CHECK-LABEL: boundary_neg32768:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: ld.w d2, [a4]-32768
; CHECK: ret
; ENC-LABEL: boundary_neg32768:
; ENC: ld.w d2, [a4]-32768 {{.*}}# encoding: [0x19,
entry:
  %gep = getelementptr i8, ptr %p, i32 -32768
  %v = load i32, ptr %gep, align 4
  ret i32 %v
}

define zeroext i8 @boundary_pos32767(ptr %p) {
; CHECK-LABEL: boundary_pos32767:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK-NOT: addi
; CHECK: ld.bu d2, [a4]32767
; CHECK: ret
; ENC-LABEL: boundary_pos32767:
; ENC: ld.bu d2, [a4]32767 {{.*}}# encoding: [0x39,
entry:
  %gep = getelementptr inbounds i8, ptr %p, i32 32767
  %v = load i8, ptr %gep, align 1
  ret i8 %v
}

define zeroext i8 @boundary_neg32769(ptr %p) {
; CHECK-LABEL: boundary_neg32769:
; CHECK: movh
; CHECK: ld.bu d2, [a{{[0-9]+}}]
; CHECK: ret
entry:
  %gep = getelementptr i8, ptr %p, i32 -32769
  %v = load i8, ptr %gep, align 1
  ret i8 %v
}

define i32 @boundary_pos32768(ptr %p) {
; CHECK-LABEL: boundary_pos32768:
; CHECK: movh
; CHECK: ld.w d2, [a{{[0-9]+}}]
; CHECK: ret
entry:
  %gep = getelementptr inbounds i8, ptr %p, i32 32768
  %v = load i32, ptr %gep, align 4
  ret i32 %v
}

; --- Frame-index 16-bit offset (rewritten in place without lea a3) ---

declare void @use_ptr(ptr)

define i32 @frame_index_bol_word(i32 %v) {
; CHECK-LABEL: frame_index_bol_word:
; CHECK-NOT: lea a3
; CHECK-NOT: addi
; CHECK: st.w [a10]{{[0-9]+}}, d{{[0-9]+}}
; CHECK: ld.w d2, [a10]{{[0-9]+}}
; CHECK: ret
; ENC-LABEL: frame_index_bol_word:
; ENC: st.w [a10]{{[0-9]+}}, d{{[0-9]+}} {{.*}}# encoding: [0x59,
; ENC: ld.w d2, [a10]{{[0-9]+}} {{.*}}# encoding: [0x19,
entry:
  %buf = alloca [2048 x i8], align 4
  call void @use_ptr(ptr %buf)
  %slot = getelementptr inbounds i8, ptr %buf, i32 1024
  store volatile i32 %v, ptr %slot, align 4
  %r = load volatile i32, ptr %slot, align 4
  ret i32 %r
}

; Frame-index offset that grows past isInt<16> after stack layout must still
; materialize via the LEA32_bol loop into a3.
define i32 @frame_index_overflow_simm16(i32 %v) {
; CHECK-LABEL: frame_index_overflow_simm16:
; CHECK: lea a3, [a10]32764
; CHECK: lea a3, [a3]1028
; CHECK: st.w [a3], d{{[0-9]+}}
; CHECK: lea a3, [a10]32764
; CHECK: lea a3, [a3]1028
; CHECK: ld.w d2, [a3]
; CHECK: ret
entry:
  %buf = alloca [2048 x i8], align 4
  %pad = alloca [32768 x i8], align 4
  call void @use_ptr(ptr %pad)
  call void @use_ptr(ptr %buf)
  %slot = getelementptr inbounds i8, ptr %buf, i32 1024
  store volatile i32 %v, ptr %slot, align 4
  %r = load volatile i32, ptr %slot, align 4
  ret i32 %r
}

; --- f64 has no BOL variant and must stay legal without crashing ---

define double @load_f64_wide_offset(ptr %p) {
; CHECK-LABEL: load_f64_wide_offset:
; CHECK: addsc.a
; CHECK: ld.d e2, [a{{[0-9]+}}]0
; CHECK: ret
entry:
  %gep = getelementptr inbounds i8, ptr %p, i32 1024
  %v = load double, ptr %gep, align 8
  ret double %v
}
