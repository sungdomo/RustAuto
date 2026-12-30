; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -verify-machineinstrs < %s | %FileCheck %s
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -disable-lsr -verify-machineinstrs < %s | %FileCheck %s --check-prefix=NOLSR
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -filetype=obj %s -o %t.o && %llvm-objdump -d %t.o | %FileCheck %s --check-prefix=OBJ
; RUN: python3 -c 'body = "    $r8 = LD32_w $r6, 0\n" * 16384; print("---\nname: runtime_top_two_block_up\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    liveins: $r6, $r7\n    $r8 = MOV16_ri 0\n  bb.1:\n    successors: %bb.3, %bb.2\n    liveins: $r6, $r7, $r8\n    CMP16_rr $r8, $r7, implicit-def $psw\n    BEQ16 %bb.3, implicit $psw\n  bb.2:\n    successors: %bb.1\n    liveins: $r6, $r7, $r8\n    $r9 = LD32_w $r6, 0\n    $r8 = ADD16_ri $r8, 1, implicit-def dead $psw\n    BR16 %bb.1\n  bb.3:\n    RET_LP implicit $r31\n...\n---\nname: runtime_top_two_block_down\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    liveins: $r6, $r7\n  bb.1:\n    successors: %bb.3, %bb.2\n    liveins: $r6, $r7\n    CMP16_ri $r7, 3, implicit-def $psw\n    BEQ16 %bb.3, implicit $psw\n  bb.2:\n    successors: %bb.1\n    liveins: $r6, $r7\n    $r9 = LD32_w $r6, 0\n    $r7 = ADD16_ri $r7, -1, implicit-def dead $psw\n    BR16 %bb.1\n  bb.3:\n    RET_LP implicit $r31\n...\n---\nname: runtime_end_modified_in_body\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    liveins: $r6, $r7\n    $r8 = MOV16_ri 0\n  bb.1:\n    successors: %bb.2, %bb.1\n    liveins: $r6, $r7, $r8\n    $r7 = LD32_w $r6, 0\n    $r8 = ADD16_ri $r8, 1, implicit-def dead $psw\n    CMP16_rr $r8, $r7, implicit-def $psw\n    BNE16 %bb.1, implicit $psw\n  bb.2:\n    RET_LP implicit $r31\n...\n---\nname: runtime_cnt_live_on_alt_succ\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    successors: %bb.2, %bb.1\n    liveins: $r6, $r7\n    $r8 = MOV16_ri 0\n    CMP16_ri $r7, 0, implicit-def $psw\n    BEQ16 %bb.2, implicit $psw\n  bb.1:\n    successors: %bb.3, %bb.1\n    liveins: $r6, $r7, $r8\n    $r9 = LD32_w $r6, 0\n    $r8 = ADD16_ri $r8, 1, implicit-def dead $psw\n    CMP16_rr $r8, $r7, implicit-def $psw\n    BNE16 %bb.1, implicit $psw\n    BR16 %bb.3\n  bb.2:\n    liveins: $r8\n    $r10 = MOV16_rr $r8\n    RET_LP implicit $r31, implicit $r10\n  bb.3:\n    RET_LP implicit $r31\n...\n---\nname: runtime_psw_read_after_inc_bottom\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    liveins: $r6, $r7\n    $r8 = MOV16_ri 0\n  bb.1:\n    successors: %bb.2, %bb.1\n    liveins: $r6, $r7, $r8\n    $r8 = ADD16_ri $r8, 1, implicit-def $psw\n    $r9 = SETF32 0, implicit $psw\n    ST32_w $r9, $r6, 0\n    CMP16_rr $r8, $r7, implicit-def $psw\n    BNE16 %bb.1, implicit $psw\n  bb.2:\n    RET_LP implicit $r31\n...\n---\nname: runtime_psw_read_after_inc_twoblock\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    liveins: $r6, $r7\n    $r8 = MOV16_ri 0\n  bb.1:\n    successors: %bb.3, %bb.2\n    liveins: $r6, $r7, $r8\n    CMP16_rr $r8, $r7, implicit-def $psw\n    BEQ16 %bb.3, implicit $psw\n  bb.2:\n    successors: %bb.1\n    liveins: $r6, $r7, $r8\n    $r8 = ADD16_ri $r8, 1, implicit-def $psw\n    $r9 = SETF32 0, implicit $psw\n    ST32_w $r9, $r6, 0\n    BR16 %bb.1\n  bb.3:\n    RET_LP implicit $r31\n...\n---\nname: runtime_oversized_bottom_up\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    liveins: $r6, $r7\n    $r9 = MOV16_ri 0\n  bb.1:\n    successors: %bb.2, %bb.1\n    liveins: $r6, $r7, $r9\n" + body + "    $r9 = ADD16_ri $r9, 1, implicit-def dead $psw\n    CMP16_rr $r9, $r7, implicit-def $psw\n    BNE16 %bb.1, implicit $psw\n  bb.2:\n    RET_LP implicit $r31\n...")' | %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -run-pass=rh850-compress-insts -verify-machineinstrs -x mir -o - | %FileCheck %s --check-prefix=MIR

