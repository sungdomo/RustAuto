#include <cinttypes>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <new>

/* Contiguous 64 KiB static heap backing __HEAP_BEGIN .. __HEAP_END. */
__asm__(
    ".bss\n"
    ".balign 16\n"
    ".globl __HEAP_BEGIN\n"
    "__HEAP_BEGIN:\n"
    ".space 65536\n"
    ".globl __HEAP_END\n"
    "__HEAP_END:\n"
    ".previous\n");

struct alignas(64) DmaBuffer64 {
  uint32_t tag;
  uint8_t payload[60];
};

struct alignas(256) SimdFrame256 {
  uint64_t lanes[4];
};

static int fail(int code) { return code; }

int main() {
  /* std::aligned_alloc via <cstdlib> */
  void *raw = std::aligned_alloc(128u, 256u);
  if (!raw || (reinterpret_cast<uintptr_t>(raw) & 127u) != 0u)
    return fail(1);
  std::memset(raw, 0x3Cu, 256u);
  std::free(raw);

  /* Nudge heap offset so over-aligned new exercises leading-prefix splitting */
  void *nudge = std::malloc(16u);
  if (!nudge)
    return fail(2);

  /* C++17 over-aligned scalar new / delete */
  DmaBuffer64 *buf = new DmaBuffer64{};
  if (!buf || (reinterpret_cast<uintptr_t>(buf) & 63u) != 0u)
    return fail(3);
  buf->tag = 0x12345678u;
  if (buf->tag != 0x12345678u)
    return fail(4);
  delete buf;

  /* C++17 over-aligned array new[] / delete[] */
  SimdFrame256 *frames = new SimdFrame256[3];
  if (!frames || (reinterpret_cast<uintptr_t>(frames) & 255u) != 0u)
    return fail(5);
  for (int i = 0; i < 3; ++i)
    frames[i].lanes[0] = static_cast<uint64_t>(0x100u + i);
  if (frames[2].lanes[0] != 0x102u)
    return fail(6);
  delete[] frames;

  /* C++17 over-aligned nothrow new (success and OOM returning nullptr) */
  SimdFrame256 *nt_ok = new (std::nothrow) SimdFrame256{};
  if (!nt_ok || (reinterpret_cast<uintptr_t>(nt_ok) & 255u) != 0u)
    return fail(7);
  delete nt_ok;

  void *nt_oom = ::operator new(128u * 1024u, std::align_val_t{256u}, std::nothrow);
  if (nt_oom != nullptr)
    return fail(8);

  /* Non-multiple size passed directly to aligned operator new */
  void *odd_sz = ::operator new(17u, std::align_val_t{64u}, std::nothrow);
  if (!odd_sz || (reinterpret_cast<uintptr_t>(odd_sz) & 63u) != 0u)
    return fail(9);
  ::operator delete(odd_sz, 17u, std::align_val_t{64u});

  std::free(nudge);

  /* <cinttypes> std:: exports */
  if (std::imaxabs(-9876543210LL) != 9876543210LL)
    return fail(10);
  std::imaxdiv_t dv = std::imaxdiv(10000000007LL, 1000LL);
  if (dv.quot != 10000000LL || dv.rem != 7LL)
    return fail(11);
  char *end = nullptr;
  if (std::strtoimax("-42", &end, 10) != -42 || *end != '\0')
    return fail(12);
  if (std::strtoumax("0xFF", &end, 0) != 255u || *end != '\0')
    return fail(13);

  return 0;
}
