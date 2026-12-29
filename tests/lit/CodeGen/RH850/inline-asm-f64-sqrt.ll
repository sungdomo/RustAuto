; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 < %s | %FileCheck %s
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g3m -O2 < %s | %FileCheck %s

; CHECK-LABEL: inline_sqrtf:
; CHECK: sqrtf.s r{{[0-9]+}}, r{{[0-9]+}}
; CHECK: jmp [r31]
define float @inline_sqrtf(float %x) {
entry:
  %res = call float asm "sqrtf.s $1, $0", "=r,r"(float %x)
  ret float %res
}

; CHECK-LABEL: inline_sqrt:
; CHECK: sqrtf.d r{{6|8|10|12|14|16|18|20|22|24|26|28}}, r{{6|8|10|12|14|16|18|20|22|24|26|28}}
; CHECK: jmp [r31]
define double @inline_sqrt(double %x) {
entry:
  %res = call double asm "sqrtf.d $1, $0", "=r,r"(double %x)
  ret double %res
}
