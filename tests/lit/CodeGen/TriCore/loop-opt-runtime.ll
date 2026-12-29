; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -verify-machineinstrs < %s | %FileCheck %s
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -disable-lsr -verify-machineinstrs < %s | %FileCheck %s --check-prefix=NOLSR
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -filetype=obj %s -o %t.o && %llvm-objdump -d %t.o | %FileCheck %s --check-prefix=OBJ

@isr_len = global i32 0, align 4
@isr_sink = global i32 0, align 4
@isr_g0 = global i32 0, align 4
@isr_g1 = global i32 0, align 4
@isr_g2 = global i32 0, align 4
@isr_g3 = global i32 0, align 4

; 1. Runtime down-counting loop (Step == -1, bound 0).
define i32 @runtime_down_zero(ptr %p, i32 %n) {
; CHECK-LABEL: runtime_down_zero:
; CHECK: mov.a [[LREG:a[0-9]+]], d{{[0-9]+}}
; CHECK: add.a [[LREG]], -1
; CHECK: loop [[LREG]],
; CHECK-NOT: jne
; CHECK: ret
; OBJ-LABEL: <runtime_down_zero>:
; OBJ: fc {{[0-9a-f][0-9a-f]}} {{.*}}loop a{{[0-9]+}},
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
  %cond = icmp eq i32 %next, 0
  br i1 %cond, label %exit, label %loop

exit:
  ret i32 %acc.next
}

; 2. Runtime zero-based up-counting loop with post-increment composition.
define i32 @runtime_up_dot(ptr %a, ptr %b, i32 %n) {
; CHECK-LABEL: runtime_up_dot:
; CHECK: mov.a [[LREG:a[0-9]+]], d{{[0-9]+}}
; CHECK: add.a [[LREG]], -1
; CHECK: loop [[LREG]],
; CHECK-NOT: jne
; CHECK: ret
; NOLSR-LABEL: runtime_up_dot:
; NOLSR: mov.a [[LREG:a[0-9]+]], d4
; NOLSR-NEXT: add.a [[LREG]], -1
; NOLSR: ld.w d{{[0-9]+}}, [a{{[0-9]+}}+]
; NOLSR: ld.w d{{[0-9]+}}, [a{{[0-9]+}}+]
; NOLSR: loop [[LREG]],
; NOLSR-NOT: jne
; NOLSR: ret
; OBJ-LABEL: <runtime_up_dot>:
; OBJ: fc {{[0-9a-f][0-9a-f]}} {{.*}}loop a{{[0-9]+}},
entry:
  br label %loop

loop:
  %i = phi i32 [ 0, %entry ], [ %next, %loop ]
  %acc = phi i32 [ 0, %entry ], [ %acc.next, %loop ]
  %pa = getelementptr inbounds i32, ptr %a, i32 %i
  %pb = getelementptr inbounds i32, ptr %b, i32 %i
  %va = load i32, ptr %pa, align 4
  %vb = load i32, ptr %pb, align 4
  %prod = mul i32 %va, %vb
  %acc.next = add i32 %acc, %prod
  %next = add i32 %i, 1
  %cond = icmp eq i32 %next, %n
  br i1 %cond, label %exit, label %loop

exit:
  ret i32 %acc.next
}

