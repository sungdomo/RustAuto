; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s
; RUN: python3 -c 'print("---\nname: mir_satadd_commute\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    liveins: $r6, $r7\n    %0:gpr = COPY $r6\n    %1:gpr = COPY $r7\n    %2:gpr = SATADD16_rr %0, killed %1, implicit-def dead $psw\n    $r10 = COPY %2\n    $r11 = COPY %0\n    RET_LP implicit $r31, implicit $r10, implicit $r11\n...\n---\nname: mir_sub_to_subr\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    liveins: $r6, $r7\n    %0:gpr = COPY $r6\n    %1:gpr = COPY $r7\n    %2:gpr = SUB16_rr %0, killed %1, implicit-def dead $psw\n    $r10 = COPY %2\n    $r11 = COPY %0\n    RET_LP implicit $r31, implicit $r10, implicit $r11\n...\n---\nname: mir_subr_to_sub\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    liveins: $r6, $r7\n    %0:gpr = COPY $r6\n    %1:gpr = COPY $r7\n    %2:gpr = SUBR16_rr %0, killed %1, implicit-def dead $psw\n    $r10 = COPY %2\n    $r11 = COPY %0\n    RET_LP implicit $r31, implicit $r10, implicit $r11\n...\n---\nname: mir_subr_physreg_not_commuted\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    liveins: $r6\n    %0:gpr = COPY $r6\n    %1:gpr = SUBR16_rr %0, $r0, implicit-def dead $psw\n    $r10 = COPY %1\n    $r11 = COPY %0\n    RET_LP implicit $r31, implicit $r10, implicit $r11\n...\n---\nname: mir_satsub_not_commuted\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    liveins: $r6, $r7\n    %0:gpr = COPY $r6\n    %1:gpr = COPY $r7\n    %2:gpr = SATSUB16_rr %0, killed %1, implicit-def dead $psw\n    $r10 = COPY %2\n    $r11 = COPY %0\n    RET_LP implicit $r31, implicit $r10, implicit $r11\n...\n---\nname: mir_mul32_rrr_commute\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    liveins: $r6, $r7\n    %0:gpr = COPY $r6\n    %1:gpr = COPY $r7\n    %2:gpr, early-clobber %3:gpr = MUL32_rrr %0, killed %1, implicit-def dead $psw\n    $r10 = COPY %2\n    $r11 = COPY %3\n    $r12 = COPY %0\n    RET_LP implicit $r31, implicit $r10, implicit $r11, implicit $r12\n...\n---\nname: mir_mulu32_rrr_commute\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    liveins: $r6, $r7\n    %0:gpr = COPY $r6\n    %1:gpr = COPY $r7\n    %2:gpr, early-clobber %3:gpr = MULU32_rrr %0, killed %1, implicit-def dead $psw\n    $r10 = COPY %2\n    $r11 = COPY %3\n    $r12 = COPY %0\n    RET_LP implicit $r31, implicit $r10, implicit $r11, implicit $r12\n...")' | %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -run-pass=twoaddressinstruction -verify-machineinstrs -x mir -o - | %FileCheck %s --check-prefix=MIR

; Verify two-address commutation when the tied operand (%a in r6) stays live
; and the second operand (%b in r7) is killed. No redundant mov should be emitted.

define void @commute_add(i32 %a, i32 %b, ptr %p) {
; CHECK-LABEL: commute_add:
; CHECK-NOT: mov r
; CHECK: add r6, r7
; CHECK: st.w r7, 0[r8]
; CHECK: st.w r6, 4[r8]
; CHECK: jmp [r31]
  %r = add i32 %a, %b
  store i32 %r, ptr %p, align 4
  %p1 = getelementptr inbounds i32, ptr %p, i32 1
  store i32 %a, ptr %p1, align 4
  ret void
}

define void @commute_and(i32 %a, i32 %b, ptr %p) {
; CHECK-LABEL: commute_and:
; CHECK-NOT: mov r
; CHECK: and r6, r7
; CHECK: st.w r7, 0[r8]
; CHECK: st.w r6, 4[r8]
; CHECK: jmp [r31]
  %r = and i32 %a, %b
  store i32 %r, ptr %p, align 4
  %p1 = getelementptr inbounds i32, ptr %p, i32 1
  store i32 %a, ptr %p1, align 4
  ret void
}

