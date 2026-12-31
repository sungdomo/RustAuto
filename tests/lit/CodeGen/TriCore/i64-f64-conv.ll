; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -filetype=asm %s -o - | %FileCheck %s --check-prefix=DFPU
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -mattr=-dfpu -O2 -filetype=asm %s -o - | %FileCheck %s --check-prefix=NODFPU
; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc37x -O2 -filetype=asm %s -o - | %FileCheck %s --check-prefix=NODFPU

define double @sitofp_i64_f64(i64 %x) {
; DFPU-LABEL: sitofp_i64_f64:
; DFPU-NOT: __floatdidf
; DFPU: ltodf e{{[0-9]+}}, e{{[0-9]+}}
; DFPU: ret
; NODFPU-LABEL: sitofp_i64_f64:
; NODFPU-NOT: ltodf
; NODFPU: __floatdidf
; NODFPU: ret
  %r = sitofp i64 %x to double
  ret double %r
}

define double @uitofp_i64_f64(i64 %x) {
; DFPU-LABEL: uitofp_i64_f64:
; DFPU-NOT: __floatundidf
; DFPU: ultodf e{{[0-9]+}}, e{{[0-9]+}}
; DFPU: ret
; NODFPU-LABEL: uitofp_i64_f64:
; NODFPU-NOT: ultodf
; NODFPU: __floatundidf
; NODFPU: ret
  %r = uitofp i64 %x to double
  ret double %r
}

define i64 @fptosi_f64_i64(double %x) {
; DFPU-LABEL: fptosi_f64_i64:
; DFPU-NOT: __fixdfdi
; DFPU: dftolz e{{[0-9]+}}, e{{[0-9]+}}
; DFPU: ret
; NODFPU-LABEL: fptosi_f64_i64:
; NODFPU-NOT: dftolz
; NODFPU: __fixdfdi
; NODFPU: ret
  %r = fptosi double %x to i64
  ret i64 %r
}

define i64 @fptoui_f64_i64(double %x) {
; DFPU-LABEL: fptoui_f64_i64:
; DFPU-NOT: __fixunsdfdi
; DFPU: dftoulz e{{[0-9]+}}, e{{[0-9]+}}
; DFPU: ret
; NODFPU-LABEL: fptoui_f64_i64:
; NODFPU-NOT: dftoulz
; NODFPU: __fixunsdfdi
; NODFPU: ret
  %r = fptoui double %x to i64
  ret i64 %r
}

define float @sitofp_i64_f32(i64 %x) {
; DFPU-LABEL: sitofp_i64_f32:
; DFPU-NOT: ltodf
; DFPU: __floatdisf
; DFPU: ret
; NODFPU-LABEL: sitofp_i64_f32:
; NODFPU: __floatdisf
; NODFPU: ret
  %r = sitofp i64 %x to float
  ret float %r
}

define float @uitofp_i64_f32(i64 %x) {
; DFPU-LABEL: uitofp_i64_f32:
; DFPU-NOT: ultodf
; DFPU: __floatundisf
; DFPU: ret
; NODFPU-LABEL: uitofp_i64_f32:
; NODFPU: __floatundisf
; NODFPU: ret
  %r = uitofp i64 %x to float
  ret float %r
}

define i64 @fptosi_f32_i64(float %x) {
; DFPU-LABEL: fptosi_f32_i64:
; DFPU-NOT: dftolz
; DFPU: __fixsfdi
; DFPU: ret
; NODFPU-LABEL: fptosi_f32_i64:
; NODFPU: __fixsfdi
; NODFPU: ret
  %r = fptosi float %x to i64
  ret i64 %r
}

define i64 @fptoui_f32_i64(float %x) {
; DFPU-LABEL: fptoui_f32_i64:
; DFPU-NOT: dftoulz
; DFPU: __fixunssfdi
; DFPU: ret
; NODFPU-LABEL: fptoui_f32_i64:
; NODFPU: __fixunssfdi
; NODFPU: ret
  %r = fptoui float %x to i64
  ret i64 %r
}
