; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -O2 -filetype=asm %s -o - | %FileCheck %s
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -O2 -filetype=obj %s -o %t.o
; RUN: %llvm-dwarfdump --verify %t.o

declare void @clobber_all()
declare void @use_ptr(ptr)

; ---------------------------------------------------------------------------
; 1. WR register spill/reload uses single stv.qw / ldv.qw with 16-byte realign
; ---------------------------------------------------------------------------
; CHECK-LABEL: wr_spill_across_call:
; CHECK: mov r3, r29
; CHECK: shr 4, r3
; CHECK: shl 4, r3
; CHECK: stv.qw wr{{[0-9]+}}, {{[0-9]+}}[r3]
; CHECK-NOT: stv.w
; CHECK: jarl
; CHECK: ldv.qw {{[0-9]+}}[r3], wr{{[0-9]+}}
; CHECK-NOT: ldv.w
; CHECK: mov r29, r3
define <4 x float> @wr_spill_across_call(<4 x float> %a, <4 x float> %b) {
  call void @clobber_all()
  %sum = fadd <4 x float> %a, %b
  ret <4 x float> %sum
}

; ---------------------------------------------------------------------------
; 2. SIMD ISR (CSR_RH850_ISR_SIMD and CSR_RH850_ISR_BANK_SIMD) CU1-guarded
;    quad-word saves/restores using 16-byte aligned base register (r3 / r28)
; ---------------------------------------------------------------------------
; CHECK-LABEL: isr_ei_simd:
; CHECK: st.w r29, {{[0-9]+}}[r3]
; CHECK: mov r3, r29
; CHECK: shr 4, r3
; CHECK: shl 4, r3
; CHECK: stsr 5, r1, 0
; CHECK: shr 17, r1
; CHECK: andi 1, r1, r1
; CHECK: be
; CHECK: stv.qw wr0, {{[0-9]+}}[r3]
; CHECK-NOT: stv.w
; CHECK-NOT: stv.qw wr{{[0-9]+}}, {{[0-9]+}}[r29]
; CHECK: jarl
; CHECK: stsr 5, r1, 0
; CHECK: shr 17, r1
; CHECK: andi 1, r1, r1
; CHECK: be
; CHECK: ldv.qw {{[0-9]+}}[r3], wr0
; CHECK-NOT: ldv.w
; CHECK-NOT: ldv.qw {{[0-9]+}}[r29], wr{{[0-9]+}}
; CHECK: mov r29, r3
; CHECK: ld.w {{[0-9]+}}[r3], r29
; CHECK: eiret
define void @isr_ei_simd() "interrupt"="ei" {
  call void @clobber_all()
  ret void
}

; CHECK-LABEL: isr_ei_bank_simd:
; CHECK: st.w r29, {{[0-9]+}}[r3]
; CHECK: mov r3, r29
; CHECK: shr 4, r3
; CHECK: shl 4, r3
; CHECK: stsr 5, r1, 0
; CHECK: be
; CHECK: stv.qw wr0, {{[0-9]+}}[r3]
; CHECK-NOT: stv.w
; CHECK-NOT: stv.qw wr{{[0-9]+}}, {{[0-9]+}}[r29]
; CHECK: jarl
; CHECK: stsr 5, r1, 0
; CHECK: be
; CHECK: ldv.qw {{[0-9]+}}[r3], wr0
; CHECK-NOT: ldv.w
; CHECK-NOT: ldv.qw {{[0-9]+}}[r29], wr{{[0-9]+}}
; CHECK: mov r29, r3
; CHECK: resbank
; CHECK: eiret
define void @isr_ei_bank_simd() "interrupt"="ei-bank" {
  call void @clobber_all()
  ret void
}

