; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s
; RUN: python3 -c 'print("---\nname: mir_unsigned_bltu_preserved\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    successors: %bb.1, %bb.2\n    liveins: $r6, $r7\n    %0:gpr = COPY $r6\n    %1:gpr = COPY $r7\n    %2:gpr = AND16_rr %0, %1, implicit-def dead $psw\n    CMP16_ri %2, 0, implicit-def $psw\n    BLTU16 %bb.1, implicit $psw\n    BR16 %bb.2\n  bb.1:\n    RET_LP implicit $r31\n  bb.2:\n    RET_LP implicit $r31\n...\n---\nname: mir_unsigned_bgeu_preserved\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    successors: %bb.1, %bb.2\n    liveins: $r6, $r7\n    %0:gpr = COPY $r6\n    %1:gpr = COPY $r7\n    %2:gpr = ADD16_rr %0, %1, implicit-def dead $psw\n    CMP16_ri %2, 0, implicit-def $psw\n    BGEU16 %bb.1, implicit $psw\n    BR16 %bb.2\n  bb.1:\n    RET_LP implicit $r31\n  bb.2:\n    RET_LP implicit $r31\n...\n---\nname: mir_psw_liveout_preserved\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    successors: %bb.1, %bb.2\n    liveins: $r6, $r7\n    %0:gpr = COPY $r6\n    %1:gpr = COPY $r7\n    %2:gpr = AND16_rr %0, %1, implicit-def dead $psw\n    CMP16_ri %2, 0, implicit-def $psw\n    BEQ16 %bb.1, implicit $psw\n    BR16 %bb.2\n  bb.1:\n    liveins: $psw\n    RET_LP implicit $r31\n  bb.2:\n    RET_LP implicit $r31\n...")' | %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -run-pass=peephole-opt -verify-machineinstrs -x mir -o - | %FileCheck %s --check-prefix=MIR

declare void @sink(i32)
declare void @sink2(i32, i32)

; === Positive: TST16_rr selection for single-use reg-reg AND zero tests ===

define void @tst_br_eq_live(i32 %a, i32 %b) {
; CHECK-LABEL: tst_br_eq_live:
; CHECK-NOT: mov r
; CHECK-NOT: and r
; CHECK: tst r{{[67]}}, r{{[67]}}
; CHECK-NOT: cmp 0,
; CHECK: be .LBB
; CHECK: jr sink
entry:
  %m = and i32 %a, %b
  %c = icmp eq i32 %m, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink2(i32 %a, i32 %b)
  ret void
else:
  tail call void @sink(i32 %a)
  ret void
}

define void @tst_br_ne_live(i32 %a, i32 %b) {
; CHECK-LABEL: tst_br_ne_live:
; CHECK-NOT: mov r
; CHECK-NOT: and r
; CHECK: tst r{{[67]}}, r{{[67]}}
; CHECK-NOT: cmp 0,
; CHECK: be .LBB
; CHECK: jr sink2
entry:
  %m = and i32 %a, %b
  %c = icmp ne i32 %m, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink2(i32 %a, i32 %b)
  ret void
else:
  tail call void @sink(i32 %a)
  ret void
}

define i32 @tst_setf_eq(i32 %a, i32 %b) {
; CHECK-LABEL: tst_setf_eq:
; CHECK-NOT: and r
; CHECK: tst r{{[67]}}, r{{[67]}}
; CHECK-NOT: cmp 0,
; CHECK: setf z, r10
; CHECK: jmp [r31]
  %m = and i32 %a, %b
  %c = icmp eq i32 %m, 0
  %r = zext i1 %c to i32
  ret i32 %r
}

define i32 @tst_cmov_sge(i32 %a, i32 %b, i32 %t, i32 %f) {
; CHECK-LABEL: tst_cmov_sge:
; CHECK-NOT: and r
; CHECK: tst r{{[67]}}, r{{[67]}}
; CHECK-NOT: cmp 0,
; CHECK: cmov ge, r8, r9, r10
; CHECK: jmp [r31]
  %m = and i32 %a, %b
  %c = icmp sge i32 %m, 0
  %r = select i1 %c, i32 %t, i32 %f
  ret i32 %r
}

