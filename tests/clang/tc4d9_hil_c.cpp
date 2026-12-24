#include <csetjmp>
#include <cstdint>
#include <cstdlib>
#include <errno.h>
#include <math.h>
#include <memory>

extern "C" uint32_t __MAILBOX_BEGIN[];
extern "C" int __rustauto_crt_start(void);
extern "C" int rust_main(void) { return __rustauto_crt_start(); }

extern "C" uint32_t _rustauto_core_id(void) {
  uint32_t id = 0;
  __asm__ volatile("mfcr %0, $core_id" : "=d"(id));
  return id & 0x7u;
}

__attribute__((section(".sdata"))) volatile uint32_t g_sda_a0 = 0x12340000u;
__attribute__((section(".sdata2"))) volatile const uint32_t g_sda_a1 = 0x00005678u;

struct HilBase {
  virtual ~HilBase() = default;
  virtual uint32_t tag() const = 0;
};

struct HilDerived final : public HilBase {
  uint32_t v_;
  explicit HilDerived(uint32_t v) : v_(v) {}
  uint32_t tag() const override { return v_; }
};

struct HilExBase {
  uint32_t code_;
  explicit HilExBase(uint32_t c) : code_(c) {}
  virtual ~HilExBase() = default;
  virtual uint32_t code() const { return code_; }
};

struct HilExDerived final : public HilExBase {
  explicit HilExDerived(uint32_t c) : HilExBase(c) {}
  uint32_t code() const override { return code_; }
};

static uint32_t g_eh_guard_trace = 0u;

struct HilScopeGuard {
  uint32_t delta;
  explicit HilScopeGuard(uint32_t d) : delta(d) {}
  ~HilScopeGuard() { g_eh_guard_trace += delta; }
};

__attribute__((noinline)) static void raise_derived(uint32_t c) {
  HilScopeGuard g(7u);
  throw HilExDerived(c);
}

__attribute__((noinline)) static void raise_u32(uint32_t v) { throw v; }

struct HilMailbox {
  uint32_t magic;
  uint32_t core_id;
  uint32_t sda_combined;
  uint32_t rtti_tag;
  uint32_t eh_val;
  uint32_t setjmp_val;
  uint32_t dfpu_int;
  uint32_t errno_val;
};

static jmp_buf g_jb;

static void jump_back(void) { longjmp(g_jb, 42); }

int main() {
  volatile HilMailbox *mb = reinterpret_cast<volatile HilMailbox *>(__MAILBOX_BEGIN);
  mb->core_id = _rustauto_core_id();
  mb->sda_combined = g_sda_a0 | g_sda_a1;

  std::unique_ptr<HilBase> obj(new HilDerived(0xCAFEu));
  auto *d = dynamic_cast<HilDerived *>(obj.get());
  mb->rtti_tag = d ? d->tag() : 0u;

  /* Polymorphic C++17 exception + RAII cleanup + 40-iteration >32-CSA stress loop. */
  uint32_t eh_poly = 0u;
  g_eh_guard_trace = 0u;
  try {
    raise_derived(0xE100u);
  } catch (const HilExBase &e) {
    eh_poly = e.code() + g_eh_guard_trace;
  }
  uint32_t eh_loop = 0u;
  for (volatile uint32_t i = 1u; i <= 40u; ++i) {
    try {
      uint32_t iv = i;
      raise_u32(iv);
    } catch (uint32_t v) {
      eh_loop += v;
    }
  }
  mb->eh_val = eh_poly + eh_loop;

  volatile int sj = setjmp(g_jb);
  if (sj == 0)
    jump_back();
  mb->setjmp_val = static_cast<uint32_t>(sj);

  volatile double arg = 0.5;
  double df = sin(arg) * 1000.0 + sqrt(arg + 15.5);
  mb->dfpu_int = static_cast<uint32_t>(static_cast<int32_t>(df));

  errno = 17;
  mb->errno_val = static_cast<uint32_t>(errno);
  __asm__ volatile("dsync" ::: "memory");
  mb->magic = 0xC11C1701u;
  return 0;
}