; SIMD ISR with VLA uses base pointer r28 (16-byte aligned) for WR CSRs.
; CHECK-LABEL: isr_ei_simd_vla:
; CHECK: st.w r28, {{[0-9]+}}[r3]
; CHECK: st.w r29, {{[0-9]+}}[r3]
; CHECK: mov r3, r29
; CHECK: shr 4, r3
; CHECK: shl 4, r3
; CHECK: mov r3, r28
; CHECK: stv.qw wr0, {{[0-9]+}}[r28]
; CHECK-NOT: stv.qw wr{{[0-9]+}}, {{[0-9]+}}[r29]
; CHECK: ldv.qw {{[0-9]+}}[r28], wr0
; CHECK-NOT: ldv.qw {{[0-9]+}}[r29], wr{{[0-9]+}}
; CHECK: mov r29, r3
; CHECK: eiret
define void @isr_ei_simd_vla(i32 %n) "interrupt"="ei" {
  %vla = alloca i8, i32 %n, align 4
  call void @use_ptr(ptr %vla)
  ret void
}

; ---------------------------------------------------------------------------
; 3. Aligned stack and non-stack v4f32 and v4i32 loads/stores (16, 8, 4 byte)
; ---------------------------------------------------------------------------
; CHECK-LABEL: load_store_v4f32_align16:
; CHECK: ldv.qw 0[r6], wr0
; CHECK: stv.qw wr0, 0[r7]
; CHECK-NOT: ldv.dw
; CHECK-NOT: ldv.w
define void @load_store_v4f32_align16(ptr align 16 %src, ptr align 16 %dst) {
  %v = load <4 x float>, ptr %src, align 16
  store <4 x float> %v, ptr %dst, align 16
  ret void
}

; CHECK-LABEL: load_store_v4i32_align16:
; CHECK: ldv.qw 0[r6], wr0
; CHECK: stv.qw wr0, 0[r7]
define void @load_store_v4i32_align16(ptr align 16 %src, ptr align 16 %dst) {
  %v = load <4 x i32>, ptr %src, align 16
  store <4 x i32> %v, ptr %dst, align 16
  ret void
}

; CHECK-LABEL: load_store_v4f32_align8:
; CHECK: ldv.dw 1, 0[r6], wr0
; CHECK: ldv.dw 2, 8[r6], wr0
; CHECK: stv.dw 0, wr0, 0[r7]
; CHECK: stv.dw 1, wr0, 8[r7]
; CHECK-NOT: ldv.w
; CHECK-NOT: stv.w
define void @load_store_v4f32_align8(ptr align 8 %src, ptr align 8 %dst) {
  %v = load <4 x float>, ptr %src, align 8
  store <4 x float> %v, ptr %dst, align 8
  ret void
}

; CHECK-LABEL: load_store_v4i32_align8:
; CHECK: ldv.dw 1, 0[r6], wr0
; CHECK: ldv.dw 2, 8[r6], wr0
; CHECK: stv.dw 0, wr0, 0[r7]
; CHECK: stv.dw 1, wr0, 8[r7]
define void @load_store_v4i32_align8(ptr align 8 %src, ptr align 8 %dst) {
  %v = load <4 x i32>, ptr %src, align 8
  store <4 x i32> %v, ptr %dst, align 8
  ret void
}

; 8-byte aligned offset from a 16-byte aligned base uses paired ldv.dw / stv.dw
; CHECK-LABEL: load_store_v4f32_off8:
; CHECK: ldv.dw 1, 8[r6], wr0
; CHECK: ldv.dw 2, 16[r6], wr0
; CHECK: stv.dw 0, wr0, 8[r7]
; CHECK: stv.dw 1, wr0, 16[r7]
define void @load_store_v4f32_off8(ptr align 16 %src, ptr align 16 %dst) {
  %ps = getelementptr inbounds i8, ptr %src, i32 8
  %pd = getelementptr inbounds i8, ptr %dst, i32 8
  %v = load <4 x float>, ptr %ps, align 8
  store <4 x float> %v, ptr %pd, align 8
  ret void
}