; Verify RH850 LOOP32 lowering for:
;   1. Bottom-tested runtime count-up and count-down loops (zero, non-zero, and runtime bounds)
;   2. Guarded top-tested runtime loops (both 2-block and single-block)
;   3. 32-bit constant trip counts above 65535 (unguarded static path)
;   4. Safety refusals: live-out counter, modified EndReg, live on alternate preheader succ, and oversized loop body

; 1. Bottom-tested runtime count-up loop (i = 0 .. n).
define i32 @runtime_bottom_up(ptr %p, i32 %n) {
; CHECK-LABEL: runtime_bottom_up:
; CHECK: loop r{{[0-9]+}},
; CHECK-NOT: bne
; CHECK: jmp [r31]
; NOLSR-LABEL: runtime_bottom_up:
; NOLSR: mov r7, r{{[0-9]+}}
; NOLSR: loop r{{[0-9]+}},
; NOLSR-NOT: bne
; NOLSR: jmp [r31]
; OBJ-LABEL: <runtime_bottom_up>:
; OBJ: loop r{{[0-9]+}},
entry:
  br label %loop

loop:
  %i = phi i32 [ 0, %entry ], [ %next, %loop ]
  %ptr = phi ptr [ %p, %entry ], [ %ptr.next, %loop ]
  %acc = phi i32 [ 0, %entry ], [ %acc.next, %loop ]
  %v = load i32, ptr %ptr, align 4
  %acc.next = add i32 %acc, %v
  %ptr.next = getelementptr inbounds i32, ptr %ptr, i32 1
  %next = add i32 %i, 1
  %cond = icmp eq i32 %next, %n
  br i1 %cond, label %exit, label %loop

exit:
  ret i32 %acc.next
}

; 2. Bottom-tested runtime count-up loop with non-zero constant start (i = 2000 .. n).
define i32 @runtime_bottom_up_offset(ptr %p, i32 %n) {
; CHECK-LABEL: runtime_bottom_up_offset:
; CHECK: loop r{{[0-9]+}},
; CHECK-NOT: bne
; CHECK: jmp [r31]
; NOLSR-LABEL: runtime_bottom_up_offset:
; NOLSR: movea -2000, r7, r{{[0-9]+}}
; NOLSR: loop r{{[0-9]+}},
; NOLSR-NOT: bne
; NOLSR: jmp [r31]
entry:
  br label %loop

loop:
  %i = phi i32 [ 2000, %entry ], [ %next, %loop ]
  %ptr = phi ptr [ %p, %entry ], [ %ptr.next, %loop ]
  %acc = phi i32 [ 0, %entry ], [ %acc.next, %loop ]
  %v = load i32, ptr %ptr, align 4
  %acc.next = add i32 %acc, %v
  %ptr.next = getelementptr inbounds i32, ptr %ptr, i32 1
  %next = add i32 %i, 1
  %cond = icmp eq i32 %next, %n
  br i1 %cond, label %exit, label %loop

exit:
  ret i32 %acc.next
}

