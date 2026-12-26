; Phase 6 TriCore TC1.8 IR tests: ISR/HV ABI, hardware f64 DFPU, TC1.8 f32 FPU, core/DSP/bit ops.

target triple = "tricore-unknown-none-eabi"

declare i32 @llvm.smin.i32(i32, i32)
declare i32 @llvm.smax.i32(i32, i32)
declare i32 @llvm.abs.i32(i32, i1)
declare i32 @llvm.sadd.sat.i32(i32, i32)
declare i32 @llvm.uadd.sat.i32(i32, i32)
declare i32 @llvm.ctlz.i32(i32, i1)
declare i32 @llvm.ctpop.i32(i32)
declare i32 @llvm.bswap.i32(i32)
declare i32 @llvm.bitreverse.i32(i32)
declare i32 @llvm.fshl.i32(i32, i32, i32)
declare float @llvm.fabs.f32(float)
declare float @llvm.minnum.f32(float, float)
declare float @llvm.maxnum.f32(float, float)
declare float @llvm.fma.f32(float, float, float)
declare double @llvm.fabs.f64(double)
declare double @llvm.minnum.f64(double, double)
declare double @llvm.maxnum.f64(double, double)
declare double @llvm.fma.f64(double, double, double)

declare void @isr_external_helper(ptr)

define void @isr_handler(ptr %p) "interrupt"="isr" {
  %v = load i32, ptr %p, align 4
  %n = add i32 %v, 1
  store i32 %n, ptr %p, align 4
  ret void
}

define void @isr_call_handler(ptr %p) "interrupt"="isr" {
  call void @isr_external_helper(ptr %p)
  ret void
}

define void @hv_handler(ptr %p) "interrupt"="hv" {
  %v = load i32, ptr %p, align 4
  %n = add i32 %v, 2
  store i32 %n, ptr %p, align 4
  ret void
}

define double @dfpu_ops(double %a, double %b, ptr %out) {
  %in = load double, ptr %out, align 8
  %sum = fadd double %a, %in
  %diff = fsub double %sum, %b
  %prod = fmul double %diff, %a
  %quot = fdiv double %prod, %b
  %fma = call double @llvm.fma.f64(double %a, double %b, double %quot)
  %ab = call double @llvm.fabs.f64(double %fma)
  %ng = fneg double %ab
  %mn = call double @llvm.minnum.f64(double %ng, double %a)
  %mx = call double @llvm.maxnum.f64(double %mn, double %b)
  %cmp = fcmp olt double %mx, %a
  %sel = select i1 %cmp, double %mx, double %b
  store double %sel, ptr %out, align 8
  %si = fptosi double %sel to i32
  %back = sitofp i32 %si to double
  %f32v = fptrunc double %back to float
  %ext = fpext float %f32v to double
  ret double %ext
}

define float @tc18_f32_ops(float %a, float %b, float %c) {
  %ab = call float @llvm.fabs.f32(float %a)
  %mn = call float @llvm.minnum.f32(float %ab, float %b)
  %mx = call float @llvm.maxnum.f32(float %mn, float %c)
  %negb = fneg float %b
  %ms = call float @llvm.fma.f32(float %negb, float %c, float %mx)
  %nres = fneg float %ms
  ret float %nres
}

define i32 @core_dsp_bit_ops(i32 %a, i32 %b, i32 %c) {
  %mn = call i32 @llvm.smin.i32(i32 %a, i32 %b)
  %mx = call i32 @llvm.smax.i32(i32 %mn, i32 %c)
  %ab = call i32 @llvm.abs.i32(i32 %mx, i1 false)
  %sa = call i32 @llvm.sadd.sat.i32(i32 %ab, i32 %b)
  %ua = call i32 @llvm.uadd.sat.i32(i32 %sa, i32 %c)
  %lz = call i32 @llvm.ctlz.i32(i32 %ua, i1 false)
  %pop = call i32 @llvm.ctpop.i32(i32 %ua)
  %bs = call i32 @llvm.bswap.i32(i32 %ua)
  %br = call i32 @llvm.bitreverse.i32(i32 %bs)
  %rl = call i32 @llvm.fshl.i32(i32 %br, i32 %br, i32 7)
  %mul = mul i32 %b, %c
  %mad = add i32 %rl, %mul
  %r1 = xor i32 %mad, %lz
  %r2 = add i32 %r1, %pop
  ret i32 %r2
}

define i64 @mul_add_i64(i64 %a, i64 %b, i64 %c) {
  %sum = add i64 %a, %b
  %zext_a = zext i32 65538 to i64
  %zext_b = zext i32 196612 to i64
  %p = mul i64 %zext_a, %zext_b
  %res = add i64 %sum, %p
  %res2 = add i64 %res, %c
  ret i64 %res2
}

define i64 @div_rem_msub_i64(i64 %a, i64 %b, i32 %x, i32 %y) {
  %sd = sdiv i64 %a, %b
  %ud = udiv i64 %a, %b
  %sr = srem i64 %a, %b
  %ur = urem i64 %a, %b
  %s1 = add i64 %sd, %ud
  %s2 = add i64 %sr, %ur
  %acc = add i64 %s1, %s2
  %zx = zext i32 %x to i64
  %zy = zext i32 %y to i64
  %p = mul i64 %zx, %zy
  %ms = sub i64 %acc, %p
  ret i64 %ms
}

define float @f16_roundtrip(float %x) {
  %h = fptrunc float %x to half
  %f = fpext half %h to float
  ret float %f
}