; CHECK-LABEL: load_store_v4f32_align4:
; CHECK: ldv.w 1, 0[r6], wr0
; CHECK: ldv.w 2, 4[r6], wr0
; CHECK: ldv.w 4, 8[r6], wr0
; CHECK: ldv.w 8, 12[r6], wr0
; CHECK: stv.w 0, wr0, 0[r7]
; CHECK: stv.w 1, wr0, 4[r7]
; CHECK: stv.w 2, wr0, 8[r7]
; CHECK: stv.w 3, wr0, 12[r7]
define void @load_store_v4f32_align4(ptr align 4 %src, ptr align 4 %dst) {
  %v = load <4 x float>, ptr %src, align 4
  store <4 x float> %v, ptr %dst, align 4
  ret void
}

; Stack 16-byte aligned vector access uses ldv.qw / stv.qw with realign
; CHECK-LABEL: stack_vec_align16:
; CHECK: shr 4, r3
; CHECK: shl 4, r3
; CHECK: stv.qw wr0, {{[0-9]+}}[r3]
; CHECK: ldv.qw {{[0-9]+}}[r3], wr0
; CHECK-NOT: stv.w
; CHECK-NOT: ldv.w
define <4 x float> @stack_vec_align16(<4 x float> %v) {
  %slot = alloca <4 x float>, align 16
  store volatile <4 x float> %v, ptr %slot, align 16
  %r = load volatile <4 x float>, ptr %slot, align 16
  ret <4 x float> %r
}

; Stack 8-byte aligned vector access uses paired ldv.dw / stv.dw with 8B realign
; CHECK-LABEL: stack_vec_align8:
; CHECK: shr 3, r3
; CHECK: shl 3, r3
; CHECK: stv.dw 0, wr0, {{[0-9]+}}[r3]
; CHECK: stv.dw 1, wr0, {{[0-9]+}}[r3]
; CHECK: ldv.dw 1, {{[0-9]+}}[r3], wr0
; CHECK: ldv.dw 2, {{[0-9]+}}[r3], wr0
; CHECK-NOT: stv.w
; CHECK-NOT: ldv.w
define <4 x i32> @stack_vec_align8(<4 x i32> %v) {
  %slot = alloca <4 x i32>, align 8
  store volatile <4 x i32> %v, ptr %slot, align 8
  %r = load volatile <4 x i32>, ptr %slot, align 8
  ret <4 x i32> %r
}

; Stack 4-byte aligned vector access stays on ldv.w / stv.w with no realignment
; CHECK-LABEL: stack_vec_align4:
; CHECK-NOT: shr {{[0-9]+}}, r3
; CHECK-NOT: shl {{[0-9]+}}, r3
; CHECK: stv.w 0, wr0,
; CHECK: ldv.w 1,
define <4 x float> @stack_vec_align4(<4 x float> %v) {
  %slot = alloca <4 x float>, align 4
  store volatile <4 x float> %v, ptr %slot, align 4
  %r = load volatile <4 x float>, ptr %slot, align 4
  ret <4 x float> %r
}

; ---------------------------------------------------------------------------
; 4. Direct f32 load splat, scalar_to_vector, and insert_vector_elt
; ---------------------------------------------------------------------------
; CHECK-LABEL: splat_load_f32:
; CHECK-NOT: st.w
; CHECK-NOT: addi
; CHECK: ldv.w 15, 0[r6], wr0
; CHECK: jmp [r31]
define <4 x float> @splat_load_f32(ptr %p) {
  %x = load float, ptr %p, align 4
  %v0 = insertelement <4 x float> poison, float %x, i32 0
  %v1 = shufflevector <4 x float> %v0, <4 x float> poison, <4 x i32> zeroinitializer
  ret <4 x float> %v1
}

