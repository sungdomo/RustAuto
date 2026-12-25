; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s --check-prefixes=CHECK,TC37X
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -verify-machineinstrs -filetype=asm %s -o - | %FileCheck %s --check-prefixes=CHECK,TC49X

define void @test_i64_input(ptr %addr, i64 %pair) {
; CHECK-LABEL: test_i64_input:
; CHECK: ldmst [a{{[0-9]+}}]0, e{{0|2|4|6|8|10|12|14}}
; CHECK: ret
  call void asm sideeffect "ldmst [$0]0, $1", "a,e,~{memory}"(ptr %addr, i64 %pair)
  ret void
}

define i64 @test_i64_output(i32 %val) {
; CHECK-LABEL: test_i64_output:
; CHECK: imask e{{0|2|4|6|8|10|12|14}}, d{{[0-9]+}}, 4, 8
; CHECK: ret
  %res = call i64 asm sideeffect "imask $0, $1, 4, 8", "=e,d"(i32 %val)
  ret i64 %res
}

define i32 @test_i64_readwrite_cmpswap(ptr %addr, i32 %val, i32 %cmp) {
; CHECK-LABEL: test_i64_readwrite_cmpswap:
; CHECK: cmpswap.w [a{{[0-9]+}}]0, e{{0|2|4|6|8|10|12|14}}
; CHECK: ret
  %hi = zext i32 %cmp to i64
  %sh = shl nuw i64 %hi, 32
  %lo = zext i32 %val to i64
  %pair = or i64 %sh, %lo
  %out = call i64 asm sideeffect "cmpswap.w [$1]0, $0", "=e,a,0,~{memory}"(ptr %addr, i64 %pair)
  %ret = trunc i64 %out to i32
  ret i32 %ret
}

define i64 @test_i64_readwrite_full(ptr %addr, i64 %pair) {
; CHECK-LABEL: test_i64_readwrite_full:
; CHECK: swapmsk.w [a{{[0-9]+}}]0, e{{0|2|4|6|8|10|12|14}}
; CHECK: ret
  %out = call i64 asm sideeffect "swapmsk.w [$1]0, $0", "=e,a,0,~{memory}"(ptr %addr, i64 %pair)
  ret i64 %out
}

define void @test_i64_earlyclobber(ptr %addr, i32 %val) {
; CHECK-LABEL: test_i64_earlyclobber:
; CHECK: imask e[[REG:0|2|4|6|8|10|12|14]], d{{[0-9]+}}, 4, 8
; CHECK: ldmst [a{{[0-9]+}}]0, e[[REG]]
; CHECK: ret
  %tmp = call i64 asm sideeffect "imask $0, $1, $2, $3\0A\09ldmst [$4]0, $0", "=&e,d,i,i,a,~{memory}"(i32 %val, i32 4, i32 8, ptr %addr)
  ret void
}

define i64 @test_i64_tied_two_ops(i64 %a, i64 %b) {
; CHECK-LABEL: test_i64_tied_two_ops:
; CHECK: # tied e{{0|2|4|6|8|10|12|14}}, e{{0|2|4|6|8|10|12|14}}
; CHECK: ret
  %out = call i64 asm sideeffect "# tied $0, $1", "=e,e,0"(i64 %b, i64 %a)
  ret i64 %out
}

define double @test_f64_input_output(double %x) {
; CHECK-LABEL: test_f64_input_output:
; CHECK: # f64 e{{0|2|4|6|8|10|12|14}}, e{{0|2|4|6|8|10|12|14}}
; CHECK: ret
  %out = call double asm sideeffect "# f64 $0, $1", "=e,e"(double %x)
  ret double %out
}

define double @test_f64_readwrite(double %x) {
; CHECK-LABEL: test_f64_readwrite:
; CHECK: # f64 rw e{{0|2|4|6|8|10|12|14}}
; CHECK: ret
  %out = call double asm sideeffect "# f64 rw $0", "=e,0"(double %x)
  ret double %out
}

define double @test_f64_dfpu_add(double %x, double %y) {
; CHECK-LABEL: test_f64_dfpu_add:
; TC49X: add.df e{{0|2|4|6|8|10|12|14}}, e{{0|2|4|6|8|10|12|14}}, e{{0|2|4|6|8|10|12|14}}
; TC37X: call __adddf3
; CHECK: ret
  %sum = fadd double %x, %y
  ret double %sum
}

define i64 @test_normal_i64_add_unchanged(i64 %a, i64 %b) {
; CHECK-LABEL: test_normal_i64_add_unchanged:
; CHECK: addx d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK: addc d{{[0-9]+}}, d{{[0-9]+}}, d{{[0-9]+}}
; CHECK: ret
  %sum = add i64 %a, %b
  ret i64 %sum
}

declare void @ext_clobber()

define i64 @test_extreg_spill_size(i64 %a) {
; CHECK-LABEL: test_extreg_spill_size:
; CHECK-NOT: # 1-byte Folded Spill
; CHECK-NOT: # 1-byte Folded Reload
; CHECK: st.d [a10]{{[0-9]+}}, e{{0|2|4|6|8|10|12|14}} # 8-byte Folded Spill
; CHECK: call ext_clobber
; CHECK: ld.d e{{0|2|4|6|8|10|12|14}}, [a10]{{[0-9]+}} # 8-byte Folded Reload
; CHECK: ret
  %v0 = call i64 asm sideeffect "# def0 $0", "=e,e"(i64 %a)
  %v1 = call i64 asm sideeffect "# def1 $0", "=e,e"(i64 %v0)
  %v2 = call i64 asm sideeffect "# def2 $0", "=e,e"(i64 %v1)
  %v3 = call i64 asm sideeffect "# def3 $0", "=e,e"(i64 %v2)
  %v4 = call i64 asm sideeffect "# def4 $0", "=e,e"(i64 %v3)
  call void @ext_clobber()
  %r = call i64 asm sideeffect "# use $0, $1, $2, $3, $4, $5", "=e,e,e,e,e,e"(i64 %v0, i64 %v1, i64 %v2, i64 %v3, i64 %v4)
  ret i64 %r
}
