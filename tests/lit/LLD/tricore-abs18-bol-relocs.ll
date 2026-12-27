; End-to-end MC + LLD relocation test for folded TriCore ABS18 and BOL memory ops.
; Verifies:
;  1) R_TRICORE_18ABS preserves op2 bits (bits 27-26) for ld.bu/ld.h/ld.hu/ld.d/st.h/st.d
;     and resolves segment+14-bit absolute addresses.
;  2) R_TRICORE_16SM/16SB/16S2/16S3 resolve signed 16-bit offsets in BOL loads/stores.
;  3) R_TRICORE_HI + R_TRICORE_LO2 resolve regular globals in movh.a + BOL loads/stores.
;  4) Range checking remains enforced for out-of-range R_TRICORE_18ABS and R_TRICORE_16SM.

; RUN: %llc -mtriple=tricore-unknown-none-eabi -mcpu=tc49x -O2 -filetype=obj %s -o %t.o
; RUN: %lld -flavor gnu -e _start \
; RUN:   --defsym=_SMALL_DATA_=0x70000000 \
; RUN:   --defsym=_SMALL_DATA2_=0x80008000 \
; RUN:   --defsym=_SMALL_DATA3_=0x70001000 \
; RUN:   --defsym=_SMALL_DATA4_=0x70002000 \
; RUN:   --section-start=.text=0x80000000 \
; RUN:   --section-start=.zdata=0xd0000100 \
; RUN:   --section-start=.sdata=0x70000010 \
; RUN:   --section-start=.sdata2=0x80008020 \
; RUN:   --section-start=.sdata3=0x70001030 \
; RUN:   --section-start=.sdata4=0x70002040 \
; RUN:   --section-start=.data=0x70010004 \
; RUN:   %t.o -o %t.elf
; RUN: %llvm-objdump -d --mcpu=tc49x %t.elf | %FileCheck %s --check-prefix=LINKED

; Verify out-of-range R_TRICORE_18ABS is rejected by LLD.
; RUN: %not %lld -flavor gnu -e _start \
; RUN:   --defsym=_SMALL_DATA_=0x70000000 \
; RUN:   --defsym=_SMALL_DATA2_=0x80008000 \
; RUN:   --defsym=_SMALL_DATA3_=0x70001000 \
; RUN:   --defsym=_SMALL_DATA4_=0x70002000 \
; RUN:   --section-start=.text=0x80000000 \
; RUN:   --section-start=.zdata=0xd0010000 \
; RUN:   --section-start=.sdata=0x70000010 \
; RUN:   --section-start=.sdata2=0x80008020 \
; RUN:   --section-start=.sdata3=0x70001030 \
; RUN:   --section-start=.sdata4=0x70002040 \
; RUN:   --section-start=.data=0x70010004 \
; RUN:   %t.o -o %t.bad_abs.elf 2>&1 | %FileCheck %s --check-prefix=ERR-ABS18

; Verify out-of-range R_TRICORE_16SM is rejected by LLD.
; RUN: %not %lld -flavor gnu -e _start \
; RUN:   --defsym=_SMALL_DATA_=0x70000000 \
; RUN:   --defsym=_SMALL_DATA2_=0x80008000 \
; RUN:   --defsym=_SMALL_DATA3_=0x70001000 \
; RUN:   --defsym=_SMALL_DATA4_=0x70002000 \
; RUN:   --section-start=.text=0x80000000 \
; RUN:   --section-start=.zdata=0xd0000100 \
; RUN:   --section-start=.sdata=0x70010000 \
; RUN:   --section-start=.sdata2=0x80008020 \
; RUN:   --section-start=.sdata3=0x70001030 \
; RUN:   --section-start=.sdata4=0x70002040 \
; RUN:   --section-start=.data=0x70020004 \
; RUN:   %t.o -o %t.bad_sda.elf 2>&1 | %FileCheck %s --check-prefix=ERR-SDA

; ERR-ABS18: relocation R_TRICORE_18ABS out of range
; ERR-SDA: relocation R_TRICORE_16SM out of range