; 3. Bottom-tested runtime count-down loop to non-zero constant bound (cnt = n .. 3).
define i32 @runtime_bottom_down_nonzero(ptr %p, i32 %n) {
; CHECK-LABEL: runtime_bottom_down_nonzero:
; CHECK: loop r{{[0-9]+}},
; CHECK-NOT: bne
; CHECK: jmp [r31]
; NOLSR-LABEL: runtime_bottom_down_nonzero:
; NOLSR: movea -3, r7, r7
; NOLSR: loop r7,
; NOLSR-NOT: bne
; NOLSR: jmp [r31]
entry:
  br label %loop

loop:
  %cnt = phi i32 [ %n, %entry ], [ %next, %loop ]
  %ptr = phi ptr [ %p, %entry ], [ %ptr.next, %loop ]
  %acc = phi i32 [ 0, %entry ], [ %acc.next, %loop ]
  %v = load i32, ptr %ptr, align 4
  %acc.next = add i32 %acc, %v
  %ptr.next = getelementptr inbounds i32, ptr %ptr, i32 1
  %next = add i32 %cnt, -1
  %cond = icmp eq i32 %next, 3
  br i1 %cond, label %exit, label %loop

exit:
  ret i32 %acc.next
}

; 4. Bottom-tested runtime count-up loop with runtime start and runtime end (i = start .. end).
define i32 @runtime_bottom_up_range(ptr %p, i32 %start, i32 %end) {
; CHECK-LABEL: runtime_bottom_up_range:
; CHECK: loop r{{[0-9]+}},
; CHECK-NOT: bne
; CHECK: jmp [r31]
; NOLSR-LABEL: runtime_bottom_up_range:
; NOLSR: subr r8, r7
; NOLSR: loop r7,
; NOLSR-NOT: bne
; NOLSR: jmp [r31]
entry:
  br label %loop

loop:
  %i = phi i32 [ %start, %entry ], [ %next, %loop ]
  %ptr = phi ptr [ %p, %entry ], [ %ptr.next, %loop ]
  %acc = phi i32 [ 0, %entry ], [ %acc.next, %loop ]
  %v = load i32, ptr %ptr, align 4
  %acc.next = add i32 %acc, %v
  %ptr.next = getelementptr inbounds i32, ptr %ptr, i32 1
  %next = add i32 %i, 1
  %cond = icmp eq i32 %next, %end
  br i1 %cond, label %exit, label %loop

exit:
  ret i32 %acc.next
}

; 5. Guarded top-tested runtime count-up loop (while i != n; must preserve zero-trip check).
define i32 @runtime_top_guarded_up(ptr %p, i32 %n) minsize optsize {
; CHECK-LABEL: runtime_top_guarded_up:
; CHECK: cmp
; CHECK: be
; CHECK: loop r{{[0-9]+}},
; CHECK: jmp [r31]
; NOLSR-LABEL: runtime_top_guarded_up:
; NOLSR: cmp
; NOLSR: be
; NOLSR: loop r{{[0-9]+}},
; NOLSR: jmp [r31]
; OBJ-LABEL: <runtime_top_guarded_up>:
; OBJ: loop r{{[0-9]+}},
entry:
  br label %header

header:
  %i = phi i32 [ 0, %entry ], [ %next, %body ]
  %ptr = phi ptr [ %p, %entry ], [ %ptr.next, %body ]
  %acc = phi i32 [ 0, %entry ], [ %acc.next, %body ]
  %cmp = icmp eq i32 %i, %n
  br i1 %cmp, label %exit, label %body

body:
  %v = load i32, ptr %ptr, align 4
  %acc.next = add i32 %acc, %v
  %ptr.next = getelementptr inbounds i32, ptr %ptr, i32 1
  %next = add i32 %i, 1
  br label %header

exit:
  ret i32 %acc
}

