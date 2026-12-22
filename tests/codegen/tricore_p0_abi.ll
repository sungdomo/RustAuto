; TriCore P0 EABI & SDA test: byval, sret, varargs, dynamic alloca (A14), .sdata (A0)
target datalayout = "e-m:e-p:32:32-i64:32-n32-S64"
target triple = "tricore-unknown-none-eabi"

%struct.Big = type { i32, i32, i32, i32, i32, i32 }

@sda_counter = global i32 42, section ".sdata", align 4

define i32 @test_sda(i32 %delta) {
  %v = load i32, ptr @sda_counter, align 4
  %n = add i32 %v, %delta
  store i32 %n, ptr @sda_counter, align 4
  ret i32 %n
}

define i32 @test_byval(ptr byval(%struct.Big) align 4 %s) {
  %p1 = getelementptr inbounds %struct.Big, ptr %s, i32 0, i32 1
  %p5 = getelementptr inbounds %struct.Big, ptr %s, i32 0, i32 5
  %a = load i32, ptr %p1, align 4
  %b = load i32, ptr %p5, align 4
  %sum = add i32 %a, %b
  ret i32 %sum
}

define i32 @call_byval(ptr %src) {
  %r = call i32 @test_byval(ptr byval(%struct.Big) align 4 %src)
  ret i32 %r
}

define void @test_sret(ptr sret(%struct.Big) align 4 %out, i32 %x) {
  %p0 = getelementptr inbounds %struct.Big, ptr %out, i32 0, i32 0
  %p5 = getelementptr inbounds %struct.Big, ptr %out, i32 0, i32 5
  store i32 %x, ptr %p0, align 4
  %y = add i32 %x, 99
  store i32 %y, ptr %p5, align 4
  ret void
}

declare void @llvm.va_start.p0(ptr)
declare void @llvm.va_end.p0(ptr)

define i32 @test_varargs(i32 %tag, ...) {
  %ap = alloca ptr, align 4
  call void @llvm.va_start.p0(ptr %ap)
  %p0 = load ptr, ptr %ap, align 4
  %v0 = load i32, ptr %p0, align 4
  %p1 = getelementptr inbounds i32, ptr %p0, i32 1
  %v1 = load i32, ptr %p1, align 4
  call void @llvm.va_end.p0(ptr %ap)
  %r = add i32 %v0, %v1
  %r2 = add i32 %r, %tag
  ret i32 %r2
}

define i32 @test_call_varargs(i32 %a, i32 %b, i32 %c) {
  %r = call i32 (i32, ...) @test_varargs(i32 %a, i32 %b, i32 %c)
  ret i32 %r
}

define i32 @test_alloca(i32 %n) {
  %buf = alloca i32, i32 %n, align 8
  store volatile i32 12345, ptr %buf, align 4
  %v = load volatile i32, ptr %buf, align 4
  ret i32 %v
}