@z_b = global i8 1, section ".zdata", align 1
@z_h = global i16 2, section ".zdata", align 2
@z_w = global i32 3, section ".zdata", align 4
@z_d = global double 4.0, section ".zdata", align 8

@s0_w = global i32 10, section ".sdata", align 4
@s1_w = constant i32 20, section ".sdata2", align 4
@s8_h = global i16 30, section ".sdata3", align 2
@s9_b = global i8 40, section ".sdata4", align 1

@reg_w = global i32 50, section ".data", align 4

; LINKED-LABEL: <test_abs18_all>:
; LINKED-DAG: ld.b d{{[0-9]+}}, 3489661184
; LINKED-DAG: ld.bu d{{[0-9]+}}, 3489661184
; LINKED-DAG: ld.h d{{[0-9]+}}, 3489661186
; LINKED-DAG: ld.hu d{{[0-9]+}}, 3489661186
; LINKED-DAG: ld.w d{{[0-9]+}}, 3489661188
; LINKED-DAG: st.b 3489661184, d{{[0-9]+}}
; LINKED-DAG: st.h 3489661186, d{{[0-9]+}}
; LINKED-DAG: st.w 3489661188, d{{[0-9]+}}
define i32 @test_abs18_all(i32 %x) {
  %sb = load volatile i8, ptr @z_b, align 1
  %sb_s = sext i8 %sb to i32
  %ub = load volatile i8, ptr @z_b, align 1
  %ub_z = zext i8 %ub to i32
  %sh = load volatile i16, ptr @z_h, align 2
  %sh_s = sext i16 %sh to i32
  %uh = load volatile i16, ptr @z_h, align 2
  %uh_z = zext i16 %uh to i32
  %w = load volatile i32, ptr @z_w, align 4
  %tb = trunc i32 %x to i8
  %th = trunc i32 %x to i16
  store volatile i8 %tb, ptr @z_b, align 1
  store volatile i16 %th, ptr @z_h, align 2
  store volatile i32 %x, ptr @z_w, align 4
  %s0 = add i32 %sb_s, %ub_z
  %s1 = add i32 %sh_s, %uh_z
  %s2 = add i32 %s0, %s1
  %s3 = add i32 %s2, %w
  ret i32 %s3
}

; LINKED-LABEL: <test_abs18_f64>:
; LINKED: ld.d e{{[0-9]+}}, 3489661192
; LINKED: st.d 3489661192, e{{[0-9]+}}
define double @test_abs18_f64(double %x) {
  %v = load volatile double, ptr @z_d, align 8
  %r = fadd double %v, %x
  store volatile double %r, ptr @z_d, align 8
  ret double %r
}

; LINKED-LABEL: <test_sda_and_reg>:
; LINKED-DAG: ld.w d{{[0-9]+}}, [a0]16
; LINKED-DAG: ld.w d{{[0-9]+}}, [a1]32
; LINKED-DAG: ld.h d{{[0-9]+}}, [a8]48
; LINKED-DAG: ld.bu d{{[0-9]+}}, [a9]64
; LINKED-DAG: movh.a [[RA:a[0-9]+]], 28673
; LINKED-DAG: ld.w d{{[0-9]+}}, {{\[}}[[RA]]{{\]}}4
define i32 @test_sda_and_reg() {
  %v0 = load volatile i32, ptr @s0_w, align 4
  %v1 = load volatile i32, ptr @s1_w, align 4
  %v8 = load volatile i16, ptr @s8_h, align 2
  %e8 = sext i16 %v8 to i32
  %v9 = load volatile i8, ptr @s9_b, align 1
  %e9 = zext i8 %v9 to i32
  %vr = load volatile i32, ptr @reg_w, align 4
  %a0 = add i32 %v0, %v1
  %a1 = add i32 %e8, %e9
  %a2 = add i32 %a0, %a1
  %a3 = add i32 %a2, %vr
  ret i32 %a3
}

define i32 @_start() {
  %a = call i32 @test_abs18_all(i32 7)
  %b = call i32 @test_sda_and_reg()
  %r = add i32 %a, %b
  ret i32 %r
}
