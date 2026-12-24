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
  __asm__ volatile("stsr 0, %0, 2" : "=r"(id));
  return id & 0x7u;
}

__attribute__((section(".sdata"))) volatile uint32_t g_sda_gp = 0x5A1E0000u;

struct HilBase {
  virtual ~HilBase() = default;
  virtual uint32_t tag() const = 0;
};

struct HilDerived final : public HilBase {
  uint32_t v_;
  explicit HilDerived(uint32_t v) : v_(v) {}
  uint32_t tag() const override { return v_; }
};

struct HilMailbox {
  uint32_t magic;
  uint32_t core_id;
  uint32_t sda_val;
  uint32_t rtti_tag;
  uint32_t eh_val;
  uint32_t setjmp_val;
  uint32_t dfpu_int;
  uint32_t errno_val;
};

static jmp_buf g_jb;

static void jump_back(void) { longjmp(g_jb, 42); }

__attribute__((noinline)) static void raise_val(uint32_t v) { throw v; }

int main() {
  volatile HilMailbox *mb = reinterpret_cast<volatile HilMailbox *>(__MAILBOX_BEGIN);
  mb->core_id = _rustauto_core_id();
  mb->sda_val = g_sda_gp;

  std::unique_ptr<HilBase> obj(new HilDerived(0xBEEFu));
  auto *d = dynamic_cast<HilDerived *>(obj.get());
  mb->rtti_tag = d ? d->tag() : 0u;

  uint32_t caught = 0u;
  try {
    raise_val(0xE171u);
  } catch (uint32_t v) {
    caught = v;
  }
  mb->eh_val = caught;

  volatile int sj = setjmp(g_jb);
  if (sj == 0)
    jump_back();
  mb->setjmp_val = static_cast<uint32_t>(sj);

  volatile double arg = 0.5;
  double df = sin(arg) * 1000.0 + sqrt(arg + 15.5);
  mb->dfpu_int = static_cast<uint32_t>(static_cast<int32_t>(df));

  errno = 23;
  mb->errno_val = static_cast<uint32_t>(errno);
  mb->magic = 0xC11C1702u;
  return 0;
}