; Multi-use AND must keep AND16_rr and still eliminate trailing cmp 0.
define i32 @and_multi_use_eq(i32 %a, i32 %b) {
; CHECK-LABEL: and_multi_use_eq:
; CHECK-NOT: tst r
; CHECK: and r
; CHECK-NOT: cmp 0,
; CHECK: be .LBB
entry:
  %m = and i32 %a, %b
  %c = icmp eq i32 %m, 0
  br i1 %c, label %zero, label %nonzero
zero:
  ret i32 42
nonzero:
  ret i32 %m
}

; === Positive: ANDI32_ri preserved for 16-bit immediate masks (no tst) ===

define void @andi_br_eq(i32 %a) {
; CHECK-LABEL: andi_br_eq:
; CHECK-NOT: tst r
; CHECK: andi 4660, r6, r{{[0-9]+}}
; CHECK-NOT: cmp 0,
; CHECK: be .LBB
entry:
  %m = and i32 %a, 4660
  %c = icmp eq i32 %m, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; === Positive: Logical producers (EQ, NE, LT, GE) ===

define void @or_br_slt(i32 %a, i32 %b) {
; CHECK-LABEL: or_br_slt:
; CHECK: or r
; CHECK-NOT: cmp 0,
; CHECK: blt .LBB
entry:
  %v = or i32 %a, %b
  %c = icmp slt i32 %v, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define i32 @xor_setf_eq(i32 %a, i32 %b) {
; CHECK-LABEL: xor_setf_eq:
; CHECK: xor r
; CHECK-NOT: cmp 0,
; CHECK: setf z, r10
; CHECK: jmp [r31]
  %v = xor i32 %a, %b
  %c = icmp eq i32 %v, 0
  %r = zext i1 %c to i32
  ret i32 %r
}

define i32 @not_setf_eq(i32 %a, ptr %p) {
; CHECK-LABEL: not_setf_eq:
; CHECK: not r6, r{{[0-9]+}}
; CHECK-NOT: cmp 0,
; CHECK: setf z, r10
; CHECK: jmp [r31]
  %v = xor i32 %a, -1
  store volatile i32 %v, ptr %p, align 4
  %c = icmp eq i32 %v, 0
  %r = zext i1 %c to i32
  ret i32 %r
}

define i32 @ori_cmov_ne(i32 %a, i32 %t, i32 %f) {
; CHECK-LABEL: ori_cmov_ne:
; CHECK: ori 255, r6, r{{[0-9]+}}
; CHECK-NOT: cmp 0,
; CHECK: cmov nz, r7, r8, r10
; CHECK: jmp [r31]
  %v = or i32 %a, 255
  %c = icmp ne i32 %v, 0
  %r = select i1 %c, i32 %t, i32 %f
  ret i32 %r
}

define double @xori_cmov64_slt(i32 %a, double %t, double %f) {
; CHECK-LABEL: xori_cmov64_slt:
; CHECK: xori 256, r6, r{{[0-9]+}}
; CHECK-NOT: cmp 0,
; CHECK: cmov lt,
; CHECK: cmov lt,
; CHECK: jmp [r31]
  %v = xor i32 %a, 256
  %c = icmp slt i32 %v, 0
  %r = select i1 %c, double %t, double %f
  ret double %r
}

; === Positive: Shift producers (EQ, NE, LT, GE) ===

define void @shl_imm_br_eq(i32 %a) {
; CHECK-LABEL: shl_imm_br_eq:
; CHECK: shl 3, r
; CHECK-NOT: cmp 0,
; CHECK: be .LBB
entry:
  %v = shl i32 %a, 3
  %c = icmp eq i32 %v, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define void @shr_reg_br_slt(i32 %a, i32 %s) {
; CHECK-LABEL: shr_reg_br_slt:
; CHECK: shr r
; CHECK-NOT: cmp 0,
; CHECK: blt .LBB
entry:
  %v = lshr i32 %a, %s
  %c = icmp slt i32 %v, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define i32 @sar_imm_cmov_sge(i32 %a, i32 %t, i32 %f) {
; CHECK-LABEL: sar_imm_cmov_sge:
; CHECK: sar 4, r
; CHECK-NOT: cmp 0,
; CHECK: cmov ge, r7, r8, r10
; CHECK: jmp [r31]
  %v = ashr i32 %a, 4
  %c = icmp sge i32 %v, 0
  %r = select i1 %c, i32 %t, i32 %f
  ret i32 %r
}

; === Positive: Arithmetic producers (EQ, NE only) ===

define void @add_rr_br_eq(i32 %a, i32 %b) {
; CHECK-LABEL: add_rr_br_eq:
; CHECK: add r
; CHECK-NOT: cmp 0,
; CHECK: be .LBB
entry:
  %v = add i32 %a, %b
  %c = icmp eq i32 %v, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define i32 @addi_setf_ne(i32 %a, ptr %p) {
; CHECK-LABEL: addi_setf_ne:
; CHECK: addi 100, r6, r{{[0-9]+}}
; CHECK-NOT: cmp 0,
; CHECK: setf nz, r10
; CHECK: jmp [r31]
  %v = add i32 %a, 100
  store volatile i32 %v, ptr %p, align 4
  %c = icmp ne i32 %v, 0
  %r = zext i1 %c to i32
  ret i32 %r
}

define i32 @sub_rr_cmov_eq(i32 %a, i32 %b, i32 %t, i32 %f) {
; CHECK-LABEL: sub_rr_cmov_eq:
; CHECK: sub r
; CHECK-NOT: cmp 0,
; CHECK: cmov z, r8, r9, r10
; CHECK: jmp [r31]
  %v = sub i32 %a, %b
  %c = icmp eq i32 %v, 0
  %r = select i1 %c, i32 %t, i32 %f
  ret i32 %r
}

; === Negative: cmp 0 MUST be preserved ===

define void @neg_add_slt_overflow(i32 %a, i32 %b) {
; CHECK-LABEL: neg_add_slt_overflow:
; CHECK: add r
; CHECK: cmp 0, r
; CHECK: blt .LBB
entry:
  %v = add i32 %a, %b
  %c = icmp slt i32 %v, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define void @neg_sub_sge_overflow(i32 %a, i32 %b) {
; CHECK-LABEL: neg_sub_sge_overflow:
; CHECK: sub r
; CHECK: cmp 0, r
; CHECK: blt .LBB
entry:
  %v = sub i32 %a, %b
  %c = icmp sge i32 %v, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

define i32 @neg_mul_eq(i32 %a, i32 %b) {
; CHECK-LABEL: neg_mul_eq:
; CHECK: mul r
; CHECK: cmp 0, r
; CHECK: setf z, r10
; CHECK: jmp [r31]
  %v = mul i32 %a, %b
  %c = icmp eq i32 %v, 0
  %r = zext i1 %c to i32
  ret i32 %r
}

define void @neg_intervening_psw_clobber(i32 %a, i32 %b, ptr %p) {
; CHECK-LABEL: neg_intervening_psw_clobber:
; CHECK: cmp 0, r
; CHECK: be .LBB
entry:
  %s = add i32 %a, %b
  %v = load volatile i32, ptr %p, align 4
  %clob = xor i32 %v, %a
  store volatile i32 %clob, ptr %p, align 4
  %c = icmp eq i32 %s, 0
  br i1 %c, label %then, label %else
then:
  tail call void @sink(i32 1)
  ret void
else:
  tail call void @sink(i32 2)
  ret void
}

; MIR-LABEL: name: mir_unsigned_bltu_preserved
; MIR: AND16_rr
; MIR: CMP16_ri %2, 0, implicit-def $psw
; MIR: BLTU16 %bb.1, implicit $psw
;
; MIR-LABEL: name: mir_unsigned_bgeu_preserved
; MIR: ADD16_rr
; MIR: CMP16_ri %2, 0, implicit-def $psw
; MIR: BGEU16 %bb.1, implicit $psw
;
; MIR-LABEL: name: mir_psw_liveout_preserved
; MIR: AND16_rr
; MIR: CMP16_ri %2, 0, implicit-def $psw
; MIR: BEQ16 %bb.1, implicit $psw
