; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=asm %s -o - | %FileCheck %s --check-prefix=ASM
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -filetype=obj %s -o %t.o
; RUN: %llvm-objdump -r %t.o | %FileCheck %s --check-prefix=RELOC

@sda_b   = global i8 1, section ".sdata", align 1
@sda_bu  = global i8 2, section ".sdata", align 1
@sda_h   = global i16 3, section ".sdata", align 2
@sda_hu  = global i16 4, section ".sdata", align 2
@sda_w   = global i32 5, section ".sdata", align 4
@sda_f32 = global float 1.5, section ".sdata", align 4
@sda_f64 = global double 2.5, section ".sdata", align 8
@sda_arr = global [4 x i8] [i8 1, i8 2, i8 3, i8 4], section ".sdata", align 4
@sda_unaligned = global [4 x i8] [i8 5, i8 6, i8 7, i8 8], section ".sdata", align 1
@sda_at8  = global i8 0, section ".sbss", align 1
@sda_at16 = global i16 0, section ".sbss", align 2
@sda_at32 = global i32 0, section ".sbss", align 4

; ASM-LABEL: test_load_i8:
; ASM-NOT: addi sda_b, gp
; ASM: ld.b sda_b[gp], r10
define i32 @test_load_i8() {
  %v = load i8, ptr @sda_b, align 1
  %e = sext i8 %v to i32
  ret i32 %e
}

; ASM-LABEL: test_load_u8:
; ASM-NOT: addi sda_bu, gp
; ASM: ld.bu sda_bu[gp], r10
define i32 @test_load_u8() {
  %v = load i8, ptr @sda_bu, align 1
  %e = zext i8 %v to i32
  ret i32 %e
}

; ASM-LABEL: test_store_i8:
; ASM-NOT: addi sda_b, gp
; ASM: st.b r6, sda_b[gp]
define void @test_store_i8(i32 %x) {
  %t = trunc i32 %x to i8
  store i8 %t, ptr @sda_b, align 1
  ret void
}

; ASM-LABEL: test_load_i16:
; ASM-NOT: addi sda_h, gp
; ASM: ld.h sda_h[gp], r10
define i32 @test_load_i16() {
  %v = load i16, ptr @sda_h, align 2
  %e = sext i16 %v to i32
  ret i32 %e
}

; ASM-LABEL: test_load_u16:
; ASM-NOT: addi sda_hu, gp
; ASM: ld.hu sda_hu[gp], r10
define i32 @test_load_u16() {
  %v = load i16, ptr @sda_hu, align 2
  %e = zext i16 %v to i32
  ret i32 %e
}

; ASM-LABEL: test_store_i16:
; ASM-NOT: addi sda_h, gp
; ASM: st.h r6, sda_h[gp]
define void @test_store_i16(i32 %x) {
  %t = trunc i32 %x to i16
  store i16 %t, ptr @sda_h, align 2
  ret void
}

; ASM-LABEL: test_load_i32:
; ASM-NOT: addi sda_w, gp
; ASM: ld.w sda_w[gp], r10
define i32 @test_load_i32() {
  %v = load i32, ptr @sda_w, align 4
  ret i32 %v
}

; ASM-LABEL: test_store_i32:
; ASM-NOT: addi sda_w, gp
; ASM: st.w r6, sda_w[gp]
define void @test_store_i32(i32 %x) {
  store i32 %x, ptr @sda_w, align 4
  ret void
}

; ASM-LABEL: test_load_f32:
; ASM-NOT: addi sda_f32, gp
; ASM: ld.w sda_f32[gp], r10
define float @test_load_f32() {
  %v = load float, ptr @sda_f32, align 4
  ret float %v
}

; ASM-LABEL: test_store_f32:
; ASM-NOT: addi sda_f32, gp
; ASM: st.w r6, sda_f32[gp]
define void @test_store_f32(float %x) {
  store float %x, ptr @sda_f32, align 4
  ret void
}

; ASM-LABEL: test_atomic_loads:
; ASM-NOT: addi {{sda_at8|sda_at16|sda_at32}}, gp
; ASM-DAG: ld.bu sda_at8[gp], r{{[0-9]+}}
; ASM-DAG: ld.hu sda_at16[gp], r{{[0-9]+}}
; ASM-DAG: ld.w sda_at32[gp], r{{[0-9]+}}
define i32 @test_atomic_loads() {
  %a = load atomic i8, ptr @sda_at8 monotonic, align 1
  %b = load atomic i16, ptr @sda_at16 monotonic, align 2
  %c = load atomic i32, ptr @sda_at32 monotonic, align 4
  %az = zext i8 %a to i32
  %bz = zext i16 %b to i32
  %s0 = add i32 %az, %bz
  %s1 = add i32 %s0, %c
  ret i32 %s1
}

