; Codegen regression tests for 64-bit integer <-> floating-point conversions on TriCore.

target triple = "tricore-unknown-none-eabi"

define double @sitofp_i64_f64(i64 %x) {
  %r = sitofp i64 %x to double
  ret double %r
}

define double @uitofp_i64_f64(i64 %x) {
  %r = uitofp i64 %x to double
  ret double %r
}

define i64 @fptosi_f64_i64(double %x) {
  %r = fptosi double %x to i64
  ret i64 %r
}

define i64 @fptoui_f64_i64(double %x) {
  %r = fptoui double %x to i64
  ret i64 %r
}

define float @sitofp_i64_f32(i64 %x) {
  %r = sitofp i64 %x to float
  ret float %r
}

define float @uitofp_i64_f32(i64 %x) {
  %r = uitofp i64 %x to float
  ret float %r
}

define i64 @fptosi_f32_i64(float %x) {
  %r = fptosi float %x to i64
  ret i64 %r
}

define i64 @fptoui_f32_i64(float %x) {
  %r = fptoui float %x to i64
  ret i64 %r
}
