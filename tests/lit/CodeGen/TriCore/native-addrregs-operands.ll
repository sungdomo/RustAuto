; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -verify-machineinstrs -show-mc-encoding -filetype=asm %s -o - | %FileCheck %s --check-prefix=ENC

declare ptr @get_ptr()
declare void @llvm.tricore.ldmst(ptr, i32, i32)
declare i32 @llvm.tricore.swap(ptr, i32)
declare i32 @llvm.tricore.cmpswap(ptr, i32, i32)
declare i32 @llvm.tricore.swapmskw(ptr, i32, i32)

; --- Direct and offset loads/stores on pointer arguments (i8, i16, i32) ---

define signext i8 @load_i8_direct(ptr %p) {
; CHECK-LABEL: load_i8_direct:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: ld.b d2, [a4]0
; CHECK: ret
entry:
  %v = load i8, ptr %p, align 1
  ret i8 %v
}

define zeroext i8 @load_i8_off10(ptr %p) {
; CHECK-LABEL: load_i8_off10:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: ld.bu d2, [a4]16
; CHECK: ret
entry:
  %g = getelementptr inbounds i8, ptr %p, i32 16
  %v = load i8, ptr %g, align 1
  ret i8 %v
}

define void @store_i8_direct(ptr %p, i8 %v) {
; CHECK-LABEL: store_i8_direct:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: st.b [a4], d4
; CHECK: ret
entry:
  store i8 %v, ptr %p, align 1
  ret void
}

define signext i16 @load_i16_direct(ptr %p) {
; CHECK-LABEL: load_i16_direct:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: ld.h d2, [a4]
; CHECK: ret
entry:
  %v = load i16, ptr %p, align 2
  ret i16 %v
}

define zeroext i16 @load_i16_off10(ptr %p) {
; CHECK-LABEL: load_i16_off10:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: ld.hu d2, [a4]32
; CHECK: ret
entry:
  %g = getelementptr inbounds i8, ptr %p, i32 32
  %v = load i16, ptr %g, align 2
  ret i16 %v
}

define void @store_i16_direct(ptr %p, i16 %v) {
; CHECK-LABEL: store_i16_direct:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: st.h [a4], d4
; CHECK: ret
entry:
  store i16 %v, ptr %p, align 2
  ret void
}

define i32 @load_i32_direct(ptr %p) {
; CHECK-LABEL: load_i32_direct:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: ld.w d2, [a4]
; CHECK: ret
entry:
  %v = load i32, ptr %p, align 4
  ret i32 %v
}

define void @store_i32_direct(ptr %p, i32 %v) {
; CHECK-LABEL: store_i32_direct:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: st.w [a4], d4
; CHECK: ret
entry:
  store i32 %v, ptr %p, align 4
  ret void
}

; --- Returned pointer in a2 dereferenced directly ---

define i32 @load_returned_ptr() {
; CHECK-LABEL: load_returned_ptr:
; CHECK: call get_ptr
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: ld.w d2, [a2]
; CHECK: ret
entry:
  %p = call ptr @get_ptr()
  %v = load i32, ptr %p, align 4
  ret i32 %v
}

; --- Pointer computed in DataRegs: single 2-byte mov.a (MOV_A16_rd) ---

define i32 @load_from_datareg_ptr(i32 %base, i32 %mask) {
; CHECK-LABEL: load_from_datareg_ptr:
; CHECK-NOT: mov.d
; CHECK: and d{{[0-9]+}}, d4, d5
; CHECK: mov.a a{{[0-9]+}}, d{{[0-9]+}}
; CHECK: ld.w d2, [a{{[0-9]+}}]
; CHECK: ret
; ENC-LABEL: load_from_datareg_ptr:
; ENC: mov.a a{{[0-9]+}}, d{{[0-9]+}} {{.*}}# encoding: [0x60,
entry:
  %addr = and i32 %base, %mask
  %p = inttoptr i32 %addr to ptr
  %v = load i32, ptr %p, align 4
  ret i32 %v
}

