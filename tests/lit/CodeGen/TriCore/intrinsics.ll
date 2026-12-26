; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 < %s | %FileCheck %s

declare i32 @llvm.tricore.clo(i32)
declare i32 @llvm.tricore.cls(i32)
declare i32 @llvm.tricore.clz(i32)
declare i32 @llvm.tricore.absdif(i32, i32)
declare i32 @llvm.tricore.abss(i32)
declare i32 @llvm.tricore.abs(i32)
declare i32 @llvm.tricore.parity(i32)
declare i32 @llvm.tricore.min(i32, i32)
declare i32 @llvm.tricore.max(i32, i32)
declare i32 @llvm.tricore.minu(i32, i32)
declare i32 @llvm.tricore.maxu(i32, i32)
declare i32 @llvm.tricore.satb(i32)
declare i32 @llvm.tricore.satbu(i32)
declare i32 @llvm.tricore.sath(i32)
declare i32 @llvm.tricore.sathu(i32)
declare i32 @llvm.tricore.crc32(i32, i32)
declare i32 @llvm.tricore.extru(i32, i32, i32)
declare i32 @llvm.tricore.extr(i32, i32, i32)
declare i32 @llvm.tricore.ins(i32, i32, i32, i32)
declare i32 @llvm.tricore.insn(i32, i32, i32, i32)
declare i32 @llvm.tricore.mfcr(i32)
declare void @llvm.tricore.mtcr(i32, i32)
declare void @llvm.tricore.isync()
declare void @llvm.tricore.dsync()
declare void @llvm.tricore.lsync()
declare void @llvm.tricore.nop()
declare void @llvm.tricore.wait()
declare void @llvm.tricore.debug()
declare void @llvm.tricore.disable()
declare void @llvm.tricore.enable()
declare i32 @llvm.tricore.disable.and.save()
declare void @llvm.tricore.restore(i32)
declare void @llvm.tricore.svlcx()
declare void @llvm.tricore.rslcx()
declare void @llvm.tricore.bisr(i32)
declare void @llvm.tricore.syscall(i32)
declare void @llvm.tricore.ldmst(ptr, i32, i32)
declare i32 @llvm.tricore.swap(ptr, i32)
declare i32 @llvm.tricore.cmpswap(ptr, i32, i32)
declare i32 @llvm.tricore.swapmskw(ptr, i32, i32)

; CHECK-LABEL: test_math_bit:
; CHECK: clo
; CHECK: cls
; CHECK: clz
; CHECK: absdif
; CHECK: abss
; CHECK: abs
; CHECK: parity
; CHECK: min
; CHECK: max
; CHECK: min.u
; CHECK: max.u
; CHECK: sat.b
; CHECK: sat.bu
; CHECK: sat.h
; CHECK: sat.hu
; CHECK: crc32
; CHECK: extr.u {{d[0-9]+}}, {{d[0-9]+}}, 4, 8
; CHECK: extr {{d[0-9]+}}, {{d[0-9]+}}, 4, 8
; CHECK: ins.t {{d[0-9]+}}, {{d[0-9]+}}, 3, {{d[0-9]+}}, 5
; CHECK: insn.t {{d[0-9]+}}, {{d[0-9]+}}, 2, {{d[0-9]+}}, 6
define i32 @test_math_bit(i32 %a, i32 %b) {
  %r0 = call i32 @llvm.tricore.clo(i32 %a)
  %r1 = call i32 @llvm.tricore.cls(i32 %r0)
  %r2 = call i32 @llvm.tricore.clz(i32 %r1)
  %r3 = call i32 @llvm.tricore.absdif(i32 %r2, i32 %b)
  %r4 = call i32 @llvm.tricore.abss(i32 %r3)
  %r5 = call i32 @llvm.tricore.abs(i32 %r4)
  %r6 = call i32 @llvm.tricore.parity(i32 %r5)
  %r7 = call i32 @llvm.tricore.min(i32 %r6, i32 %b)
  %r8 = call i32 @llvm.tricore.max(i32 %r7, i32 %a)
  %r9 = call i32 @llvm.tricore.minu(i32 %r8, i32 %b)
  %r10 = call i32 @llvm.tricore.maxu(i32 %r9, i32 %a)
  %r11 = call i32 @llvm.tricore.satb(i32 %r10)
  %r12 = call i32 @llvm.tricore.satbu(i32 %r11)
  %r13 = call i32 @llvm.tricore.sath(i32 %r12)
  %r14 = call i32 @llvm.tricore.sathu(i32 %r13)
  %r15 = call i32 @llvm.tricore.crc32(i32 %r14, i32 %b)
  %r16 = call i32 @llvm.tricore.extru(i32 %r15, i32 4, i32 8)
  %r17 = call i32 @llvm.tricore.extr(i32 %r16, i32 4, i32 8)
  %r18 = call i32 @llvm.tricore.ins(i32 %r17, i32 3, i32 %b, i32 5)
  %r19 = call i32 @llvm.tricore.insn(i32 %r18, i32 2, i32 %a, i32 6)
  ret i32 %r19
}

; CHECK-LABEL: test_sys:
; CHECK: mfcr {{d[0-9]+}}, 65028
; CHECK: mtcr 65028, {{d[0-9]+}}
; CHECK: isync
; CHECK: dsync
; CHECK: lsync
; CHECK: nop
; CHECK: wait
; CHECK: debug
; CHECK: disable
; CHECK: enable
; CHECK: disable {{d[0-9]+}}
; CHECK: restore {{d[0-9]+}}
; CHECK: svlcx
; CHECK: rslcx
; CHECK: bisr 10
; CHECK: syscall 3
define i32 @test_sys(i32 %v) {
  %psw = call i32 @llvm.tricore.mfcr(i32 65028)
  call void @llvm.tricore.mtcr(i32 65028, i32 %v)
  call void @llvm.tricore.isync()
  call void @llvm.tricore.dsync()
  call void @llvm.tricore.lsync()
  call void @llvm.tricore.nop()
  call void @llvm.tricore.wait()
  call void @llvm.tricore.debug()
  call void @llvm.tricore.disable()
  call void @llvm.tricore.enable()
  %s = call i32 @llvm.tricore.disable.and.save()
  call void @llvm.tricore.restore(i32 %s)
  call void @llvm.tricore.svlcx()
  call void @llvm.tricore.rslcx()
  call void @llvm.tricore.bisr(i32 10)
  call void @llvm.tricore.syscall(i32 3)
  ret i32 %psw
}

; CHECK-LABEL: test_atomics:
; CHECK: ldmst [{{a[0-9]+}}]0, {{e[0-9]+}}
; CHECK: swap.w [{{a[0-9]+}}]0, {{d[0-9]+}}
; CHECK: cmpswap.w [{{a[0-9]+}}]0, {{e[0-9]+}}
; CHECK: swapmsk.w [{{a[0-9]+}}]0, {{e[0-9]+}}
define i32 @test_atomics(ptr %p, i32 %v, i32 %m) {
  call void @llvm.tricore.ldmst(ptr %p, i32 %v, i32 %m)
  %s0 = call i32 @llvm.tricore.swap(ptr %p, i32 %v)
  %s1 = call i32 @llvm.tricore.cmpswap(ptr %p, i32 %v, i32 %m)
  %s2 = call i32 @llvm.tricore.swapmskw(ptr %p, i32 %v, i32 %m)
  %t0 = add i32 %s0, %s1
  %t1 = add i32 %t0, %s2
  ret i32 %t1
}