; Fold 4-byte aligned base + simm16 offset into ldv.w
; CHECK-LABEL: splat_load_f32_offset:
; CHECK-NOT: st.w
; CHECK-NOT: addi
; CHECK: ldv.w 15, 12[r6], wr0
; CHECK: jmp [r31]
define <4 x float> @splat_load_f32_offset(ptr %p) {
  %q = getelementptr inbounds float, ptr %p, i32 3
  %x = load float, ptr %q, align 4
  %v0 = insertelement <4 x float> poison, float %x, i32 0
  %v1 = shufflevector <4 x float> %v0, <4 x float> poison, <4 x i32> zeroinitializer
  ret <4 x float> %v1
}

; CHECK-LABEL: scalar_to_vec_load_f32:
; CHECK-NOT: st.w
; CHECK: ldv.w {{1|15}}, 0[r6], wr0
; CHECK: jmp [r31]
define <4 x float> @scalar_to_vec_load_f32(ptr %p) {
  %x = load float, ptr %p, align 4
  %v = insertelement <4 x float> poison, float %x, i32 0
  ret <4 x float> %v
}

; CHECK-LABEL: insert_lane2_load_f32:
; CHECK-NOT: st.w
; CHECK: ldv.w 4, 8[r6], wr0
; CHECK: jmp [r31]
define <4 x float> @insert_lane2_load_f32(<4 x float> %v, ptr %p) {
  %q = getelementptr inbounds float, ptr %p, i32 2
  %x = load float, ptr %q, align 4
  %r = insertelement <4 x float> %v, float %x, i32 2
  ret <4 x float> %r
}

; Preserve memory ordering when a store to the same pointer follows the load
; CHECK-LABEL: splat_load_f32_ordering:
; CHECK: ldv.w 15, 0[r6], wr0
; CHECK: st.w r7, 0[r6]
; CHECK: jmp [r31]
define <4 x float> @splat_load_f32_ordering(ptr %p, float %newval) {
  %x = load float, ptr %p, align 4
  store float %newval, ptr %p, align 4
  %v0 = insertelement <4 x float> poison, float %x, i32 0
  %v1 = shufflevector <4 x float> %v0, <4 x float> poison, <4 x i32> zeroinitializer
  ret <4 x float> %v1
}

; Volatile load must NOT fold directly into ldv.w
; CHECK-LABEL: splat_volatile_load_f32:
; CHECK: ld.w 0[r6],
; CHECK: st.w
; CHECK: ldv.w 15, {{[0-9]+}}[r3], wr0
define <4 x float> @splat_volatile_load_f32(ptr %p) {
  %x = load volatile float, ptr %p, align 4
  %v0 = insertelement <4 x float> poison, float %x, i32 0
  %v1 = shufflevector <4 x float> %v0, <4 x float> poison, <4 x i32> zeroinitializer
  ret <4 x float> %v1
}

; Atomic load must NOT fold directly into ldv.w
; CHECK-LABEL: splat_atomic_load_f32:
; CHECK: ld.w 0[r6],
; CHECK: st.w
; CHECK: ldv.w 15, {{[0-9]+}}[r3], wr0
define <4 x float> @splat_atomic_load_f32(ptr %p) {
  %x = load atomic float, ptr %p monotonic, align 4
  %v0 = insertelement <4 x float> poison, float %x, i32 0
  %v1 = shufflevector <4 x float> %v0, <4 x float> poison, <4 x i32> zeroinitializer
  ret <4 x float> %v1
}

; Unaligned load must NOT fold directly into ldv.w
; CHECK-LABEL: splat_unaligned_load_f32:
; CHECK-NOT: ldv.w 15, 0[r6]
; CHECK: st.w
; CHECK: ldv.w 15, {{[0-9]+}}[r3], wr0
define <4 x float> @splat_unaligned_load_f32(ptr %p) {
  %x = load float, ptr %p, align 1
  %v0 = insertelement <4 x float> poison, float %x, i32 0
  %v1 = shufflevector <4 x float> %v0, <4 x float> poison, <4 x i32> zeroinitializer
  ret <4 x float> %v1
}