; --- Indexed ADDSC_A32 loads and stores ---

define i32 @load_i32_indexed(ptr %base, i32 %idx) {
; CHECK-LABEL: load_i32_indexed:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: addsc.a [[ADDR:a[0-9]+]], a4, d4, 2
; CHECK: ld.w d2, {{\[}}[[ADDR]]{{\]}}
; CHECK: ret
entry:
  %g = getelementptr inbounds i32, ptr %base, i32 %idx
  %v = load i32, ptr %g, align 4
  ret i32 %v
}

define void @store_i32_indexed(ptr %base, i32 %idx, i32 %val) {
; CHECK-LABEL: store_i32_indexed:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: addsc.a [[ADDR:a[0-9]+]], a4, d4, 2
; CHECK: st.w {{\[}}[[ADDR]]{{\]}}, d5
; CHECK: ret
entry:
  %g = getelementptr inbounds i32, ptr %base, i32 %idx
  store i32 %val, ptr %g, align 4
  ret void
}

; --- f32 and f64 loads and stores (direct, offset, indexed) ---

define float @load_f32_direct(ptr %p) {
; CHECK-LABEL: load_f32_direct:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: ld.w d2, [a4]
; CHECK: ret
entry:
  %v = load float, ptr %p, align 4
  ret float %v
}

define void @store_f32_indexed(ptr %base, i32 %idx, float %val) {
; CHECK-LABEL: store_f32_indexed:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: addsc.a [[ADDR:a[0-9]+]], a4, d4, 2
; CHECK: st.w {{\[}}[[ADDR]]{{\]}}, d5
; CHECK: ret
entry:
  %g = getelementptr inbounds float, ptr %base, i32 %idx
  store float %val, ptr %g, align 4
  ret void
}

define double @load_f64_direct(ptr %p) {
; CHECK-LABEL: load_f64_direct:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: ld.d e2, [a4]0
; CHECK: ret
entry:
  %v = load double, ptr %p, align 8
  ret double %v
}

define void @store_f64_off10(ptr %p, double %val) {
; CHECK-LABEL: store_f64_off10:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: st.d [a4]16, e4
; CHECK: ret
entry:
  %g = getelementptr inbounds double, ptr %p, i32 2
  store double %val, ptr %g, align 8
  ret void
}

define double @load_f64_indexed(ptr %base, i32 %idx) {
; CHECK-LABEL: load_f64_indexed:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: addsc.a [[ADDR:a[0-9]+]], a4, d4, 3
; CHECK: ld.d e2, {{\[}}[[ADDR]]{{\]}}0
; CHECK: ret
entry:
  %g = getelementptr inbounds double, ptr %base, i32 %idx
  %v = load double, ptr %g, align 8
  ret double %v
}

; --- OptForSize 16-bit loads and stores ---

define i32 @load_i32_oz(ptr %p) minsize optsize {
; CHECK-LABEL: load_i32_oz:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: ld.w d2, [a4]
; CHECK: ret
; ENC-LABEL: load_i32_oz:
; ENC: ld.w d2, [a4] {{.*}}# encoding: [0x54,
entry:
  %v = load i32, ptr %p, align 4
  ret i32 %v
}

define zeroext i8 @load_i8_oz(ptr %p) minsize optsize {
; CHECK-LABEL: load_i8_oz:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: ld.bu d2, [a4]
; CHECK: ret
entry:
  %v = load i8, ptr %p, align 1
  ret i8 %v
}

define signext i16 @load_i16_oz(ptr %p) minsize optsize {
; CHECK-LABEL: load_i16_oz:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: ld.h d2, [a4]
; CHECK: ret
entry:
  %v = load i16, ptr %p, align 2
  ret i16 %v
}

define void @store_i32_oz(ptr %p, i32 %v) minsize optsize {
; CHECK-LABEL: store_i32_oz:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: st.w [a4], d4
; CHECK: ret
entry:
  store i32 %v, ptr %p, align 4
  ret void
}

