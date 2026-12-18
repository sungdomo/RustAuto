target datalayout = "e-m:e-p:32:32-i64:32-n32-S64"
target triple = "tricore-unknown-none-eabi"

define i32 @ret_five() {
entry:
  ret i32 5
}

define i32 @add_two(i32 %a, i32 %b) {
entry:
  %sum = add i32 %a, %b
  ret i32 %sum
}

define i32 @sub_two(i32 %a, i32 %b) {
entry:
  %diff = sub i32 %a, %b
  ret i32 %diff
}