define void @commute_or(i32 %a, i32 %b, ptr %p) {
; CHECK-LABEL: commute_or:
; CHECK-NOT: mov r
; CHECK: or r6, r7
; CHECK: st.w r7, 0[r8]
; CHECK: st.w r6, 4[r8]
; CHECK: jmp [r31]
  %r = or i32 %a, %b
  store i32 %r, ptr %p, align 4
  %p1 = getelementptr inbounds i32, ptr %p, i32 1
  store i32 %a, ptr %p1, align 4
  ret void
}

define void @commute_xor(i32 %a, i32 %b, ptr %p) {
; CHECK-LABEL: commute_xor:
; CHECK-NOT: mov r
; CHECK: xor r6, r7
; CHECK: st.w r7, 0[r8]
; CHECK: st.w r6, 4[r8]
; CHECK: jmp [r31]
  %r = xor i32 %a, %b
  store i32 %r, ptr %p, align 4
  %p1 = getelementptr inbounds i32, ptr %p, i32 1
  store i32 %a, ptr %p1, align 4
  ret void
}

define void @commute_sub_to_subr(i32 %a, i32 %b, ptr %p) {
; CHECK-LABEL: commute_sub_to_subr:
; CHECK-NOT: mov r
; CHECK: subr r6, r7
; CHECK: st.w r7, 0[r8]
; CHECK: st.w r6, 4[r8]
; CHECK: jmp [r31]
  %r = sub i32 %a, %b
  store i32 %r, ptr %p, align 4
  %p1 = getelementptr inbounds i32, ptr %p, i32 1
  store i32 %a, ptr %p1, align 4
  ret void
}

; Verify that negating a live operand (`sub i32 0, %a`, lowered to
; `SUBR16_rr %0, $r0`) does NOT commute hardwired physical `$r0` into the tied
; two-address operand.
define void @no_commute_subr_r0_live(i32 %a, ptr %p) {
; CHECK-LABEL: no_commute_subr_r0_live:
; CHECK: mov r6, r[[NEG:[0-9]+]]
; CHECK: subr r0, r[[NEG]]
; CHECK: st.w r[[NEG]], 0[r7]
; CHECK: st.w r6, 4[r7]
; CHECK: jmp [r31]
  %r = sub i32 0, %a
  store i32 %r, ptr %p, align 4
  %p1 = getelementptr inbounds i32, ptr %p, i32 1
  store i32 %a, ptr %p1, align 4
  ret void
}

define void @commute_mul32_rr(i32 %a, i32 %b, ptr %p) {
; CHECK-LABEL: commute_mul32_rr:
; CHECK-NOT: mov r
; CHECK: mul r6, r7, r0
; CHECK: st.w r7, 0[r8]
; CHECK: st.w r6, 4[r8]
; CHECK: jmp [r31]
  %r = mul i32 %a, %b
  store i32 %r, ptr %p, align 4
  %p1 = getelementptr inbounds i32, ptr %p, i32 1
  store i32 %a, ptr %p1, align 4
  ret void
}

define void @commute_smul_lohi(i32 %a, i32 %b, ptr %p) {
; CHECK-LABEL: commute_smul_lohi:
; CHECK-NOT: mov r{{[67]}},
; CHECK: mul r6, r7, r[[HI:[0-9]+]]
; CHECK-NOT: mov r{{[67]}},
; CHECK: {{s?}}st.w r7, 0[{{ep|r8}}]
; CHECK: {{s?}}st.w r[[HI]], 4[{{ep|r8}}]
; CHECK: {{s?}}st.w r6, 8[{{ep|r8}}]
; CHECK: jmp [r31]
  %ea = sext i32 %a to i64
  %eb = sext i32 %b to i64
  %prod = mul i64 %ea, %eb
  %lo = trunc i64 %prod to i32
  %hi64 = lshr i64 %prod, 32
  %hi = trunc i64 %hi64 to i32
  store i32 %lo, ptr %p, align 4
  %p1 = getelementptr inbounds i32, ptr %p, i32 1
  store i32 %hi, ptr %p1, align 4
  %p2 = getelementptr inbounds i32, ptr %p, i32 2
  store i32 %a, ptr %p2, align 4
  ret void
}

