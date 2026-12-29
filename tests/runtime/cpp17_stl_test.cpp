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

extern "C" {
void *malloc(size_t);
void free(void *);
}

void *operator new(size_t sz) { return malloc(sz ? sz : 1u); }
void operator delete(void *p) noexcept { free(p); }
void operator delete(void *p, size_t) noexcept { free(p); }

static int check_atomic() {
  static_assert(std::atomic<uint32_t>::is_always_lock_free, "32-bit atomic must be lock-free");
  static_assert(!std::atomic<uint64_t>::is_always_lock_free, "64-bit atomic must respect max_atomic_width=32");

  std::atomic<uint32_t> a32(10u);
  if (a32.fetch_add(5u) != 10u || a32.load() != 15u)
    return 1;
  uint32_t exp = 15u;
  if (!a32.compare_exchange_strong(exp, 42u) || a32.load() != 42u)
    return 2;

  std::atomic<uint64_t> a64(100ULL);
  if (a64.fetch_add(23ULL) != 100ULL || a64.load() != 123ULL)
    return 3;

  std::atomic_flag fl = ATOMIC_FLAG_INIT;
  if (fl.test_and_set() || !fl.test_and_set())
    return 4;
  fl.clear();
  if (fl.test_and_set())
    return 5;
  return 0;
}

static int check_ratio_chrono() {
  using R = std::ratio_add<std::ratio<1, 3>, std::ratio<1, 6>>;
  static_assert(R::num == 1 && R::den == 2, "1/3 + 1/6 == 1/2");
  static_assert(std::ratio_less_v<std::milli, std::kilo>);

  using namespace std::chrono;
  using namespace std::chrono_literals;
  auto d = 2_s + 500_ms;
  if (duration_cast<milliseconds>(d).count() != 2500)
    return 10;
  auto tp0 = steady_clock::time_point(1000_ms);
  auto tp1 = tp0 + 250_ms;
  if (duration_cast<milliseconds>(tp1 - tp0).count() != 250)
    return 11;
  return 0;
}

static int check_charconv() {
  char buf[32];
  auto r1 = std::to_chars(buf, buf + sizeof(buf), -123456);
  if (r1.ec != std::errc{} || static_cast<size_t>(r1.ptr - buf) != 7u)
    return 20;
  int parsed = 0;
  auto r2 = std::from_chars(buf, r1.ptr, parsed);
  if (r2.ec != std::errc{} || parsed != -123456)
    return 21;

  auto r3 = std::to_chars(buf, buf + sizeof(buf), 0x2au, 16);
  if (r3.ec != std::errc{} || buf[0] != '2' || buf[1] != 'a')
    return 22;
  unsigned int up = 0u;
  auto r4 = std::from_chars(buf, r3.ptr, up, 16);
  if (r4.ec != std::errc{} || up != 0x2au)
    return 23;
  return 0;
}

static int check_mutex() {
  std::mutex m1;
  std::mutex m2;
  {
    std::lock_guard<std::mutex> lg(m1);
    if (m1.try_lock())
      return 30;
  }
  {
    std::unique_lock<std::mutex> ul(m1, std::defer_lock);
    if (ul.owns_lock() || !ul.try_lock() || !ul.owns_lock())
      return 31;
    ul.unlock();
    if (ul.owns_lock())
      return 32;
  }
  {
    std::scoped_lock<std::mutex, std::mutex> sl(m1, m2);
    if (m1.try_lock() || m2.try_lock())
      return 33;
  }
  std::recursive_mutex rm;
  {
    std::lock_guard<std::recursive_mutex> g1(rm);
    std::lock_guard<std::recursive_mutex> g2(rm);
  }
  std::once_flag once;
  int count = 0;
  for (int i = 0; i < 4; ++i)
    std::call_once(once, [&count]() { ++count; });
  if (count != 1)
    return 34;
  return 0;
}

static int check_containers_and_sstream() {
  std::vector<int> v = {3, 1, 4};
  v.push_back(1);
  v.emplace_back(5);
  v.insert(v.begin() + 1, 9);
  if (v.size() != 6u || v[1] != 9 || v.back() != 5)
    return 40;
  v.erase(v.begin() + 1);
  if (v.size() != 5u || v[1] != 1)
    return 41;

  std::string s("RustAuto");
  s += "-";
  s += std::to_string(17);
  if (s != "RustAuto-17" || s.find("17") != 9u || std::stoi(s.substr(9)) != 17)
    return 42;

  std::deque<int> dq;
  dq.push_back(20);
  dq.push_front(10);
  dq.push_back(30);
  if (dq.size() != 3u || dq.front() != 10 || dq[1] != 20 || dq.back() != 30)
    return 43;
  dq.pop_front();
  if (dq.front() != 20)
    return 44;

  std::list<int> lst = {1, 2, 3};
  lst.push_front(0);
  lst.remove(2);
  if (lst.size() != 3u || lst.front() != 0 || lst.back() != 3)
    return 45;

  std::map<std::string, int> mp;
  mp["beta"] = 2;
  mp["alpha"] = 1;
  mp["gamma"] = 3;
  if (mp.size() != 3u || mp.begin()->first != "alpha" || mp.at("gamma") != 3)
    return 46;
  mp.erase("beta");
  if (mp.size() != 2u || mp.count("beta") != 0u)
    return 47;

  std::set<int> st = {50, 10, 30, 10, 20, 40};
  if (st.size() != 5u || *st.begin() != 10 || st.count(30) != 1u)
    return 48;
  st.erase(30);
  if (st.size() != 4u || *st.lower_bound(25) != 40)
    return 49;

  std::unordered_map<std::string, int> um;
  for (int i = 0; i < 20; ++i)
    um["k" + std::to_string(i)] = i * 10;
  if (um.size() != 20u || um.at("k15") != 150)
    return 50;
  um.erase("k15");
  if (um.count("k15") != 0u)
    return 51;

  std::ostringstream oss;
  oss << "val=" << 42 << " hex=" << std::hex << 0x2au;
  if (oss.str() != "val=42 hex=2a")
    return 52;

  std::istringstream iss("sensor -17 3.5");
  std::string tag;
  int ival = 0;
  double dval = 0.0;
  iss >> tag >> ival >> dval;
  if (!iss || tag != "sensor" || ival != -17 || dval < 3.49 || dval > 3.51)
    return 53;

  std::stringstream ss;
  ss << 123 << " " << "ok";
  int n = 0;
  std::string tok;
  ss >> n >> tok;
  if (n != 123 || tok != "ok")
    return 54;

#ifdef __cpp_exceptions
  bool caught = false;
  try {
    (void)v.at(999u);
  } catch (const std::out_of_range &) {
    caught = true;
  }
  if (!caught)
    return 55;
#endif

  return 0;
}

int main() {
  int rc = check_atomic();
  if (rc) return rc;
  rc = check_ratio_chrono();
  if (rc) return rc;
  rc = check_charconv();
  if (rc) return rc;
  rc = check_mutex();
  if (rc) return rc;
  rc = check_containers_and_sstream();
  if (rc) return rc;
  return 0;
}
