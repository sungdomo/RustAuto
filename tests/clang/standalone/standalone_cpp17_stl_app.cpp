#include <atomic>
#include <charconv>
#include <chrono>
#include <cstdint>
#include <deque>
#include <list>
#include <map>
#include <mutex>
#include <ratio>
#include <set>
#include <sstream>
#include <string>
#include <unordered_map>
#include <vector>

static uint32_t hash_u32(uint32_t h, uint32_t v) {
  return (h ^ v) * 16777619u;
}

int main() {
  uint32_t h = 2166136261u;

  /* <atomic> */
  static_assert(sizeof(std::atomic<uint64_t>) == sizeof(uint64_t),
                "std::atomic<uint64_t> must match uint64_t size (no embedded lock)");
  static_assert(alignof(std::atomic<uint64_t>) >= alignof(uint64_t) &&
                    alignof(std::atomic<uint64_t>) == 8u,
                "std::atomic<uint64_t> must be 8-byte aligned for _Atomic uint64_t ABI parity");

  std::atomic<uint32_t> counter(10u);
  counter.fetch_add(7u);
  uint32_t expected = 17u;
  counter.compare_exchange_strong(expected, 25u);
  h = hash_u32(h, counter.load());

  std::atomic<uint64_t> counter64(0x00000000FFFFFFF0ULL);
  counter64.fetch_add(0x20ULL);
  counter64.fetch_sub(0x10ULL);
  uint64_t exp64 = 0x0000000100000000ULL;
  if (!counter64.compare_exchange_strong(exp64, 0x00000001000000A5ULL))
    return 1;
  counter64.fetch_or(0x0000000000000F00ULL);
  counter64.fetch_and(0x0000000100000FFFULL);
  counter64.fetch_xor(0x0000000000000055ULL);
  uint64_t prev64 = counter64.exchange(1234ULL);
  counter64.store(prev64);
  uint64_t val64 = counter64.load();
  h = hash_u32(h, static_cast<uint32_t>((val64 >> 32) ^ val64));

  /* <ratio> + <chrono> */
  using SumRatio = std::ratio_add<std::ratio<1, 4>, std::ratio<1, 2>>;
  h = hash_u32(h, static_cast<uint32_t>(SumRatio::num * 10 + SumRatio::den));
  using namespace std::chrono;
  auto dur = seconds(3) + milliseconds(250);
  h = hash_u32(h, static_cast<uint32_t>(duration_cast<milliseconds>(dur).count()));

  /* <charconv> */
  char cbuf[32];
  auto tc = std::to_chars(cbuf, cbuf + sizeof(cbuf), -9876);
  int parsed = 0;
  auto fc = std::from_chars(cbuf, tc.ptr, parsed);
  if (tc.ec != std::errc{} || fc.ec != std::errc{} || parsed != -9876)
    return 1;
  h = hash_u32(h, static_cast<uint32_t>(parsed));

  /* <mutex> */
  std::mutex mtx;
  {
    std::lock_guard<std::mutex> guard(mtx);
    h = hash_u32(h, 0x10C4u);
  }
  std::once_flag of;
  int once_val = 0;
  std::call_once(of, [&once_val]() { once_val = 42; });
  std::call_once(of, [&once_val]() { once_val = 99; });
  h = hash_u32(h, static_cast<uint32_t>(once_val));

  /* <vector> + <string> */
  std::vector<int32_t> vec = {4, 8, 15, 16, 23, 42};
  vec.push_back(108);
  for (int32_t x : vec)
    h = hash_u32(h, static_cast<uint32_t>(x));

  std::string s = "ECU";
  s += "-";
  s += std::to_string(2026);
  for (char ch : s)
    h = hash_u32(h, static_cast<uint8_t>(ch));

  /* <deque> + <list> */
  std::deque<int32_t> dq;
  dq.push_back(20);
  dq.push_front(10);
  dq.push_back(30);
  h = hash_u32(h, static_cast<uint32_t>(dq.front() + dq[1] + dq.back()));

  std::list<int32_t> lst = {5, 10, 15};
  lst.remove(10);
  for (int32_t x : lst)
    h = hash_u32(h, static_cast<uint32_t>(x));

  /* <map> + <set> + <unordered_map> */
  std::map<std::string, int32_t> mp;
  mp["b"] = 20;
  mp["a"] = 10;
  mp["c"] = 30;
  for (const auto &kv : mp)
    h = hash_u32(h, static_cast<uint32_t>(kv.second));

  std::set<int32_t> st = {9, 3, 6, 3, 1};
  for (int32_t x : st)
    h = hash_u32(h, static_cast<uint32_t>(x));

  std::unordered_map<int32_t, int32_t> um;
  um[1] = 100;
  um[2] = 200;
  um[3] = 300;
  h = hash_u32(h, static_cast<uint32_t>(um.at(1) + um.at(2) + um.at(3)));

  /* <sstream> */
  std::ostringstream oss;
  oss << "id=" << 77 << " ok";
  std::istringstream iss(oss.str());
  std::string w1, w2;
  iss >> w1 >> w2;
  if (w1 != "id=77" || w2 != "ok")
    return 2;
  h = hash_u32(h, static_cast<uint32_t>(w1.size() * 13u + w2.size()));

#ifdef __cpp_exceptions
  bool caught = false;
  try {
    (void)vec.at(999u);
  } catch (const std::out_of_range &) {
    caught = true;
  }
  if (!caught)
    return 3;
  h = hash_u32(h, 0xE4CEu);
#endif

  return static_cast<int>((h % 120u) + 7u);
}
