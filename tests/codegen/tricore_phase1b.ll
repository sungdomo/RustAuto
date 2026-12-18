target datalayout = "e-m:e-p:32:32-i64:32-n32-S64"
target triple = "tricore-unknown-none-eabi"

declare i32 @ext_helper(i32)

define i32 @sum_to_5() {
entry:
  br label %loop

loop:
  %i = phi i32 [ 1, %entry ], [ %i.next, %loop ]
  %acc = phi i32 [ 0, %entry ], [ %acc.next, %loop ]
  %acc.next = add i32 %acc, %i
  %i.next = add i32 %i, 1
  %cond = icmp sle i32 %i.next, 5
  br i1 %cond, label %loop, label %exit

exit:
  ret i32 %acc.next
}

define i32 @mmio_rw(ptr %addr, i32 %val) {
entry:
  store volatile i32 %val, ptr %addr, align 4
  %out = load volatile i32, ptr %addr, align 4
  ret i32 %out
}

define i32 @mix_ops(i32 %a, i32 %b) {
entry:
  %m = mul i32 %a, %b
  %x = xor i32 %m, 305419896
  %s1 = shl i32 %x, 2
  %s2 = lshr i32 %x, 3
  %s3 = ashr i32 %x, 1
  %r1 = xor i32 %s1, %s2
  %r2 = xor i32 %r1, %s3
  ret i32 %r2
}

define i32 @call_ext(i32 %x) {
entry:
  %y = add i32 %x, 1
  %r = call i32 @ext_helper(i32 %y)
  ret i32 %r
}
