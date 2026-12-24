; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -filetype=asm %s -o - | %FileCheck %s

define i32 @test_extru(i32 %x) {
; CHECK-LABEL: test_extru:
; CHECK: extr.u d2, d4, 18, 10
  %s = lshr i32 %x, 18
  %m = and i32 %s, 1023
  ret i32 %m
}

define i32 @test_alu_imm(i32 %x) {
; CHECK-LABEL: test_alu_imm:
; CHECK: and d{{[0-9]+}}, d4, 7
; CHECK: sh d{{[0-9]+}}, d{{[0-9]+}}, 3
  %a = and i32 %x, 7
  %b = shl i32 %a, 3
  ret i32 %b
}

define i32 @test_br_imm(i32 %n) {
; CHECK-LABEL: test_br_imm:
; CHECK: jeq d4, 0,
  %c = icmp eq i32 %n, 0
  br i1 %c, label %zero, label %nz
zero:
  ret i32 1
nz:
  %r = add i32 %n, 5
  ret i32 %r
}

define i32 @test_indexed_load(ptr %base, i32 %i) {
; CHECK-LABEL: test_indexed_load:
; CHECK: addsc.a a{{[0-9]+}}, a{{[0-9]+}}, d{{[0-9]+}}, 2
; CHECK: ld.w d2, [a{{[0-9]+}}]
  %p = getelementptr inbounds i32, ptr %base, i32 %i
  %v = load i32, ptr %p, align 4
  ret i32 %v
}
