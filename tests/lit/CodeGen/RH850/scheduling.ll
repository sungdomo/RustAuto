; Verify default CPU (empty -mcpu -> rh850g3m / RH850G3MModel) runs both pre-RA and post-RA MachineScheduler.
; RUN: %llc -mtriple=rh850-unknown-none-eabi -O2 -verify-machineinstrs -debug-pass=Structure %s -o /dev/null 2>&1 | %FileCheck %s --check-prefix=G3M-PASSES
; Verify rh850g3kh also runs both pre-RA and post-RA MachineScheduler.
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g3kh -O2 -verify-machineinstrs -debug-pass=Structure %s -o /dev/null 2>&1 | %FileCheck %s --check-prefix=G3M-PASSES
; Verify out-of-order rh850g4mh runs pre-RA MachineScheduler and keeps post-RA disabled (identical output with -enable-post-misched=false).
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -verify-machineinstrs -filetype=asm %s -o %t.g4mh.s
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -enable-post-misched=false -verify-machineinstrs -filetype=asm %s -o %t.g4mh.nopostra.s
; RUN: diff -u %t.g4mh.s %t.g4mh.nopostra.s
; Verify codegen output on default CPU (rh850g3m) and rh850g4mh.
; RUN: %llc -mtriple=rh850-unknown-none-eabi -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s --check-prefix=G3M
; RUN: %FileCheck %s --check-prefix=G4MH < %t.g4mh.s

; G3M-PASSES: Machine Instruction Scheduler
; G3M-PASSES: PostRA Machine Instruction Scheduler

declare i32 @callee(i32)

; High register pressure with spills/reloads across a call to exercise post-RA scheduling.
define i32 @test_postra_spills(i32 %a, i32 %b, i32 %c, i32 %d) {
; G3M-LABEL: test_postra_spills:
; G3M: prepare
; G3M: jarl callee, r31
; G3M: dispose
; G4MH-LABEL: test_postra_spills:
; G4MH: prepare
; G4MH: jarl callee, r31
; G4MH: dispose
  %x0 = add i32 %a, 1
  %x1 = add i32 %b, 2
  %x2 = add i32 %c, 3
  %x3 = add i32 %d, 4
  %x4 = xor i32 %x0, %x1
  %x5 = xor i32 %x2, %x3
  %x6 = mul i32 %x4, %x5
  %x7 = add i32 %x6, %a
  %r = call i32 @callee(i32 %x7)
  %s0 = add i32 %r, %x0
  %s1 = add i32 %s0, %x1
  %s2 = add i32 %s1, %x2
  %s3 = add i32 %s2, %x3
  %s4 = add i32 %s3, %x4
  %s5 = add i32 %s4, %x5
  %s6 = add i32 %s5, %x6
  %s7 = add i32 %s6, %x7
  ret i32 %s7
}

; Back-to-back divisions with independent arithmetic: post-RA interleaves add between divq on G3M.
define i32 @test_div_schedule(i32 %a, i32 %b, i32 %c, i32 %d) {
; G3M-LABEL: test_div_schedule:
; G3M: divq
; G3M: add
; G3M: divq
; G3M: jmp [r31]
; G4MH-LABEL: test_div_schedule:
; G4MH: divq
; G4MH: divq
; G4MH: jmp [r31]
  %q1 = sdiv i32 %a, %b
  %q2 = sdiv i32 %c, %d
  %sum = add i32 %a, %c
  %t = add i32 %q1, %q2
  %res = add i32 %t, %sum
  ret i32 %res
}

; Memory barrier (syncm) must not be reordered past surrounding accesses.
define i32 @test_syncm_barrier(ptr %p, ptr %q) {
; G3M-LABEL: test_syncm_barrier:
; G3M: st.w
; G3M: syncm
; G3M: ld.w
; G3M: jmp [r31]
; G4MH-LABEL: test_syncm_barrier:
; G4MH: st.w
; G4MH: syncm
; G4MH: ld.w
; G4MH: jmp [r31]
  store volatile i32 1, ptr %p, align 4
  fence seq_cst
  %v = load volatile i32, ptr %q, align 4
  ret i32 %v
}
