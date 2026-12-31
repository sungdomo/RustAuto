; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 < %s | %FileCheck %s
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 < %s | %FileCheck %s
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -align-all-blocks=16 < %s | %FileCheck %s --check-prefix=LONG
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -filetype=obj < %s -o %t.o
; RUN: %llvm-objdump -d --mcpu=tc49x %t.o | %FileCheck %s --check-prefix=OBJ

declare void @sink(i32)

; === Bits 0..8: masked equality against zero ===

define void @br_bit0_ne_zero(i32 %x) {
; CHECK-LABEL: br_bit0_ne_zero:
; CHECK-NOT:   and
; CHECK:       jz.t d4, 0, .LBB
  %m = and i32 %x, 1
  %c = icmp ne i32 %m, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define void @br_bit3_eq_zero(i32 %x) {
; CHECK-LABEL: br_bit3_eq_zero:
; CHECK-NOT:   and
; CHECK:       jnz.t d4, 3, .LBB
  %m = and i32 %x, 8
  %c = icmp eq i32 %m, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define void @br_bit8_ne_zero(i32 %x) {
; CHECK-LABEL: br_bit8_ne_zero:
; CHECK-NOT:   and
; CHECK:       jz.t d4, 8, .LBB
  %m = and i32 %x, 256
  %c = icmp ne i32 %m, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; === Bits 9..31: no mask materialization or scratch register ===

define void @br_bit9_ne_zero(i32 %x) {
; CHECK-LABEL: br_bit9_ne_zero:
; CHECK-NOT:   mov d{{[0-9]+}}, 512
; CHECK-NOT:   and
; CHECK:       jz.t d4, 9, .LBB
  %m = and i32 %x, 512
  %c = icmp ne i32 %m, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define void @br_bit16_eq_zero(i32 %x) {
; CHECK-LABEL: br_bit16_eq_zero:
; CHECK-NOT:   movh
; CHECK-NOT:   and
; CHECK:       jnz.t d4, 16, .LBB
  %m = and i32 %x, 65536
  %c = icmp eq i32 %m, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define void @br_bit23_ne_zero(i32 %x) {
; CHECK-LABEL: br_bit23_ne_zero:
; CHECK-NOT:   movh
; CHECK-NOT:   and
; CHECK:       jz.t d4, 23, .LBB
  %m = and i32 %x, 8388608
  %c = icmp ne i32 %m, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define void @br_bit31_ne_zero(i32 %x) {
; CHECK-LABEL: br_bit31_ne_zero:
; CHECK-NOT:   movh
; CHECK-NOT:   and
; CHECK:       jz.t d4, 31, .LBB
  %m = and i32 %x, -2147483648
  %c = icmp ne i32 %m, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; === Masked equality against the bit mask ===

define void @br_bit12_eq_mask(i32 %x) {
; CHECK-LABEL: br_bit12_eq_mask:
; CHECK-NOT:   and
; CHECK:       jz.t d4, 12, .LBB
  %m = and i32 %x, 4096
  %c = icmp eq i32 %m, 4096
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define void @br_bit12_ne_mask(i32 %x) {
; CHECK-LABEL: br_bit12_ne_mask:
; CHECK-NOT:   and
; CHECK:       jnz.t d4, 12, .LBB
  %m = and i32 %x, 4096
  %c = icmp ne i32 %m, 4096
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; === Shifted single-bit masks (lshr / ashr) ===

define void @br_lshr_bit20_ne_zero(i32 %x) {
; CHECK-LABEL: br_lshr_bit20_ne_zero:
; CHECK:       # %bb.0:
; CHECK-NOT:   extr.u
; CHECK-NOT:   sh d
; CHECK:       jz.t d4, 20, .LBB
  %s = lshr i32 %x, 20
  %m = and i32 %s, 1
  %c = icmp ne i32 %m, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define void @br_ashr_bit14_eq_one(i32 %x) {
; CHECK-LABEL: br_ashr_bit14_eq_one:
; CHECK:       # %bb.0:
; CHECK-NOT:   extr.u
; CHECK-NOT:   sha d
; CHECK:       jz.t d4, 14, .LBB
  %s = ashr i32 %x, 14
  %m = and i32 %s, 1
  %c = icmp eq i32 %m, 1
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define void @br_lshr_bit31_no_and(i32 %x) {
; CHECK-LABEL: br_lshr_bit31_no_and:
; CHECK:       # %bb.0:
; CHECK-NOT:   sh d
; CHECK:       jz.t d4, 31, .LBB
  %s = lshr i32 %x, 31
  %c = icmp eq i32 %s, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; === Preserve EXTRU32_ri when extracted bit has non-branch uses ===

define i32 @preserve_extru_multi_use(i32 %x) {
; CHECK-LABEL: preserve_extru_multi_use:
; CHECK:       extr.u d{{[0-9]+}}, d4, 11, 1
; CHECK-NOT:   jz.t
; CHECK-NOT:   jnz.t
  %s = lshr i32 %x, 11
  %bit = and i32 %s, 1
  %c = icmp ne i32 %bit, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 %bit)
  ret i32 %bit
else:
  ret i32 %bit
}

; === Do not alter multi-bit masks or non-branch boolean expressions ===

define void @multibit_mask_unchanged(i32 %x) {
; CHECK-LABEL: multibit_mask_unchanged:
; CHECK:       and d{{[0-9]+}}, d4, 6
; CHECK-NOT:   jz.t
; CHECK-NOT:   jnz.t
  %m = and i32 %x, 6
  %c = icmp ne i32 %m, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define i32 @non_branch_bit_bool(i32 %x) {
; CHECK-LABEL: non_branch_bit_bool:
; CHECK-NOT:   jz.t
; CHECK-NOT:   jnz.t
; CHECK:       ret
  %m = and i32 %x, 16
  %c = icmp ne i32 %m, 0
  %r = zext i1 %c to i32
  ret i32 %r
}

; === Branch reversal and BranchRelaxationPass for long branches ===

define i32 @br_long_relax_jzt(i32 %x) {
; CHECK-LABEL: br_long_relax_jzt:
; CHECK:       jz.t d4, 25, .LBB
; LONG-LABEL:  br_long_relax_jzt:
; LONG:        jz.t d4, 25, [[TRAMP:\.LBB[0-9_]+]]
; LONG-NEXT:   j .LBB
; LONG-NEXT: [[TRAMP]]:
; LONG-NEXT:   j .LBB
  %m = and i32 %x, 33554432
  %c = icmp eq i32 %m, 0
  br i1 %c, label %far, label %near
near:
  call void asm sideeffect "nop", ""()
  br label %far
far:
  %r = phi i32 [ 2, %0 ], [ 1, %near ]
  ret i32 %r
}

define i32 @br_long_relax_jnzt(i32 %x) {
; CHECK-LABEL: br_long_relax_jnzt:
; CHECK:       jnz.t d4, 25, .LBB
; LONG-LABEL:  br_long_relax_jnzt:
; LONG:        jnz.t d4, 25, [[TRAMP:\.LBB[0-9_]+]]
; LONG-NEXT:   j .LBB
; LONG-NEXT: [[TRAMP]]:
; LONG-NEXT:   j .LBB
  %m = and i32 %x, 33554432
  %c = icmp ne i32 %m, 0
  br i1 %c, label %far, label %near
near:
  call void asm sideeffect "nop", ""()
  br label %far
far:
  %r = phi i32 [ 2, %0 ], [ 1, %near ]
  ret i32 %r
}

; === -Oz 16-bit SBRN compression (short forward D15, bits 0..15) ===

define void @oz_sbrn_short_jzt(ptr %p) optsize minsize {
; OBJ-LABEL: <oz_sbrn_short_jzt>:
; OBJ:       2e f{{[0-9a-f]}}       jz.t d15, 15,
  %v = load volatile i32, ptr %p, align 4
  %m = and i32 %v, 32768
  %c = icmp ne i32 %m, 0
  br i1 %c, label %then, label %done
then:
  store volatile i32 1, ptr %p, align 4
  ret void
done:
  ret void
}

define void @oz_sbrn_short_jnzt(ptr %p) optsize minsize {
; OBJ-LABEL: <oz_sbrn_short_jnzt>:
; OBJ:       ae 7{{[0-9a-f]}}       jnz.t d15, 7,
  %v = load volatile i32, ptr %p, align 4
  %m = and i32 %v, 128
  %c = icmp eq i32 %m, 0
  br i1 %c, label %then, label %done
then:
  store volatile i32 2, ptr %p, align 4
  ret void
done:
  ret void
}

; === -Oz SBRN relaxation to 32-bit BRN when target > 30 bytes ===

define void @oz_sbrn_relax_far(ptr %p) optsize minsize {
; OBJ-LABEL: <oz_sbrn_relax_far>:
; OBJ:       6f 5f {{[0-9a-f][0-9a-f]}} 00    jz.t d15, 5,
  %v = load volatile i32, ptr %p, align 4
  %m = and i32 %v, 32
  %c = icmp ne i32 %m, 0
  br i1 %c, label %then, label %done
then:
  call void asm sideeffect ".space 40, 0", ""()
  store volatile i32 3, ptr %p, align 4
  ret void
done:
  ret void
}