; 3. Runtime down-counting loop with small non-zero bound offset (simm4: -(3+1) = -4).
define i32 @runtime_down_offset_small(ptr %p, i32 %n) {
; CHECK-LABEL: runtime_down_offset_small:
; CHECK: mov.a [[LREG:a[0-9]+]], d{{[0-9]+}}
; CHECK: add.a [[LREG]], -1
; CHECK: loop [[LREG]],
; CHECK-NOT: jne
; CHECK: ret
; NOLSR-LABEL: runtime_down_offset_small:
; NOLSR: mov.a [[LREG:a[0-9]+]], d{{[0-9]+}}
; NOLSR: add.a [[LREG]], -4
; NOLSR: loop [[LREG]],
; NOLSR-NOT: jne
; NOLSR: ret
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

; 4. Runtime up-counting loop with larger non-zero start offset (LEA32_bol: -(2000+1) = -2001).
define i32 @runtime_up_offset_bol(ptr %p, i32 %n) {
; CHECK-LABEL: runtime_up_offset_bol:
; CHECK: mov.a [[LREG:a[0-9]+]], d{{[0-9]+}}
; CHECK: add.a [[LREG]], -1
; CHECK: loop [[LREG]],
; CHECK-NOT: jne
; CHECK: ret
; NOLSR-LABEL: runtime_up_offset_bol:
; NOLSR: mov.a [[LREG:a[0-9]+]], d4
; NOLSR-NEXT: lea [[LREG]], {{\[}}[[LREG]]{{\]}}-2001
; NOLSR: ld.w d{{[0-9]+}}, [a{{[0-9]+}}+]
; NOLSR: loop [[LREG]],
; NOLSR-NOT: jne
; NOLSR: ret
entry:
  br label %loop

loop:
  %i = phi i32 [ 2000, %entry ], [ %next, %loop ]
  %acc = phi i32 [ 0, %entry ], [ %acc.next, %loop ]
  %gep = getelementptr inbounds i32, ptr %p, i32 %i
  %v = load i32, ptr %gep, align 4
  %acc.next = add i32 %acc, %v
  %next = add i32 %i, 1
  %cond = icmp eq i32 %next, %n
  br i1 %cond, label %exit, label %loop

exit:
  ret i32 %acc.next
}

; 5. Constant trip count > 32768 (100000 -> 99999 = (2 << 16) - 31073).
define i32 @const_trip_100000(ptr %p) {
; CHECK-LABEL: const_trip_100000:
; CHECK: movh.a [[LREG:a[0-9]+]], 2
; CHECK: lea [[LREG]], {{\[}}[[LREG]]{{\]}}-31073
; CHECK: ld.w d{{[0-9]+}}, [a{{[0-9]+}}+]
; CHECK: loop [[LREG]],
; CHECK-NOT: jne
; CHECK: ret
; OBJ-LABEL: <const_trip_100000>:
; OBJ: fc {{[0-9a-f][0-9a-f]}} {{.*}}loop a{{[0-9]+}},
entry:
  br label %loop

loop:
  %i = phi i32 [ 0, %entry ], [ %next, %loop ]
  %acc = phi i32 [ 0, %entry ], [ %acc.next, %loop ]
  %gep = getelementptr inbounds i32, ptr %p, i32 %i
  %v = load i32, ptr %gep, align 4
  %acc.next = add i32 %acc, %v
  %next = add i32 %i, 1
  %cond = icmp eq i32 %next, 100000
  br i1 %cond, label %exit, label %loop

exit:
  ret i32 %acc.next
}

; 6. Fast interrupt handler: must only allocate upper-context a12..a15 (no svlcx/rslcx, no a2/a4..a7).
define void @fast_isr_runtime_loop() "interrupt"="isr" {
; CHECK-LABEL: fast_isr_runtime_loop:
; CHECK-NOT: svlcx
; CHECK-NOT: rslcx
; CHECK: mov.a [[LREG:a1[2-5]]], d{{[0-9]+}}
; CHECK: add.a [[LREG]], -1
; CHECK: loop [[LREG]],
; CHECK-NOT: rslcx
; CHECK: rfe
entry:
  %n = load volatile i32, ptr @isr_len, align 4
  br label %loop

loop:
  %cnt = phi i32 [ %n, %entry ], [ %next, %loop ]
  %acc = phi i32 [ 0, %entry ], [ %acc.next, %loop ]
  %v = load volatile i32, ptr @isr_sink, align 4
  %acc.next = add i32 %acc, %v
  %next = add i32 %cnt, -1
  %cond = icmp eq i32 %next, 0
  br i1 %cond, label %exit, label %loop

exit:
  store volatile i32 %acc.next, ptr @isr_sink, align 4
  ret void
}

; 7. Register exhaustion fallback in fast ISR: all 4 upper-context address
;    registers (a12..a15) are occupied across the loop, so pickFreeAddrReg
;    must refuse lower-context registers and fall back cleanly to scalar latch.
define void @fast_isr_addr_exhaustion() "interrupt"="isr" {
; CHECK-LABEL: fast_isr_addr_exhaustion:
; CHECK-NOT: svlcx
; CHECK-NOT: rslcx
; CHECK-NOT: loop a
; CHECK: add d{{[0-9]+}}, -1
; CHECK: jnz d{{[0-9]+}},
; CHECK: rfe
entry:
  %n = load volatile i32, ptr @isr_len, align 4
  br label %loop

loop:
  %cnt = phi i32 [ %n, %entry ], [ %next, %loop ]
  %v0 = load volatile i32, ptr @isr_g0, align 4
  %v1 = load volatile i32, ptr @isr_g1, align 4
  %v2 = load volatile i32, ptr @isr_g2, align 4
  %v3 = load volatile i32, ptr @isr_g3, align 4
  %s0 = add i32 %v0, %v1
  %s1 = add i32 %v2, %v3
  %s2 = add i32 %s0, %s1
  store volatile i32 %s2, ptr @isr_g0, align 4
  %next = add i32 %cnt, -1
  %cond = icmp eq i32 %next, 0
  br i1 %cond, label %exit, label %loop

exit:
  ret void
}

; 8. optsize (-Os) runtime loop lowers to hardware loop with LOOP16 compression.
define i32 @runtime_down_optsize(ptr %p, i32 %n) optsize {
; CHECK-LABEL: runtime_down_optsize:
; CHECK: mov.a [[LREG:a[0-9]+]], d{{[0-9]+}}
; CHECK: add.a [[LREG]], -1
; CHECK: loop [[LREG]],
; CHECK-NOT: jne
; CHECK: ret
; OBJ-LABEL: <runtime_down_optsize>:
; OBJ: fc {{[0-9a-f][0-9a-f]}} {{.*}}loop a{{[0-9]+}},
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
  %cond = icmp eq i32 %next, 0
  br i1 %cond, label %exit, label %loop

exit:
  ret i32 %acc.next
}

; 9. minsize (-Oz) runtime loop lowers to hardware loop with LOOP16 compression.
define i32 @runtime_down_minsize(ptr %p, i32 %n) optsize minsize {
; CHECK-LABEL: runtime_down_minsize:
; CHECK: mov.a [[LREG:a[0-9]+]], d{{[0-9]+}}
; CHECK: add.a [[LREG]], -1
; CHECK: loop [[LREG]],
; CHECK-NOT: jne
; CHECK: ret
; OBJ-LABEL: <runtime_down_minsize>:
; OBJ: fc {{[0-9a-f][0-9a-f]}} {{.*}}loop a{{[0-9]+}},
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
  %cond = icmp eq i32 %next, 0
  br i1 %cond, label %exit, label %loop

exit:
  ret i32 %acc.next
}