define void @store_i8_oz(ptr %p, i8 %v) minsize optsize {
; CHECK-LABEL: store_i8_oz:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: st.b [a4], d4
; CHECK: ret
entry:
  store i8 %v, ptr %p, align 1
  ret void
}

define void @store_i16_oz(ptr %p, i16 %v) minsize optsize {
; CHECK-LABEL: store_i16_oz:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: st.h [a4], d4
; CHECK: ret
entry:
  store i16 %v, ptr %p, align 2
  ret void
}

define float @load_f32_oz(ptr %p) minsize optsize {
; CHECK-LABEL: load_f32_oz:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: ld.w d2, [a4]
; CHECK: ret
entry:
  %v = load float, ptr %p, align 4
  ret float %v
}

define void @store_f32_oz(ptr %p, float %v) minsize optsize {
; CHECK-LABEL: store_f32_oz:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: st.w [a4], d4
; CHECK: ret
entry:
  store float %v, ptr %p, align 4
  ret void
}

; --- Atomic operations (swap, cmpswap, ldmst, swapmskw) ---

define i32 @atomic_swap_direct(ptr %p, i32 %v) {
; CHECK-LABEL: atomic_swap_direct:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: swap.w [a4]0, d{{[0-9]+}}
; CHECK: ret
entry:
  %old = atomicrmw xchg ptr %p, i32 %v monotonic, align 4
  ret i32 %old
}

define i32 @atomic_cmpswap_direct(ptr %p, i32 %cmp, i32 %swap) {
; CHECK-LABEL: atomic_cmpswap_direct:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: cmpswap.w [a4]0, e{{[0-9]+}}
; CHECK: ret
entry:
  %res = cmpxchg ptr %p, i32 %cmp, i32 %swap monotonic monotonic, align 4
  %old = extractvalue { i32, i1 } %res, 0
  ret i32 %old
}

define i32 @intrinsic_atomics_direct(ptr %p, i32 %v, i32 %m) {
; CHECK-LABEL: intrinsic_atomics_direct:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: ldmst [a4]0, e{{[0-9]+}}
; CHECK: swap.w [a4]0, d{{[0-9]+}}
; CHECK: cmpswap.w [a4]0, e{{[0-9]+}}
; CHECK: swapmsk.w [a4]0, e{{[0-9]+}}
; CHECK: ret
entry:
  call void @llvm.tricore.ldmst(ptr %p, i32 %v, i32 %m)
  %s0 = call i32 @llvm.tricore.swap(ptr %p, i32 %v)
  %s1 = call i32 @llvm.tricore.cmpswap(ptr %p, i32 %v, i32 %m)
  %s2 = call i32 @llvm.tricore.swapmskw(ptr %p, i32 %v, i32 %m)
  %t0 = add i32 %s0, %s1
  %t1 = add i32 %t0, %s2
  ret i32 %t1
}

; --- Indirect branch (brind -> ji a4) ---

define i32 @indirect_branch_direct(ptr %target) {
; CHECK-LABEL: indirect_branch_direct:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: ji a4
entry:
  indirectbr ptr %target, [label %L1, label %L2]

L1:
  ret i32 1

L2:
  ret i32 2
}

; --- Indirect call (calli a4 directly, no mov.d / mov.a a3) ---

define i32 @indirect_call_direct(ptr %fn, i32 %x) {
; CHECK-LABEL: indirect_call_direct:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a
; CHECK: calli a4
; CHECK: ret
entry:
  %r = call i32 %fn(i32 %x)
  ret i32 %r
}

define i32 @indirect_call_with_ptr_arg(ptr %fn, ptr %arg) {
; CHECK-LABEL: indirect_call_with_ptr_arg:
; CHECK-NOT: mov.d
; CHECK-NOT: mov.a{{[[:space:]]}}
; CHECK: calli a{{[0-9]+}}
; CHECK: ret
entry:
  %r = call i32 %fn(ptr %arg)
  ret i32 %r
}
