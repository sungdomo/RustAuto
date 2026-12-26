; Verify default CPU (empty -mcpu -> tc37x / TC162Model) runs both pre-RA and post-RA MachineScheduler.
; RUN: %llc -mtriple=tricore-unknown-none-eabi -O2 -verify-machineinstrs -debug-pass=Structure %s -o /dev/null 2>&1 | %FileCheck %s --check-prefix=PASSES
; Verify TC1.8 (-mcpu=tc49x / TC18Model) runs both pre-RA and post-RA MachineScheduler and emits valid code.
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -verify-machineinstrs -debug-pass=Structure %s -o /dev/null 2>&1 | %FileCheck %s --check-prefix=PASSES
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s --check-prefix=TC18
; RUN: %llc -mtriple=tricore-unknown-none-eabi -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s --check-prefix=TC162

; PASSES: Machine Instruction Scheduler
; PASSES: PostRA Machine Instruction Scheduler

@g_a0 = global i32 1, section ".sdata", align 4
@g_a1 = constant i32 2, section ".sdata2", align 4
@g_a8 = global i32 3, section ".sdata3", align 4
@g_a9 = global i32 4, section ".sdata4", align 4

declare void @use_ptr(ptr)
declare i32 @callee(i32)

; Back-to-back integer divisions with independent ALU work to exercise divider ReleaseAtCycles.
define i32 @test_div_occupancy(i32 %a, i32 %b, i32 %c, i32 %d) {
; TC18-LABEL: test_div_occupancy:
; TC18: div
; TC18: add
; TC18: div
; TC18: ret
; TC162-LABEL: test_div_occupancy:
; TC162: div
; TC162: add
; TC162: div
; TC162: ret
  %q1 = sdiv i32 %a, %b
  %q2 = sdiv i32 %c, %d
  %sum = add i32 %a, %c
  %t1 = add i32 %q1, %q2
  %res = add i32 %t1, %sum
  ret i32 %res
}

; Address-pipe instructions (LEA32_sda, LEA32_sda_a1, LEA32_sda_a8, LEA32_sda_a9) paired with IP ALU ops.
define i32 @test_addr_pipe_pairing(i32 %x, i32 %y) {
; TC18-LABEL: test_addr_pipe_pairing:
; TC18-DAG: lea {{a[0-9]+}}, [a0]g_a0
; TC18-DAG: lea {{a[0-9]+}}, [a1]g_a1
; TC18-DAG: lea {{a[0-9]+}}, [a8]g_a8
; TC18-DAG: lea {{a[0-9]+}}, [a9]g_a9
; TC18: ret
; TC162-LABEL: test_addr_pipe_pairing:
; TC162-DAG: lea {{a[0-9]+}}, [a0]g_a0
; TC162-DAG: lea {{a[0-9]+}}, [a1]g_a1
; TC162-DAG: lea {{a[0-9]+}}, [a8]g_a8
; TC162-DAG: lea {{a[0-9]+}}, [a9]g_a9
; TC162: ret
  %v0 = load i32, ptr @g_a0, align 4
  %v1 = load i32, ptr @g_a1, align 4
  %v8 = load i32, ptr @g_a8, align 4
  %v9 = load i32, ptr @g_a9, align 4
  %m = mul i32 %x, %y
  %s0 = add i32 %v0, %v1
  %s1 = add i32 %v8, %v9
  %s2 = add i32 %s0, %s1
  %res = add i32 %s2, %m
  ret i32 %res
}

; Large stack frame (emits LEA32_bol in prologue) and register pressure across a call (spills/reloads).
define i32 @test_postra_spills_and_frame(i32 %a, i32 %b, i32 %c, i32 %d) {
; TC18-LABEL: test_postra_spills_and_frame:
; TC18: lea a10, [a10]-
; TC18: call callee
; TC18: ret
; TC162-LABEL: test_postra_spills_and_frame:
; TC162: lea a10, [a10]-
; TC162: call callee
; TC162: ret
  %buf = alloca [640 x i8], align 4
  call void @use_ptr(ptr %buf)
  %x0 = add i32 %a, 1
  %x1 = add i32 %b, 2
  %x2 = add i32 %c, 3
  %x3 = add i32 %d, 4
  %x4 = xor i32 %x0, %x1
  %x5 = xor i32 %x2, %x3
  %x6 = mul i32 %x4, %x5
  %x7 = add i32 %x6, %a
  %x8 = sub i32 %x7, %b
  %x9 = add i32 %x8, %c
  %r = call i32 @callee(i32 %x9)
  %s0 = add i32 %r, %x0
  %s1 = add i32 %s0, %x1
  %s2 = add i32 %s1, %x2
  %s3 = add i32 %s2, %x3
  %s4 = add i32 %s3, %x4
  %s5 = add i32 %s4, %x5
  %s6 = add i32 %s5, %x6
  %s7 = add i32 %s6, %x7
  %s8 = add i32 %s7, %x8
  ret i32 %s8
}

; Leaf interrupt handler elides svlcx/rslcx and returns via rfe.
define void @test_isr_leaf(ptr %p) "interrupt"="isr" {
; TC18-LABEL: test_isr_leaf:
; TC18-NOT: svlcx
; TC18: st.w
; TC18-NOT: rslcx
; TC18: rfe
; TC162-LABEL: test_isr_leaf:
; TC162-NOT: svlcx
; TC162: st.w
; TC162-NOT: rslcx
; TC162: rfe
  store volatile i32 42, ptr %p, align 4
  ret void
}

; Non-leaf interrupt handler must keep svlcx first and rslcx immediately before rfe.
define void @test_isr_barrier(ptr %p) "interrupt"="isr" {
; TC18-LABEL: test_isr_barrier:
; TC18: svlcx
; TC18: call use_ptr
; TC18: rslcx
; TC18: rfe
; TC162-LABEL: test_isr_barrier:
; TC162: svlcx
; TC162: call use_ptr
; TC162: rslcx
; TC162: rfe
  call void @use_ptr(ptr %p)
  ret void
}

; Memory barrier (dsync) must not be reordered past surrounding accesses.
define i32 @test_dsync_barrier(ptr %p, ptr %q) {
; TC18-LABEL: test_dsync_barrier:
; TC18: st.w
; TC18: dsync
; TC18: ld.w
; TC18: ret
; TC162-LABEL: test_dsync_barrier:
; TC162: st.w
; TC162: dsync
; TC162: ld.w
; TC162: ret
  store volatile i32 1, ptr %p, align 4
  fence seq_cst
  %v = load volatile i32, ptr %q, align 4
  ret i32 %v
}