; ASM-LABEL: test_atomic_stores:
; ASM-NOT: addi {{sda_at8|sda_at16|sda_at32}}, gp
; ASM-DAG: st.b r{{[0-9]+}}, sda_at8[gp]
; ASM-DAG: st.h r{{[0-9]+}}, sda_at16[gp]
; ASM-DAG: st.w r{{[0-9]+}}, sda_at32[gp]
define void @test_atomic_stores(i32 %x) {
  %x8 = trunc i32 %x to i8
  %x16 = trunc i32 %x to i16
  store atomic i8 %x8, ptr @sda_at8 monotonic, align 1
  store atomic i16 %x16, ptr @sda_at16 monotonic, align 2
  store atomic i32 %x, ptr @sda_at32 monotonic, align 4
  ret void
}

; ASM-LABEL: test_even_and_odd_offsets:
; ASM-NOT: addi sda_arr, gp
; ASM-DAG: ld.bu sda_arr+1[gp], r{{[0-9]+}}
; ASM-DAG: ld.h sda_arr+2[gp], r{{[0-9]+}}
define i32 @test_even_and_odd_offsets() {
  %p1 = getelementptr inbounds i8, ptr @sda_arr, i32 1
  %b = load i8, ptr %p1, align 1
  %bz = zext i8 %b to i32
  %p2 = getelementptr inbounds i8, ptr @sda_arr, i32 2
  %h = load i16, ptr %p2, align 2
  %hs = sext i16 %h to i32
  %sum = add i32 %bz, %hs
  ret i32 %sum
}

; Fallback: odd offset into DispBit16 instruction must not fold
; ASM-LABEL: test_odd_halfword_fallback:
; ASM: addi sda_arr, gp, r{{[0-9]+}}
; ASM: {{ld\.h 0\[r[0-9]+\]|sld\.h 0\[ep\]}}, r10
define i32 @test_odd_halfword_fallback() {
  %p = getelementptr inbounds i8, ptr @sda_arr, i32 1
  %h = load i16, ptr %p, align 2
  %hs = sext i16 %h to i32
  ret i32 %hs
}

; Fallback: 1-byte aligned symbol must not fold into DispBit16 instruction
; ASM-LABEL: test_unaligned_symbol_fallback:
; ASM: addi sda_unaligned, gp, r{{[0-9]+}}
; ASM: {{ld\.w 0\[r[0-9]+\]|sld\.w 0\[ep\]}}, r10
define i32 @test_unaligned_symbol_fallback() {
  %w = load i32, ptr @sda_unaligned, align 4
  ret i32 %w
}

; Fallback: address-of materialization keeps ADDI32_sda
; ASM-LABEL: test_addr_of_fallback:
; ASM: addi sda_w, gp, r10
define ptr @test_addr_of_fallback() {
  ret ptr @sda_w
}

; Fallback: f64 LD48_dw keeps ADDI32_sda
; ASM-LABEL: test_f64_fallback:
; ASM: addi sda_f64, gp, r{{[0-9]+}}
; ASM: ld.dw 0[r{{[0-9]+}}], r10
define double @test_f64_fallback() {
  %v = load double, ptr @sda_f64, align 8
  ret double %v
}

; RELOC-DAG: R_V850_SDA_16_16_OFFSET sda_b
; RELOC-DAG: R_V850_SDA_16_16_SPLIT_OFFSET sda_bu
; RELOC-DAG: R_V850_SDA_15_16_OFFSET sda_h
; RELOC-DAG: R_V850_SDA_15_16_OFFSET sda_hu
; RELOC-DAG: R_V850_SDA_15_16_OFFSET sda_w
; RELOC-DAG: R_V850_SDA_15_16_OFFSET sda_f32
; RELOC-DAG: R_V850_SDA_16_16_SPLIT_OFFSET sda_at8
; RELOC-DAG: R_V850_SDA_15_16_OFFSET sda_at16
; RELOC-DAG: R_V850_SDA_15_16_OFFSET sda_at32
; RELOC-DAG: R_V850_SDA_16_16_OFFSET sda_unaligned
; RELOC-DAG: R_V850_SDA_16_16_OFFSET sda_f64
