; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -filetype=asm %s -o - | %FileCheck %s --check-prefix=QUICK
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -mattr=+fixed-div -O2 -filetype=asm %s -o - | %FileCheck %s --check-prefix=FIXED

define i32 @sdivrem_add(i32 %a, i32 %b) {
; QUICK-LABEL: sdivrem_add:
; QUICK: divq r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; QUICK-NOT: divq
; QUICK: jmp [r31]
; FIXED-LABEL: sdivrem_add:
; FIXED: div r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; FIXED-NOT: div
; FIXED: jmp [r31]
  %q = sdiv i32 %a, %b
  %r = srem i32 %a, %b
  %sum = add i32 %q, %r
  ret i32 %sum
}

define i32 @udivrem_add(i32 %a, i32 %b) {
; QUICK-LABEL: udivrem_add:
; QUICK: divqu r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; QUICK-NOT: divqu
; QUICK: jmp [r31]
; FIXED-LABEL: udivrem_add:
; FIXED: divu r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; FIXED-NOT: divu
; FIXED: jmp [r31]
  %q = udiv i32 %a, %b
  %r = urem i32 %a, %b
  %sum = add i32 %q, %r
  ret i32 %sum
}

define void @sdivrem_store(i32 %a, i32 %b, ptr %qout, ptr %rout) {
; QUICK-LABEL: sdivrem_store:
; QUICK: divq r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; QUICK-NOT: divq
; QUICK: jmp [r31]
; FIXED-LABEL: sdivrem_store:
; FIXED: div r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; FIXED-NOT: div
; FIXED: jmp [r31]
  %q = sdiv i32 %a, %b
  %r = srem i32 %a, %b
  store i32 %q, ptr %qout, align 4
  store i32 %r, ptr %rout, align 4
  ret void
}

define void @udivrem_store(i32 %a, i32 %b, ptr %qout, ptr %rout) {
; QUICK-LABEL: udivrem_store:
; QUICK: divqu r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; QUICK-NOT: divqu
; QUICK: jmp [r31]
; FIXED-LABEL: udivrem_store:
; FIXED: divu r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; FIXED-NOT: divu
; FIXED: jmp [r31]
  %q = udiv i32 %a, %b
  %r = urem i32 %a, %b
  store i32 %q, ptr %qout, align 4
  store i32 %r, ptr %rout, align 4
  ret void
}

define i32 @sdivrem_reuse_inputs(i32 %a, i32 %b) {
; QUICK-LABEL: sdivrem_reuse_inputs:
; QUICK: divq r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; QUICK-NOT: divq
; QUICK: jmp [r31]
; FIXED-LABEL: sdivrem_reuse_inputs:
; FIXED: div r{{[0-9]+}}, r{{[0-9]+}}, r{{[0-9]+}}
; FIXED-NOT: div
; FIXED: jmp [r31]
  %q = sdiv i32 %a, %b
  %r = srem i32 %a, %b
  %s1 = add i32 %q, %r
  %s2 = add i32 %s1, %a
  %s3 = add i32 %s2, %b
  ret i32 %s3
}
