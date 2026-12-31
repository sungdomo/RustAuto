; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -filetype=asm %s -o - | %FileCheck %s --check-prefix=FPU
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g3m -O2 -filetype=asm %s -o - | %FileCheck %s --check-prefix=FPU
; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -mattr=-fpu -O2 -filetype=asm %s -o - | %FileCheck %s --check-prefix=NOFPU

define double @sitofp_i64_f64(i64 %x) {
; FPU-LABEL: sitofp_i64_f64:
; FPU-NOT: __floatdidf
; FPU: cvtf.ld r{{[0-9]+}}, r{{[0-9]+}}
; FPU: jmp [r31]
; NOFPU-LABEL: sitofp_i64_f64:
; NOFPU-NOT: cvtf.ld
; NOFPU: __floatdidf
  %r = sitofp i64 %x to double
  ret double %r
}

define double @uitofp_i64_f64(i64 %x) {
; FPU-LABEL: uitofp_i64_f64:
; FPU-NOT: __floatundidf
; FPU: cvtf.uld r{{[0-9]+}}, r{{[0-9]+}}
; FPU: jmp [r31]
; NOFPU-LABEL: uitofp_i64_f64:
; NOFPU-NOT: cvtf.uld
; NOFPU: __floatundidf
  %r = uitofp i64 %x to double
  ret double %r
}

define i64 @fptosi_f64_i64(double %x) {
; FPU-LABEL: fptosi_f64_i64:
; FPU-NOT: __fixdfdi
; FPU: trncf.dl r{{[0-9]+}}, r{{[0-9]+}}
; FPU: jmp [r31]
; NOFPU-LABEL: fptosi_f64_i64:
; NOFPU-NOT: trncf.dl
; NOFPU: __fixdfdi
  %r = fptosi double %x to i64
  ret i64 %r
}

define i64 @fptoui_f64_i64(double %x) {
; FPU-LABEL: fptoui_f64_i64:
; FPU-NOT: __fixunsdfdi
; FPU: trncf.dul r{{[0-9]+}}, r{{[0-9]+}}
; FPU: jmp [r31]
; NOFPU-LABEL: fptoui_f64_i64:
; NOFPU-NOT: trncf.dul
; NOFPU: __fixunsdfdi
  %r = fptoui double %x to i64
  ret i64 %r
}

define float @sitofp_i64_f32(i64 %x) {
; FPU-LABEL: sitofp_i64_f32:
; FPU-NOT: cvtf.ld
; FPU: __floatdisf
; NOFPU-LABEL: sitofp_i64_f32:
; NOFPU: __floatdisf
  %r = sitofp i64 %x to float
  ret float %r
}

define float @uitofp_i64_f32(i64 %x) {
; FPU-LABEL: uitofp_i64_f32:
; FPU-NOT: cvtf.uld
; FPU: __floatundisf
; NOFPU-LABEL: uitofp_i64_f32:
; NOFPU: __floatundisf
  %r = uitofp i64 %x to float
  ret float %r
}

define i64 @fptosi_f32_i64(float %x) {
; FPU-LABEL: fptosi_f32_i64:
; FPU-NOT: trncf.dl
; FPU: __fixsfdi
; NOFPU-LABEL: fptosi_f32_i64:
; NOFPU: __fixsfdi
  %r = fptosi float %x to i64
  ret i64 %r
}

define i64 @fptoui_f32_i64(float %x) {
; FPU-LABEL: fptoui_f32_i64:
; FPU-NOT: trncf.dul
; FPU: __fixunssfdi
; NOFPU-LABEL: fptoui_f32_i64:
; NOFPU: __fixunssfdi
  %r = fptoui float %x to i64
  ret i64 %r
}
