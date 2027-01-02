; RUN: %opt -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -passes=loop-vectorize,slp-vectorizer,infer-alignment -S %s | %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh-fxu -O2 -filetype=asm - -o - | %FileCheck %s --check-prefix=FXU
; RUN: %opt -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -passes=loop-vectorize,slp-vectorizer,infer-alignment -S %s | %llc -mtriple=rh850-unknown-none-eabi -mcpu=rh850g4mh -O2 -filetype=asm - -o - | %FileCheck %s --check-prefix=G4MH

; Auto-vectorization and custom v4f32 lane lowering regression test for RH850 FXU.

; 1. Scalar f32 AXPY loop: y[i] = a * x[i] + y[i]
define void @axpy_f32(ptr noalias align 16 %x, ptr noalias align 16 %y, float %a, i32 %n) {
; FXU-LABEL: axpy_f32:
; FXU: ldv.w 15,
; FXU: ldv.qw
; FXU: mulf.s4
; FXU: addf.s4
; FXU: stv.qw
; G4MH-LABEL: axpy_f32:
; G4MH-NOT: addf.s4
; G4MH-NOT: mulf.s4
; G4MH-NOT: ldv.qw
; G4MH-NOT: stv.qw
; G4MH: mulf.s
; G4MH: addf.s
entry:
  %cmp0 = icmp sgt i32 %n, 0
  br i1 %cmp0, label %loop, label %exit

loop:
  %i = phi i32 [ 0, %entry ], [ %i.next, %loop ]
  %px = getelementptr inbounds float, ptr %x, i32 %i
  %py = getelementptr inbounds float, ptr %y, i32 %i
  %vx = load float, ptr %px, align 4
  %vy = load float, ptr %py, align 4
  %mul = fmul float %a, %vx
  %add = fadd float %mul, %vy
  store float %add, ptr %py, align 4
  %i.next = add nuw nsw i32 %i, 1
  %cond = icmp slt i32 %i.next, %n
  br i1 %cond, label %loop, label %exit

exit:
  ret void
}

; 2. Scalar f32 FMA loop: z[i] = fma(a, x[i], y[i])
define void @fma_loop_f32(ptr noalias align 16 %x, ptr noalias align 16 %y, ptr noalias align 16 %z, float %a, i32 %n) {
; FXU-LABEL: fma_loop_f32:
; FXU: ldv.qw
; FXU: fmaf.s4
; FXU: stv.qw
; G4MH-LABEL: fma_loop_f32:
; G4MH-NOT: fmaf.s4
; G4MH-NOT: ldv.qw
; G4MH-NOT: stv.qw
; G4MH: fmaf.s
entry:
  %cmp0 = icmp sgt i32 %n, 0
  br i1 %cmp0, label %loop, label %exit

loop:
  %i = phi i32 [ 0, %entry ], [ %i.next, %loop ]
  %px = getelementptr inbounds float, ptr %x, i32 %i
  %py = getelementptr inbounds float, ptr %y, i32 %i
  %pz = getelementptr inbounds float, ptr %z, i32 %i
  %vx = load float, ptr %px, align 4
  %vy = load float, ptr %py, align 4
  %mul = fmul contract float %a, %vx
  %add = fadd contract float %mul, %vy
  store float %add, ptr %pz, align 4
  %i.next = add nuw nsw i32 %i, 1
  %cond = icmp slt i32 %i.next, %n
  br i1 %cond, label %loop, label %exit

exit:
  ret void
}

; 3. Scalar f32 horizontal sum reduction loop
define float @reduce_add_f32(ptr noalias align 16 %x, i32 %n) {
; FXU-LABEL: reduce_add_f32:
; FXU: ldv.qw
; FXU: addf.s4
; FXU: shflv.w4
; FXU: stv.w 0,
; G4MH-LABEL: reduce_add_f32:
; G4MH-NOT: addf.s4
; G4MH-NOT: shflv.w4
; G4MH-NOT: ldv.qw
; G4MH: addf.s
entry:
  %cmp0 = icmp sgt i32 %n, 0
  br i1 %cmp0, label %loop, label %exit

loop:
  %i = phi i32 [ 0, %entry ], [ %i.next, %loop ]
  %acc = phi float [ 0.0, %entry ], [ %acc.next, %loop ]
  %px = getelementptr inbounds float, ptr %x, i32 %i
  %vx = load float, ptr %px, align 4
  %acc.next = fadd fast float %acc, %vx
  %i.next = add nuw nsw i32 %i, 1
  %cond = icmp slt i32 %i.next, %n
  br i1 %cond, label %loop, label %exit

exit:
  %res = phi float [ 0.0, %entry ], [ %acc.next, %loop ]
  ret float %res
}

