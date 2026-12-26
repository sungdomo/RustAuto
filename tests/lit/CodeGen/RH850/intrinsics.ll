; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 < %s | %FileCheck %s

declare void @llvm.rh850.set1(ptr, i32)
declare void @llvm.rh850.clr1(ptr, i32)
declare void @llvm.rh850.not1(ptr, i32)
declare i32 @llvm.rh850.tst1(ptr, i32)
declare i32 @llvm.rh850.caxi(ptr, i32, i32)
declare i32 @llvm.rh850.ldlw(ptr)
declare i32 @llvm.rh850.stcw(ptr, i32)
declare i32 @llvm.rh850.stsr(i32, i32)
declare void @llvm.rh850.ldsr(i32, i32, i32)
declare void @llvm.rh850.di()
declare void @llvm.rh850.ei()
declare void @llvm.rh850.synci()
declare void @llvm.rh850.syncm()
declare void @llvm.rh850.syncp()
declare void @llvm.rh850.synce()
declare void @llvm.rh850.cll()
declare void @llvm.rh850.nop()
declare void @llvm.rh850.halt()
declare void @llvm.rh850.snooze()
declare i32 @llvm.rh850.bsw(i32)
declare i32 @llvm.rh850.bsh(i32)
declare i32 @llvm.rh850.hsw(i32)
declare i32 @llvm.rh850.hsh(i32)
declare i32 @llvm.rh850.sch0r(i32)
declare i32 @llvm.rh850.sch1r(i32)
declare i32 @llvm.rh850.sch0l(i32)
declare i32 @llvm.rh850.sch1l(i32)
declare i32 @llvm.rh850.satadd(i32, i32)
declare i32 @llvm.rh850.satsub(i32, i32)

; CHECK-LABEL: test_bitops:
; CHECK: set1 3, 0[r6]
; CHECK: clr1 5, 0[r6]
; CHECK: not1 1, 0[r6]
; CHECK: tst1 7, 0[r6]
; CHECK: setf nz, r10
define i32 @test_bitops(ptr %p) {
  call void @llvm.rh850.set1(ptr %p, i32 3)
  call void @llvm.rh850.clr1(ptr %p, i32 5)
  call void @llvm.rh850.not1(ptr %p, i32 1)
  %t = call i32 @llvm.rh850.tst1(ptr %p, i32 7)
  ret i32 %t
}

; CHECK-LABEL: test_atomics:
; CHECK: caxi [r6], r7, r8
; CHECK: ldl.w [r6],
; CHECK: stc.w {{r[0-9]+}}, [r6]
define i32 @test_atomics(ptr %p, i32 %cmp, i32 %newv) {
  %old = call i32 @llvm.rh850.caxi(ptr %p, i32 %cmp, i32 %newv)
  %l = call i32 @llvm.rh850.ldlw(ptr %p)
  %s = call i32 @llvm.rh850.stcw(ptr %p, i32 %l)
  %r = add i32 %old, %s
  ret i32 %r
}

; CHECK-LABEL: test_sys:
; CHECK: stsr 5, r{{[0-9]+}}, 0
; CHECK: ldsr r{{[0-9]+}}, 5, 0
; CHECK: di
; CHECK: ei
; CHECK: synci
; CHECK: syncm
; CHECK: syncp
; CHECK: synce
; CHECK: cll
; CHECK: nop
; CHECK: halt
; CHECK: snooze
define i32 @test_sys(i32 %v) {
  %psw = call i32 @llvm.rh850.stsr(i32 5, i32 0)
  call void @llvm.rh850.ldsr(i32 %v, i32 5, i32 0)
  call void @llvm.rh850.di()
  call void @llvm.rh850.ei()
  call void @llvm.rh850.synci()
  call void @llvm.rh850.syncm()
  call void @llvm.rh850.syncp()
  call void @llvm.rh850.synce()
  call void @llvm.rh850.cll()
  call void @llvm.rh850.nop()
  call void @llvm.rh850.halt()
  call void @llvm.rh850.snooze()
  ret i32 %psw
}

; CHECK-LABEL: test_pure:
; CHECK: bsw
; CHECK: bsh
; CHECK: hsw
; CHECK: hsh
; CHECK: sch0r
; CHECK: sch1r
; CHECK: sch0l
; CHECK: sch1l
; CHECK: satadd
; CHECK: satsub
define i32 @test_pure(i32 %a, i32 %b) {
  %r0 = call i32 @llvm.rh850.bsw(i32 %a)
  %r1 = call i32 @llvm.rh850.bsh(i32 %r0)
  %r2 = call i32 @llvm.rh850.hsw(i32 %r1)
  %r3 = call i32 @llvm.rh850.hsh(i32 %r2)
  %r4 = call i32 @llvm.rh850.sch0r(i32 %r3)
  %r5 = call i32 @llvm.rh850.sch1r(i32 %r4)
  %r6 = call i32 @llvm.rh850.sch0l(i32 %r5)
  %r7 = call i32 @llvm.rh850.sch1l(i32 %r6)
  %r8 = call i32 @llvm.rh850.satadd(i32 %r7, i32 %b)
  %r9 = call i32 @llvm.rh850.satsub(i32 %r8, i32 %a)
  ret i32 %r9
}