; 6. 32-bit constant trip count above 65535 (100000 trips via MOV48_ri + unguarded LOOP32).
define i32 @const_trip_100000(ptr %p) minsize optsize {
; CHECK-LABEL: const_trip_100000:
; CHECK: mov 100000, r{{[0-9]+}}
; CHECK-NOT: cmp
; CHECK: loop r{{[0-9]+}},
; CHECK: jmp [r31]
; NOLSR-LABEL: const_trip_100000:
; NOLSR: mov 100000, r{{[0-9]+}}
; NOLSR-NOT: cmp
; NOLSR: loop r{{[0-9]+}},
; NOLSR: jmp [r31]
; OBJ-LABEL: <const_trip_100000>:
; OBJ: loop r{{[0-9]+}},
entry:
  br label %header

header:
  %i = phi i32 [ 0, %entry ], [ %next, %body ]
  %acc = phi i32 [ 0, %entry ], [ %acc.next, %body ]
  %cmp = icmp eq i32 %i, 200000
  br i1 %cmp, label %exit, label %body

body:
  %v = load volatile i32, ptr %p, align 4
  %acc.next = add i32 %acc, %v
  %next = add nuw nsw i32 %i, 2
  br label %header

exit:
  ret i32 %acc
}

; 7. Live-out counter must NOT be lowered when its final value differs from 0.
define i32 @liveout_counter_no_loop32(ptr %p, i32 %n) {
; CHECK-LABEL: liveout_counter_no_loop32:
; CHECK-NOT: loop r
; CHECK: jmp [r31]
; NOLSR-LABEL: liveout_counter_no_loop32:
; NOLSR-NOT: loop r
; NOLSR: jmp [r31]
entry:
  br label %loop

loop:
  %i = phi i32 [ 0, %entry ], [ %next, %loop ]
  %v = load volatile i32, ptr %p, align 4
  %next = add i32 %i, 1
  %cond = icmp eq i32 %next, %n
  br i1 %cond, label %exit, label %loop

exit:
  %res = add i32 %next, %v
  ret i32 %res
}

; MIR-LABEL: name: runtime_top_two_block_up
; MIR: $r8 = MOV16_rr $r7
; MIR-NEXT: CMP16_ri $r8, 0, implicit-def $psw
; MIR-NEXT: BEQ16 %bb.3, implicit $psw
; MIR: $r8 = LOOP32 $r8, %bb.2
;
; MIR-LABEL: name: runtime_top_two_block_down
; MIR: $r7 = MOVEA32_ri $r7, -3
; MIR-NEXT: CMP16_ri $r7, 0, implicit-def $psw
; MIR-NEXT: BEQ16 %bb.3, implicit $psw
; MIR: $r7 = LOOP32 $r7, %bb.2
;
; MIR-LABEL: name: runtime_end_modified_in_body
; MIR-NOT: LOOP32
; MIR: BNE16 %bb.1, implicit $psw
;
; MIR-LABEL: name: runtime_cnt_live_on_alt_succ
; MIR-NOT: LOOP32
; MIR: BNE16 %bb.1, implicit $psw
;
; MIR-LABEL: name: runtime_psw_read_after_inc_bottom
; MIR-NOT: LOOP32
; MIR: BNE16 %bb.1, implicit $psw
;
; MIR-LABEL: name: runtime_psw_read_after_inc_twoblock
; MIR-NOT: LOOP32
; MIR: BR16 %bb.1
;
; MIR-LABEL: name: runtime_oversized_bottom_up
; MIR: $r9 = MOV16_ri 0
; MIR-NOT: MOV16_rr
; MIR-NOT: LOOP32
; MIR: BNE16 %bb.1, implicit $psw