; 4. 4-wide SLP chain: out[0..3] = a[0..3] + b[0..3]
define void @slp_add4_f32(ptr noalias align 16 %a, ptr noalias align 16 %b, ptr noalias align 16 %out) {
; FXU-LABEL: slp_add4_f32:
; FXU: ldv.qw
; FXU: ldv.qw
; FXU: addf.s4
; FXU: stv.qw
; G4MH-LABEL: slp_add4_f32:
; G4MH-NOT: addf.s4
; G4MH-NOT: ldv.qw
; G4MH-NOT: stv.qw
; G4MH: addf.s
entry:
  %a0 = load float, ptr %a, align 16
  %pa1 = getelementptr inbounds float, ptr %a, i32 1
  %a1 = load float, ptr %pa1, align 4
  %pa2 = getelementptr inbounds float, ptr %a, i32 2
  %a2 = load float, ptr %pa2, align 8
  %pa3 = getelementptr inbounds float, ptr %a, i32 3
  %a3 = load float, ptr %pa3, align 4

  %b0 = load float, ptr %b, align 16
  %pb1 = getelementptr inbounds float, ptr %b, i32 1
  %b1 = load float, ptr %pb1, align 4
  %pb2 = getelementptr inbounds float, ptr %b, i32 2
  %b2 = load float, ptr %pb2, align 8
  %pb3 = getelementptr inbounds float, ptr %b, i32 3
  %b3 = load float, ptr %pb3, align 4

  %s0 = fadd float %a0, %b0
  %s1 = fadd float %a1, %b1
  %s2 = fadd float %a2, %b2
  %s3 = fadd float %a3, %b3

  store float %s0, ptr %out, align 16
  %po1 = getelementptr inbounds float, ptr %out, i32 1
  store float %s1, ptr %po1, align 4
  %po2 = getelementptr inbounds float, ptr %out, i32 2
  store float %s2, ptr %po2, align 8
  %po3 = getelementptr inbounds float, ptr %out, i32 3
  store float %s3, ptr %po3, align 4
  ret void
}

; 5. Custom v4f32 lane ops: splat, constant insert/extract, and variable-index fallback
define <4 x float> @splat_v4f32(float %x) {
; FXU-LABEL: splat_v4f32:
; FXU: st.w
; FXU: ldv.w 15,
; FXU-NOT: stv.w
; FXU: jmp [r31]
  %v0 = insertelement <4 x float> poison, float %x, i32 0
  %v1 = shufflevector <4 x float> %v0, <4 x float> poison, <4 x i32> zeroinitializer
  ret <4 x float> %v1
}

define <4 x float> @insert_lane2_v4f32(<4 x float> %v, float %x) {
; FXU-LABEL: insert_lane2_v4f32:
; FXU: st.w
; FXU: ldv.w 4,
; FXU-NOT: stv.w
; FXU: jmp [r31]
  %r = insertelement <4 x float> %v, float %x, i32 2
  ret <4 x float> %r
}

define float @extract_lane3_v4f32(<4 x float> %v) {
; FXU-LABEL: extract_lane3_v4f32:
; FXU: stv.w 3,
; FXU: ld.w
; FXU-NOT: ldv.w
; FXU: jmp [r31]
  %r = extractelement <4 x float> %v, i32 3
  ret float %r
}

define float @extract_var_v4f32(<4 x float> %v, i32 %idx) {
; FXU-LABEL: extract_var_v4f32:
; FXU: stv.qw
; FXU: {{s?ld\.w}}
; FXU: dispose
  %r = extractelement <4 x float> %v, i32 %idx
  ret float %r
}

define <4 x float> @build_nonsplat_v4f32(float %a, float %b, float %c, float %d) {
; FXU-LABEL: build_nonsplat_v4f32:
; FXU: ldv.qw
; FXU: dispose
  %v0 = insertelement <4 x float> poison, float %a, i32 0
  %v1 = insertelement <4 x float> %v0, float %b, i32 1
  %v2 = insertelement <4 x float> %v1, float %c, i32 2
  %v3 = insertelement <4 x float> %v2, float %d, i32 3
  ret <4 x float> %v3
}

; 6. optsize keeps interleave factor at 1 (no interleaved second fmaf.s4)
define void @fma_loop_f32_optsize(ptr noalias align 16 %x, ptr noalias align 16 %y, ptr noalias align 16 %z, float %a, i32 %n) optsize {
; FXU-LABEL: fma_loop_f32_optsize:
; FXU-NOT: fmaf.s4
; G4MH-LABEL: fma_loop_f32_optsize:
; G4MH-NOT: fmaf.s4
entry:
  %cmp0 = icmp sgt i32 %n, 0
  br i1 %cmp0, label %loop, label %exit

loop:
  %i = phi i32 [ 0, %entry ], [ %i.next, %loop ]
  %px = getelementptr inbounds float, ptr %x, i32 %i
  %py = getelementptr inbounds float, ptr %y, i32 %i
  %pz = getelementptr inbounds float, ptr %z, i32 %i
  %vx = load float, ptr %px, align 4
  %vy = load float, ptr %py, align 4
  %mul = fmul contract float %a, %vx
  %add = fadd contract float %mul, %vy
  store float %add, ptr %pz, align 4
  %i.next = add nuw nsw i32 %i, 1
  %cond = icmp slt i32 %i.next, %n
  br i1 %cond, label %loop, label %exit

exit:
  ret void
}
