; RUN: %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 < %s | %FileCheck %s --check-prefix=G4MH

; Non-trivial f64 literals from bench_dfpu must be pooled in .rodata and loaded
; via ld.dw instead of materialized inline with dual 48-bit mov pairs.
define double @pool_f64_dfpu(double %x, double %y) minsize optsize {
  %a = fmul double %x, 9.995000e-01
  %b = fmul double %y, -2.500000e-02
  %c = fadd double %a, %b
  ret double %c
}

; G4MH-LABEL: pool_f64_dfpu:
; G4MH: mov .LCPI0_
; G4MH: ld.dw 0[r{{[0-9]+}}], r{{[0-9]+}}
; G4MH: jmp [r31]

; Zero and single-instruction f64/f32 literals must remain inline without
; constant-pool loads.
define double @inline_small_f64(double %x) minsize optsize {
  %a = fadd double %x, 0.000000e+00
  %b = fmul double %a, 1.024000e+03
  ret double %b
}

; G4MH-LABEL: inline_small_f64:
; G4MH-NOT: .LCPI
; G4MH: movhi 16528, r0, r{{[0-9]+}}
; G4MH: jmp [r31]

define float @inline_small_f32(float %x) minsize optsize {
  %a = fmul float %x, 1.024000e+03
  ret float %a
}

; G4MH-LABEL: inline_small_f32:
; G4MH-NOT: .LCPI
; G4MH: movhi 17536, r0, r{{[0-9]+}}
; G4MH: jmp [r31]

; Multi-instruction (48-bit) f32 literals pool under minsize/optsize.
define float @pool_f32_minsize(float %x) minsize optsize {
  %a = fmul float %x, 0x3FF3C0CA40000000
  ret float %a
}

; G4MH-LABEL: pool_f32_minsize:
; G4MH: mov .LCPI
; G4MH: jmp [r31]

; Base pointer with multiple short-offset loads/stores is hinted to R30 (EP)
; so RH850CompressInstPass compresses them into 16-bit sld.*/sst.* forms.
define i32 @hint_r30_struct_loads(ptr %p) minsize optsize {
  %p1 = getelementptr inbounds i32, ptr %p, i32 1
  %p2 = getelementptr inbounds i32, ptr %p, i32 2
  %p3 = getelementptr inbounds i32, ptr %p, i32 3
  %v1 = load i32, ptr %p1, align 4
  %v2 = load i32, ptr %p2, align 4
  %v3 = load i32, ptr %p3, align 4
  %s1 = add i32 %v1, %v2
  %s2 = add i32 %s1, %v3
  ret i32 %s2
}

; G4MH-LABEL: hint_r30_struct_loads:
; G4MH: sld.w 4[ep], r{{[0-9]+}}
; G4MH: sld.w 8[ep], r{{[0-9]+}}
; G4MH: sld.w 12[ep], r{{[0-9]+}}
; G4MH: jmp [r31]