define void @commute_umul_lohi(i32 %a, i32 %b, ptr %p) {
; CHECK-LABEL: commute_umul_lohi:
; CHECK-NOT: mov r{{[67]}},
; CHECK: mulu r6, r7, r[[HI:[0-9]+]]
; CHECK-NOT: mov r{{[67]}},
; CHECK: {{s?}}st.w r7, 0[{{ep|r8}}]
; CHECK: {{s?}}st.w r[[HI]], 4[{{ep|r8}}]
; CHECK: {{s?}}st.w r6, 8[{{ep|r8}}]
; CHECK: jmp [r31]
  %ea = zext i32 %a to i64
  %eb = zext i32 %b to i64
  %prod = mul i64 %ea, %eb
  %lo = trunc i64 %prod to i32
  %hi64 = lshr i64 %prod, 32
  %hi = trunc i64 %hi64 to i32
  store i32 %lo, ptr %p, align 4
  %p1 = getelementptr inbounds i32, ptr %p, i32 1
  store i32 %hi, ptr %p1, align 4
  %p2 = getelementptr inbounds i32, ptr %p, i32 2
  store i32 %a, ptr %p2, align 4
  ret void
}

define i32 @commute_mulhs(i32 %a, i32 %b) {
; CHECK-LABEL: commute_mulhs:
; CHECK-NOT: mov r
; CHECK: mul r6, r7, r10
; CHECK: add r6, r10
; CHECK: jmp [r31]
  %ea = sext i32 %a to i64
  %eb = sext i32 %b to i64
  %prod = mul i64 %ea, %eb
  %hi64 = lshr i64 %prod, 32
  %hi = trunc i64 %hi64 to i32
  %res = add i32 %hi, %a
  ret i32 %res
}

define i32 @commute_mulhu(i32 %a, i32 %b) {
; CHECK-LABEL: commute_mulhu:
; CHECK-NOT: mov r
; CHECK: mulu r6, r7, r10
; CHECK: add r6, r10
; CHECK: jmp [r31]
  %ea = zext i32 %a to i64
  %eb = zext i32 %b to i64
  %prod = mul i64 %ea, %eb
  %hi64 = lshr i64 %prod, 32
  %hi = trunc i64 %hi64 to i32
  %res = add i32 %hi, %a
  ret i32 %res
}

; MIR-LABEL: name: mir_satadd_commute
; MIR: %0:gpr = COPY $r6
; MIR-NEXT: %1:gpr = COPY $r7
; MIR-NEXT: %2:gpr = COPY %1
; MIR-NEXT: %2:gpr = SATADD16_rr %2, %0, implicit-def dead $psw
;
; MIR-LABEL: name: mir_sub_to_subr
; MIR: %0:gpr = COPY $r6
; MIR-NEXT: %1:gpr = COPY $r7
; MIR-NEXT: %2:gpr = COPY %1
; MIR-NEXT: %2:gpr = SUBR16_rr %2, %0, implicit-def dead $psw
;
; MIR-LABEL: name: mir_subr_to_sub
; MIR: %0:gpr = COPY $r6
; MIR-NEXT: %1:gpr = COPY $r7
; MIR-NEXT: %2:gpr = COPY %1
; MIR-NEXT: %2:gpr = SUB16_rr %2, %0, implicit-def dead $psw
;
; MIR-LABEL: name: mir_subr_physreg_not_commuted
; MIR: %0:gpr = COPY $r6
; MIR-NEXT: %1:gpr = COPY %0
; MIR-NEXT: %1:gpr = SUBR16_rr %1, $r0, implicit-def dead $psw
;
; MIR-LABEL: name: mir_satsub_not_commuted
; MIR: %0:gpr = COPY $r6
; MIR-NEXT: %1:gpr = COPY $r7
; MIR-NEXT: %2:gpr = COPY %0
; MIR-NEXT: %2:gpr = SATSUB16_rr %2, killed %1, implicit-def dead $psw
;
; MIR-LABEL: name: mir_mul32_rrr_commute
; MIR: %0:gpr = COPY $r6
; MIR-NEXT: %1:gpr = COPY $r7
; MIR-NEXT: %2:gpr = COPY %1
; MIR-NEXT: %2:gpr, early-clobber %3:gpr = MUL32_rrr %2, %0, implicit-def dead $psw
;
; MIR-LABEL: name: mir_mulu32_rrr_commute
; MIR: %0:gpr = COPY $r6
; MIR-NEXT: %1:gpr = COPY $r7
; MIR-NEXT: %2:gpr = COPY %1
; MIR-NEXT: %2:gpr, early-clobber %3:gpr = MULU32_rrr %2, %0, implicit-def dead $psw
