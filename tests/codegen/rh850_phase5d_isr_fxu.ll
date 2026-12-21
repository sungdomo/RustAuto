target triple = "rh850-unknown-none-eabi"

define void @isr_ei_handler(ptr %p) "interrupt"="ei" {
entry:
  %v = load volatile i32, ptr %p, align 4
  %inc = add i32 %v, 1
  store volatile i32 %inc, ptr %p, align 4
  ret void
}

define void @isr_fe_handler(ptr %p) "interrupt"="fe" {
entry:
  %v = load volatile i32, ptr %p, align 4
  %inc = xor i32 %v, 255
  store volatile i32 %inc, ptr %p, align 4
  ret void
}

define void @isr_ei_bank_handler(ptr %p) "interrupt"="ei-bank" {
entry:
  %v = load volatile i32, ptr %p, align 4
  %inc = add i32 %v, 7
  store volatile i32 %inc, ptr %p, align 4
  ret void
}

define <4 x float> @fxu_vec_math(<4 x float> %a, <4 x float> %b, <4 x float> %c) {
entry:
  %sum = fadd <4 x float> %a, %b
  %prod = fmul <4 x float> %sum, %c
  %fma = call <4 x float> @llvm.fma.v4f32(<4 x float> %a, <4 x float> %b, <4 x float> %prod)
  %sq = call <4 x float> @llvm.sqrt.v4f32(<4 x float> %fma)
  %ab = call <4 x float> @llvm.fabs.v4f32(<4 x float> %sq)
  %ng = fneg <4 x float> %ab
  %mn = call <4 x float> @llvm.minnum.v4f32(<4 x float> %ng, <4 x float> %a)
  %mx = call <4 x float> @llvm.maxnum.v4f32(<4 x float> %mn, <4 x float> %b)
  %shuf = shufflevector <4 x float> %mx, <4 x float> %c, <4 x i32> <i32 3, i32 0, i32 5, i32 2>
  ret <4 x float> %shuf
}

define <4 x i32> @fxu_vec_cvt(<4 x float> %f, <4 x i32> %i) {
entry:
  %itof = sitofp <4 x i32> %i to <4 x float>
  %sum = fadd <4 x float> %f, %itof
  %ftoi = fptosi <4 x float> %sum to <4 x i32>
  ret <4 x i32> %ftoi
}

define void @fxu_vec_mem_aligned(ptr %src, ptr %dst) {
entry:
  %v = load <4 x float>, ptr %src, align 16
  %w = fadd <4 x float> %v, %v
  store <4 x float> %w, ptr %dst, align 16
  ret void
}

define void @fxu_vec_mem_unaligned4(ptr %src, ptr %dst) {
entry:
  %v = load <4 x float>, ptr %src, align 4
  %w = fmul <4 x float> %v, %v
  store <4 x float> %w, ptr %dst, align 4
  ret void
}

define i32 @bins_insert(i32 %dst, i32 %src) {
entry:
  %m1 = and i32 %dst, -4081
  %s1 = and i32 %src, 255
  %s2 = shl i32 %s1, 4
  %r = or i32 %m1, %s2
  ret i32 %r
}

define i64 @mac_signed(i64 %acc, i32 %a, i32 %b) {
entry:
  %sa = sext i32 %a to i64
  %sb = sext i32 %b to i64
  %prod = mul i64 %sa, %sb
  %res = add i64 %acc, %prod
  ret i64 %res
}

define i64 @mac_unsigned(i64 %acc, i32 %a, i32 %b) {
entry:
  %za = zext i32 %a to i64
  %zb = zext i32 %b to i64
  %prod = mul i64 %za, %zb
  %res = add i64 %acc, %prod
  ret i64 %res
}

declare <4 x float> @llvm.fma.v4f32(<4 x float>, <4 x float>, <4 x float>)
declare <4 x float> @llvm.sqrt.v4f32(<4 x float>)
declare <4 x float> @llvm.fabs.v4f32(<4 x float>)
declare <4 x float> @llvm.minnum.v4f32(<4 x float>, <4 x float>)
declare <4 x float> @llvm.maxnum.v4f32(<4 x float>, <4 x float>)
