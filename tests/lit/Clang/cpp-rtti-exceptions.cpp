// RUN: %clang --target=tricore-unknown-none-eabi -mcpu=tc37x -std=c++17 -frtti -fexceptions -O2 -S %s -o - | %FileCheck %s
// RUN: %clang --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -std=c++17 -frtti -fexceptions -O2 -S %s -o - | %FileCheck %s

struct Base {
  virtual ~Base() = default;
  virtual int id() const { return 1; }
};

struct Derived : Base {
  int id() const override { return 2; }
};

// CHECK: __dynamic_cast
Derived *try_cast(Base *b) {
  return dynamic_cast<Derived *>(b);
}

// CHECK: __cxa_throw
void may_throw(int x) {
  if (x)
    throw 42;
}

// CHECK: __gxx_personality_v0
int catch_it(int x) {
  try {
    may_throw(x);
    return 0;
  } catch (int v) {
    return v;
  }
}
