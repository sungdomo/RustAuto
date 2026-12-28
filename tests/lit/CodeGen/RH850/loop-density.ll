; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 < %s | %FileCheck %s
; RUN: python3 -c 'body = "    $r8 = LD32_w $r6, 0\n" * 16384; print("---\nname: oversized_two_block\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    liveins: $r6\n    $r7 = MOVEA32_ri $r0, 16\n  bb.1:\n    successors: %bb.3, %bb.2\n    liveins: $r6, $r7\n    CMP16_ri $r7, 0, implicit-def $psw\n    BEQ16 %bb.3, implicit $psw\n  bb.2:\n    successors: %bb.1\n    liveins: $r6, $r7\n" + body + "    $r7 = ADD16_ri $r7, -2, implicit-def dead $psw\n    BR16 %bb.1\n  bb.3:\n    RET_LP implicit $r31\n...\n---\nname: oversized_countdown\ntracksRegLiveness: true\nbody: |\n  bb.0:\n    liveins: $r6\n    $r7 = MOVEA32_ri $r0, 16\n  bb.1:\n    successors: %bb.2, %bb.1\n    liveins: $r6, $r7\n" + body + "    $r7 = ADD16_ri $r7, -1, implicit-def dead $psw\n    CMP16_ri $r7, 0, implicit-def $psw\n    BNE16 %bb.1, implicit $psw\n  bb.2:\n    RET_LP implicit $r31\n...")' | %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -run-pass=rh850-compress-insts -x mir -o - | %FileCheck %s --check-prefix=OVERSIZED

; Verify:
;   1. RH850 `loop rN, .LBB...` lowering on bottom-tested, two-block top-tested,
;      and single-block top-tested counted loops
;   2. 16-bit `mov` compression for small constants
;   3. Loops exceeding 65520 bytes do not emit `LOOP32` or mutate the preheader

declare void @sink(i32)

define i32 @sum16(ptr %p) {
; CHECK-LABEL: sum16:
; CHECK: loop r{{[0-9]+}},
entry:
  br label %loop

loop:
  %i = phi i32 [ 0, %entry ], [ %next, %loop ]
  %acc = phi i32 [ 0, %entry ], [ %acc.next, %loop ]
  %v = load volatile i32, ptr %p, align 4
  %acc.next = add i32 %acc, %v
  %next = add nuw nsw i32 %i, 1
  %cond = icmp eq i32 %next, 16
  br i1 %cond, label %exit, label %loop

exit:
  ret i32 %acc.next
}

define i32 @sum_two_block_top(ptr %p) minsize optsize {
; CHECK-LABEL: sum_two_block_top:
; CHECK: mov 8, r{{[0-9]+}}
; CHECK-NOT: cmp
; CHECK: loop r{{[0-9]+}},
entry:
  br label %header

header:
  %i = phi i32 [ 0, %entry ], [ %next, %body ]
  %acc = phi i32 [ 0, %entry ], [ %acc.next, %body ]
  %cmp = icmp eq i32 %i, 16
  br i1 %cmp, label %exit, label %body

body:
  %v = load volatile i32, ptr %p, align 4
  %acc.next = add i32 %acc, %v
  %next = add nuw nsw i32 %i, 2
  br label %header

exit:
  ret i32 %acc
}

define i32 @sum_single_block_top(ptr %p) {
; CHECK-LABEL: sum_single_block_top:
; CHECK: movea 100, r0, r{{[0-9]+}}
; CHECK: loop r{{[0-9]+}},
entry:
  br label %header

header:
  %i = phi i32 [ 0, %entry ], [ %next, %body ]
  %acc = phi i32 [ 0, %entry ], [ %acc.next, %body ]
  %cmp = icmp eq i32 %i, 100
  br i1 %cmp, label %exit, label %body

body:
  %v = load volatile i32, ptr %p, align 4
  %acc.next = add i32 %acc, %v
  %next = add nuw nsw i32 %i, 1
  br label %header

exit:
  ret i32 %acc
}

define void @small_const() {
; CHECK-LABEL: small_const:
; CHECK: mov 7, r6
; CHECK-NOT: movea 7, r0, r6
entry:
  call void @sink(i32 7)
  ret void
}

; OVERSIZED-LABEL: name: oversized_two_block
; OVERSIZED: $r7 = MOVEA32_ri $r0, 16
; OVERSIZED-NOT: $r7 = MOV16_ri 8
; OVERSIZED: CMP16_ri $r7, 0, implicit-def $psw
; OVERSIZED: BEQ16 %bb.3, implicit $psw
; OVERSIZED-NOT: LOOP32
; OVERSIZED: BR16 %bb.1
;
; OVERSIZED-LABEL: name: oversized_countdown
; OVERSIZED: $r7 = ADD16_ri $r7, -1, implicit-def dead $psw
; OVERSIZED: CMP16_ri $r7, 0, implicit-def $psw
; OVERSIZED-NOT: LOOP32
; OVERSIZED: BNE16 %bb.1, implicit $psw
