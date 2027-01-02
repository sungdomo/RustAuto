#include <atomic>
#include <stdatomic.h>
#include <charconv>
#include <chrono>
#include <climits>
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

static size_t g_new_count = 0u;
static size_t g_delete_count = 0u;

void *operator new(size_t sz) {
  ++g_new_count;
  return malloc(sz ? sz : 1u);
}
void operator delete(void *p) noexcept {
  if (p)
    ++g_delete_count;
  free(p);
}
void operator delete(void *p, size_t) noexcept {
  if (p)
    ++g_delete_count;
  free(p);
}

static int check_atomic() {
  static_assert(std::atomic<uint32_t>::is_always_lock_free, "32-bit atomic must be lock-free");
  static_assert(!std::atomic<uint64_t>::is_always_lock_free, "64-bit atomic must respect max_atomic_width=32");
  static_assert(sizeof(std::atomic<uint64_t>) == sizeof(uint64_t),
                "std::atomic<uint64_t> must match uint64_t size (no embedded lock)");
  static_assert(alignof(std::atomic<uint64_t>) >= alignof(uint64_t) &&
                    alignof(std::atomic<uint64_t>) == 8u,
                "std::atomic<uint64_t> must be 8-byte aligned for _Atomic uint64_t ABI parity");
  static_assert(sizeof(_Atomic(uint64_t)) == sizeof(std::atomic<uint64_t>) &&
                    alignof(_Atomic(uint64_t)) == alignof(std::atomic<uint64_t>),
                "<stdatomic.h> _Atomic(uint64_t) in C++ must match std::atomic<uint64_t>");

  std::atomic<uint32_t> a32(10u);
  if (!a32.is_lock_free())
    return 1;
  if (a32.fetch_add(5u) != 10u || a32.load() != 15u)
    return 1;
  uint32_t exp = 15u;
  if (!a32.compare_exchange_strong(exp, 42u) || a32.load() != 42u)
    return 2;

  std::atomic<uint64_t> a64(100ULL);
  if (a64.is_lock_free())
    return 3;
  if (a64.fetch_add(23ULL) != 100ULL || a64.load() != 123ULL)
    return 3;
  if (a64.fetch_sub(23ULL) != 123ULL || a64.load() != 100ULL)
    return 3;
  if (a64.exchange(0x100000000ULL) != 100ULL || a64.load() != 0x100000000ULL)
    return 3;
  uint64_t exp64 = 1ULL;
  if (a64.compare_exchange_strong(exp64, 2ULL) || exp64 != 0x100000000ULL)
    return 3;
  if (!a64.compare_exchange_strong(exp64, 0x1000000F0ULL))
    return 3;
  if (a64.fetch_or(0x0FULL) != 0x1000000F0ULL ||
      a64.fetch_and(0x100000055ULL) != 0x1000000FFULL ||
      a64.fetch_xor(0x0FULL) != 0x100000055ULL ||
      a64.load() != 0x10000005AULL)
    return 3;
  a64.store(0xDEADBEEFCAFEBABEULL);
  if (a64.load() != 0xDEADBEEFCAFEBABEULL)
    return 3;

  struct Wide16 {
    uint64_t lo;
    uint64_t hi;
  };
  static_assert(!std::atomic<Wide16>::is_always_lock_free,
                "16-byte atomic must remain lock-based");
  std::atomic<Wide16> w16(Wide16{1ULL, 2ULL});
  if (w16.is_lock_free())
    return 6;
  Wide16 wexp{1ULL, 2ULL};
  if (!w16.compare_exchange_strong(wexp, Wide16{3ULL, 4ULL}))
    return 6;
  Wide16 wcur = w16.load();
  if (wcur.lo != 3ULL || wcur.hi != 4ULL)
    return 6;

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

  /* istringstream 32-bit and 64-bit integer extractions across dec, hex, oct */
  {
    std::istringstream is32("-42 2147483647 4294967295 305419896");
    int si = 0;
    long sl = 0;
    unsigned int ui = 0u;
    unsigned long ul = 0UL;
    is32 >> si >> sl >> ui >> ul;
    if (!is32 || si != -42 || sl != 2147483647L || ui != 4294967295u || ul != 305419896UL)
      return 56;

    std::istringstream isbase("77 -077 ff 0x1a2b 12345678901234 18446744073709551615");
    int oct_pos = 0;
    long oct_neg = 0;
    unsigned int hex_u = 0u;
    unsigned long hex_ul = 0UL;
    long long sll = 0LL;
    unsigned long long ull = 0ULL;
    isbase >> std::oct >> oct_pos >> oct_neg >> std::hex >> hex_u >> hex_ul >> std::dec >> sll >> ull;
    if (!isbase || oct_pos != 63 || oct_neg != -63 || hex_u != 0xffu || hex_ul != 0x1a2bUL ||
        sll != 12345678901234LL || ull != 18446744073709551615ULL)
      return 57;

    /* Failure on non-numeric input preserves destination and sets failbit */
    std::istringstream isfail("not_a_num");
    int keep_i = 777;
    isfail >> keep_i;
    if (!isfail.fail() || isfail.eof() || keep_i != 777)
      return 58;

    /* Exhausted stream sets eofbit | failbit */
    std::istringstream iseof("   ");
    unsigned long keep_ul = 888UL;
    iseof >> keep_ul;
    if (!iseof.fail() || !iseof.eof() || keep_ul != 888UL)
      return 59;
  }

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

static int check_ordered_containers() {
  /* std::set: insertions, rotations, duplicates, bounds, bidirectional iter, copy/move, erase */
  std::set<int> s;
  if (!s.empty() || s.size() != 0u || s.begin() != s.end())
    return 60;

  const int keys[] = {50, 20, 80, 10, 30, 70, 90, 25, 35, 65, 75, 85, 95, 5, 15};
  for (int k : keys) {
    auto res = s.insert(k);
    if (!res.second || *res.first != k)
      return 61;
  }
  if (s.size() != 15u)
    return 62;

  /* Duplicate insertion via insert(lvalue), insert(rvalue), and emplace */
  int dup = 30;
  auto dup1 = s.insert(dup);
  auto dup2 = s.insert(70);
  auto dup3 = s.emplace(50);
  if (dup1.second || *dup1.first != 30 || dup2.second || *dup2.first != 70 ||
      dup3.second || *dup3.first != 50 || s.size() != 15u)
    return 63;

  /* Forward and reverse bidirectional iteration */
  const int expected[] = {5, 10, 15, 20, 25, 30, 35, 50, 65, 70, 75, 80, 85, 90, 95};
  size_t idx = 0u;
  for (auto it = s.begin(); it != s.end(); ++it, ++idx) {
    if (*it != expected[idx])
      return 64;
  }
  if (idx != 15u)
    return 65;

  {
    auto it = s.end();
    size_t ridx = 15u;
    while (it != s.begin()) {
      --it;
      --ridx;
      if (*it != expected[ridx])
        return 66;
    }
    if (ridx != 0u)
      return 67;
    /* Post-increment and post-decrement */
    auto p = s.begin();
    auto p0 = p++;
    if (*p0 != 5 || *p != 10)
      return 68;
    auto p1 = p--;
    if (*p1 != 10 || *p != 5)
      return 69;
  }

  /* lower_bound, upper_bound, find, count */
  if (*s.lower_bound(30) != 30 || *s.upper_bound(30) != 35 ||
      *s.lower_bound(31) != 35 || *s.upper_bound(31) != 35 ||
      *s.lower_bound(1) != 5 || s.lower_bound(100) != s.end() ||
      s.upper_bound(95) != s.end() || s.find(75) == s.end() ||
      *s.find(75) != 75 || s.find(42) != s.end() || s.count(42) != 0u)
    return 70;

  /* Copy and move semantics + swap */
  std::set<int> s_copy(s);
  if (s_copy.size() != 15u || *s_copy.begin() != 5)
    return 71;
  std::set<int> s_assigned;
  s_assigned.insert(999);
  s_assigned = s_copy;
  if (s_assigned.size() != 15u || s_assigned.count(999) != 0u)
    return 72;

  std::set<int> s_moved(std::move(s_copy));
  if (s_moved.size() != 15u || !s_copy.empty())
    return 73;
  std::set<int> s_move_assigned;
  s_move_assigned.insert(123);
  s_move_assigned = std::move(s_moved);
  if (s_move_assigned.size() != 15u || !s_moved.empty())
    return 74;

  std::set<int> s_other = {1, 2};
  s_move_assigned.swap(s_other);
  if (s_move_assigned.size() != 2u || s_other.size() != 15u)
    return 75;

  /* Erase across leaf (5), one-child, two-child (20, 50, 80), missing key, and iterator erase */
  if (s.erase(42) != 0u || s.erase(s.end()) != s.end())
    return 76;
  if (s.erase(5) != 1u || s.count(5) != 0u) /* leaf */
    return 77;
  auto next_it = s.erase(s.find(50)); /* two-child node with deeper successor 65 */
  if (next_it == s.end() || *next_it != 65 || s.count(50) != 0u)
    return 78;
  next_it = s.erase(s.find(20)); /* two-child node */
  if (next_it == s.end() || *next_it != 25 || s.count(20) != 0u)
    return 79;
  next_it = s.erase(s.find(80)); /* two-child node */
  if (next_it == s.end() || *next_it != 85 || s.count(80) != 0u)
    return 80;
  /* Erase remaining elements one by one from begin() */
  int prev = -1;
  while (!s.empty()) {
    int cur = *s.begin();
    if (cur <= prev)
      return 81;
    prev = cur;
    s.erase(s.begin());
  }
  if (!s.empty() || s.begin() != s.end())
    return 82;

  /* Custom comparator */
  std::set<int, std::greater<int>> desc = {1, 4, 2, 3};
  auto dit = desc.begin();
  if (*dit++ != 4 || *dit++ != 3 || *dit++ != 2 || *dit++ != 1 || dit != desc.end())
    return 83;

  /* std::map: insertion, duplicates, insert_or_assign, operator[], at, bounds, iter, copy/move, erase */
  std::map<int, int> m = {{50, 500}, {20, 200}, {80, 800}};
  if (m.size() != 3u || m.at(20) != 200)
    return 84;

  const int mkeys[] = {10, 30, 70, 90, 25, 35, 65, 75};
  for (int k : mkeys) {
    auto r = m.emplace(k, k * 10);
    if (!r.second || r.first->first != k || r.first->second != k * 10)
      return 85;
  }

  /* Duplicate insert must not overwrite value */
  auto mdup = m.insert({30, 9999});
  if (mdup.second || mdup.first->second != 300)
    return 86;

  /* insert_or_assign: update existing and insert new */
  auto ioa1 = m.insert_or_assign(30, 333);
  auto ioa2 = m.insert_or_assign(40, 400);
  if (ioa1.second || ioa1.first->second != 333 || !ioa2.second || ioa2.first->second != 400)
    return 87;

  /* operator[] and const/non-const at() */
  m[40] = 444;
  if (m[40] != 444 || m[99] != 0 || m.at(99) != 0)
    return 88;
  m.at(99) = 990;
  const std::map<int, int> &cm = m;
  if (cm.at(99) != 990 || cm.find(99) == cm.end() || cm.find(99)->second != 990)
    return 89;

#ifdef __cpp_exceptions
  bool map_at_caught = false;
  try {
    (void)m.at(12345);
  } catch (const std::out_of_range &) {
    map_at_caught = true;
  }
  if (!map_at_caught)
    return 90;

  bool cmap_at_caught = false;
  try {
    (void)cm.at(12345);
  } catch (const std::out_of_range &) {
    cmap_at_caught = true;
  }
  if (!cmap_at_caught)
    return 91;
#endif

  /* lower_bound, upper_bound, iterator -> const_iterator conversion, bidirectional iteration */
  if (m.lower_bound(30)->first != 30 || m.upper_bound(30)->first != 35 ||
      m.lower_bound(32)->first != 35 || m.upper_bound(99) != m.end())
    return 92;

  std::map<int, int>::iterator mit = m.find(30);
  mit->second = 300;
  std::map<int, int>::const_iterator cmit = mit;
  if (cmit->first != 30 || cmit->second != 300)
    return 93;

  {
    int last_k = -1;
    size_t cnt = 0u;
    for (auto it = cm.begin(); it != cm.end(); ++it) {
      if (it->first <= last_k)
        return 94;
      last_k = it->first;
      ++cnt;
    }
    if (cnt != m.size())
      return 95;
    auto rit = cm.end();
    int next_k = 10000;
    size_t rcnt = 0u;
    while (rit != cm.begin()) {
      --rit;
      if (rit->first >= next_k)
        return 96;
      next_k = rit->first;
      ++rcnt;
    }
    if (rcnt != m.size())
      return 97;
  }

  /* Copy, move, swap */
  std::map<int, int> m_copy(m);
  if (m_copy.size() != m.size() || m_copy.at(50) != 500)
    return 98;
  std::map<int, int> m_moved(std::move(m_copy));
  if (m_moved.size() != m.size() || !m_copy.empty())
    return 99;
  std::map<int, int> m_assign;
  m_assign = m_moved;
  if (m_assign.size() != m.size())
    return 100;
  std::map<int, int> m_move_assign;
  m_move_assign = std::move(m_moved);
  if (m_move_assign.size() != m.size() || !m_moved.empty())
    return 101;
  m_assign.swap(m_moved);
  if (!m_assign.empty() || m_moved.size() != m.size())
    return 102;

  /* Erase leaf (10), two-child (50, 20, 80), and remaining nodes */
  if (m.erase(12345) != 0u || m.erase(10) != 1u)
    return 103;
  auto mnext = m.erase(m.find(50));
  if (mnext == m.end() || mnext->first != 65 || m.count(50) != 0u)
    return 104;
  mnext = m.erase(m.find(20));
  if (mnext == m.end() || mnext->first != 25)
    return 105;
  mnext = m.erase(m.find(80));
  if (mnext == m.end() || mnext->first != 90)
    return 106;
  while (!m.empty())
    m.erase(m.begin());
  if (!m.empty() || m.size() != 0u)
    return 107;

  return 0;
}

struct CountingStrHash {
  static inline size_t calls = 0u;
  size_t operator()(const std::string &s) const noexcept {
    ++calls;
    return std::hash<std::string>{}(s);
  }
};

struct CountingIntLess {
  static inline size_t calls = 0u;
  bool operator()(int a, int b) const noexcept {
    ++calls;
    return a < b;
  }
};

struct ImmovableVal {
  int a;
  int b;
  ImmovableVal() : a(7), b(11) {}
  ImmovableVal(int x, int y) : a(x), b(y) {}
  ImmovableVal(const ImmovableVal &) = delete;
  ImmovableVal(ImmovableVal &&) = delete;
  ImmovableVal &operator=(const ImmovableVal &) = delete;
  ImmovableVal &operator=(ImmovableVal &&) = delete;
};

struct MoveOnlyVal {
  int v;
  bool moved_from = false;
  explicit MoveOnlyVal(int x) : v(x) {}
  MoveOnlyVal(const MoveOnlyVal &) = delete;
  MoveOnlyVal &operator=(const MoveOnlyVal &) = delete;
  MoveOnlyVal(MoveOnlyVal &&other) noexcept : v(other.v) { other.moved_from = true; }
  MoveOnlyVal &operator=(MoveOnlyVal &&other) noexcept {
    v = other.v;
    other.moved_from = true;
    return *this;
  }
};

static int check_probe_before_alloc_and_hash_reuse() {
  /* 1. unordered_map: 1 hash per op and 0 alloc/free on duplicates */
  {
    std::unordered_map<std::string, int, CountingStrHash> um;
    const std::string k1("telemetry_rpm");
    const std::string k2("telemetry_temp");
    const std::string k3("telemetry_volt");
    const std::string k4("telemetry_curr");
    const std::string k5("telemetry_gear");

    CountingStrHash::calls = 0u;
    um[k1] = 100;
    if (CountingStrHash::calls != 1u || um[k1] != 100 || CountingStrHash::calls != 2u)
      return 110;

    CountingStrHash::calls = 0u;
    auto r1 = um.insert_or_assign(k2, 200);
    if (!r1.second || r1.first->second != 200 || CountingStrHash::calls != 1u)
      return 111;
    auto r2 = um.insert_or_assign(k2, 205);
    if (r2.second || r2.first->second != 205 || CountingStrHash::calls != 2u)
      return 112;

    CountingStrHash::calls = 0u;
    auto r3 = um.try_emplace(k3, 300);
    if (!r3.second || r3.first->second != 300 || CountingStrHash::calls != 1u)
      return 113;

    CountingStrHash::calls = 0u;
    std::pair<const std::string, int> kv4(k4, 400);
    auto r4 = um.insert(kv4);
    if (!r4.second || r4.first->second != 400 || CountingStrHash::calls != 1u)
      return 114;

    CountingStrHash::calls = 0u;
    auto r5 = um.emplace(k5, 500);
    if (!r5.second || r5.first->second != 500 || CountingStrHash::calls != 1u)
      return 115;

    /* Generic emplace path (const char* -> std::string) also hashes once */
    CountingStrHash::calls = 0u;
    auto r6 = um.emplace("telemetry_generic", 600);
    if (!r6.second || r6.first->second != 600 || CountingStrHash::calls != 1u)
      return 116;

    /* Duplicate operations must perform 0 new/delete and 1 hash each */
    size_t news_before = g_new_count;
    size_t dels_before = g_delete_count;
    CountingStrHash::calls = 0u;

    if (um.insert(kv4).second)
      return 117;
    if (um.try_emplace(k3, 999).second || um.at(k3) != 300)
      return 118;
    if (um.emplace(k5, 999).second || um.at(k5) != 500)
      return 119;
    if (um.emplace(kv4).second)
      return 120;
    if (um.insert_or_assign(k2, 210).second || um.at(k2) != 210)
      return 121;
    if (um[k1] != 100)
      return 122;

    if (g_new_count != news_before || g_delete_count != dels_before)
      return 123;
    if (CountingStrHash::calls != 9u) /* 6 ops + 3 at() calls */
      return 124;
  }

  /* 2. unordered_map: duplicate lookup at load-factor threshold must not rehash */
  {
    std::unordered_map<int, int> um;
    for (int i = 0; i < 6; ++i)
      um.try_emplace(i, i * 10);
    if (um.bucket_count() != 8u || um.size() != 6u)
      return 125;

    size_t news_before = g_new_count;
    size_t dels_before = g_delete_count;
    std::pair<const int, int> dup_kv(3, 999);
    if (um.insert(dup_kv).second || um.try_emplace(2, 999).second ||
        um.emplace(1, 999).second || um.insert_or_assign(0, 42).second || um[4] != 40)
      return 126;
    if (um.bucket_count() != 8u || g_new_count != news_before || g_delete_count != dels_before)
      return 127;
  }

  /* 3. map & set: 0 new/delete on duplicate insertions */
  {
    std::map<std::string, int> mp;
    const std::string mk1("alpha_key");
    const std::string mk2("beta_key");
    const std::string mk3("gamma_key");
    mp.try_emplace(mk1, 1);
    mp.insert_or_assign(mk2, 2);
    mp[mk3] = 3;

    std::pair<const std::string, int> mkv(mk1, 99);
    size_t news_before = g_new_count;
    size_t dels_before = g_delete_count;
    if (mp.insert(mkv).second || mp.try_emplace(mk2, 99).second ||
        mp.emplace(mk3, 99).second || mp.emplace(mkv).second ||
        mp.insert_or_assign(mk2, 22).second || mp[mk1] != 1)
      return 128;
    if (g_new_count != news_before || g_delete_count != dels_before || mp.at(mk2) != 22)
      return 129;

    std::set<std::string> st;
    st.insert(mk1);
    st.insert(mk2);
    st.emplace(mk3);
    news_before = g_new_count;
    dels_before = g_delete_count;
    if (st.insert(mk1).second || st.emplace(mk2).second || st.insert(std::string(mk3)).second)
      return 130;
    /* Note: temporary std::string(mk3) may allocate for the string itself if heap-allocated,
       so check lvalue duplicates separately with zero allocations. */
    (void)news_before;
    (void)dels_before;

    news_before = g_new_count;
    dels_before = g_delete_count;
    std::string mk3_copy(mk3);
    size_t after_str_news = g_new_count;
    size_t after_str_dels = g_delete_count;
    if (st.insert(mk1).second || st.insert(std::move(mk3_copy)).second || st.emplace(mk2).second)
      return 131;
    if (g_new_count != after_str_news || g_delete_count != after_str_dels)
      return 132;
    if (mk3_copy != mk3) /* rvalue duplicate must not be moved from */
      return 133;
  }

  /* 4. Non-copyable / immovable mapped types with operator[] and try_emplace */
  {
    std::unordered_map<int, ImmovableVal> uim;
    auto &v0 = uim[1];
    if (v0.a != 7 || v0.b != 11)
      return 134;
    auto r1 = uim.try_emplace(2, 30, 40);
    if (!r1.second || r1.first->second.a != 30 || r1.first->second.b != 40)
      return 135;
    auto r2 = uim.try_emplace(2, 99, 99);
    if (r2.second || r2.first->second.a != 30 || r2.first->second.b != 40)
      return 136;

    std::map<int, ImmovableVal> mim;
    auto &mv0 = mim[1];
    if (mv0.a != 7 || mv0.b != 11)
      return 137;
    auto mr1 = mim.try_emplace(2, 50, 60);
    if (!mr1.second || mr1.first->second.a != 50 || mr1.first->second.b != 60)
      return 138;
    auto mr2 = mim.try_emplace(2, 99, 99);
    if (mr2.second || mr2.first->second.a != 50 || mr2.first->second.b != 60)
      return 139;
  }

  /* 5. Move-only mapped type: try_emplace must not move key or value on hit */
  {
    std::unordered_map<std::string, MoveOnlyVal> umo;
    std::string k("engine_load_key");
    MoveOnlyVal v1(10);
    auto r1 = umo.try_emplace(k, std::move(v1));
    if (!r1.second || !v1.moved_from || r1.first->second.v != 10)
      return 140;

    std::string dup_k("engine_load_key");
    MoveOnlyVal v2(20);
    auto r2 = umo.try_emplace(std::move(dup_k), std::move(v2));
    if (r2.second || v2.moved_from || dup_k != "engine_load_key" || r2.first->second.v != 10)
      return 141;

    auto r3 = umo.insert_or_assign(std::move(dup_k), std::move(v2));
    if (r3.second || !v2.moved_from || dup_k != "engine_load_key" || r3.first->second.v != 20)
      return 142;

    std::map<std::string, MoveOnlyVal> mmo;
    MoveOnlyVal mv1(10);
    auto mr1 = mmo.try_emplace(k, std::move(mv1));
    if (!mr1.second || !mv1.moved_from || mr1.first->second.v != 10)
      return 143;

    std::string mdup_k("engine_load_key");
    MoveOnlyVal mv2(20);
    auto mr2 = mmo.try_emplace(std::move(mdup_k), std::move(mv2));
    if (mr2.second || mv2.moved_from || mdup_k != "engine_load_key" || mr2.first->second.v != 10)
      return 144;

    auto mr3 = mmo.insert_or_assign(std::move(mdup_k), std::move(mv2));
    if (mr3.second || !mv2.moved_from || mdup_k != "engine_load_key" || mr3.first->second.v != 20)
      return 145;
  }

  /* 6. map::operator[] and map::insert_or_assign miss comparisons match map::emplace (1.00x) */
  {
    constexpr int kCount = 64;
    std::map<int, int, CountingIntLess> m_emp;
    CountingIntLess::calls = 0u;
    for (int i = 0; i < kCount; ++i)
      m_emp.emplace((i * 37) % 1000, i);
    size_t emp_cmps = CountingIntLess::calls;

    std::map<int, int, CountingIntLess> m_sub;
    CountingIntLess::calls = 0u;
    for (int i = 0; i < kCount; ++i)
      m_sub[(i * 37) % 1000] = i;
    size_t sub_cmps = CountingIntLess::calls;

    std::map<int, int, CountingIntLess> m_ioa;
    CountingIntLess::calls = 0u;
    for (int i = 0; i < kCount; ++i)
      m_ioa.insert_or_assign((i * 37) % 1000, i);
    size_t ioa_cmps = CountingIntLess::calls;

    if (emp_cmps == 0u || sub_cmps != emp_cmps || ioa_cmps != emp_cmps)
      return 146;
  }

  return 0;
}

static int check_batch2_edge_cases() {
  // string self-substring assignment & non-null non-const data()
  std::string empty_s;
  if (!empty_s.data())
    return 150;
  std::string s("abcdef");
  s = s.c_str() + 2;
  if (s != "cdef")
    return 151;
  s = std::string_view(s.c_str() + 1, 2u);
  if (s != "de")
    return 152;

  // vector::assign and vector::resize aliasing self element
  std::vector<int> v = {42, 7, 9};
  v.assign(5u, v[0]);
  if (v.size() != 5u || v[0] != 42 || v[4] != 42)
    return 153;
  v.resize(12u, v[2]);
  if (v.size() != 12u || v[11] != 42)
    return 154;

  // deque wrap-around indexing with bitmask
  std::deque<int> dq;
  for (int i = 0; i < 6; ++i)
    dq.push_back(i);
  for (int i = 0; i < 4; ++i)
    dq.pop_front();
  for (int i = 6; i < 12; ++i)
    dq.push_back(i);
  if (dq.size() != 8u || dq.front() != 4 || dq.back() != 11)
    return 155;
  return 0;
}

static int check_string_sso_and_fast_paths() {
  /* 1. SSO boundary sizes (0, 1, 15, 16, 64) and allocation counts */
  {
    size_t news = g_new_count;
    size_t dels = g_delete_count;
    {
      std::string s0;
      std::string s1("a");
      std::string s15("123456789abcdef");
      if (!s0.empty() || s0.size() != 0u || s0.capacity() != 15u || s0.c_str()[0] != '\0')
        return 160;
      if (s1.size() != 1u || s1 != "a" || s1.capacity() != 15u)
        return 161;
      if (s15.size() != 15u || s15 != "123456789abcdef" || s15.capacity() != 15u)
        return 162;
      /* Empty non-const data() must return non-null without allocating */
      char *p0 = s0.data();
      if (!p0 || p0[0] != '\0')
        return 163;
      /* Fill constructor, resize, and append(count, ch) within SSO */
      std::string sf(15u, 'z');
      if (sf != "zzzzzzzzzzzzzzz")
        return 164;
      s0.resize(10u, 'x');
      s0.append(5u, 'y');
      if (s0 != "xxxxxxxxxxyyyyy")
        return 165;
    }
    if (g_new_count != news || g_delete_count != dels)
      return 166;

    /* 16 and 64 bytes transition to heap (1 alloc each, balanced delete) */
    news = g_new_count;
    dels = g_delete_count;
    {
      std::string s16("0123456789abcdef");
      std::string s64(64u, 'q');
      if (s16.size() != 16u || s16 != "0123456789abcdef" || s16.capacity() < 16u)
        return 167;
      if (s64.size() != 64u || s64[0] != 'q' || s64[63] != 'q' || s64.c_str()[64] != '\0')
        return 168;
      if (g_new_count != news + 2u)
        return 169;
    }
    if (g_delete_count != dels + 2u)
      return 170;
  }

  /* 2. Move constructor, move assignment, and swap across inline and heap states */
  {
    /* SSO -> SSO move construct & move assign */
    size_t news = g_new_count;
    std::string a("short_a");
    const char *a_old_ptr = a.data();
    std::string b(std::move(a));
    if (b != "short_a" || !a.empty() || b.data() == a_old_ptr)
      return 171;
    a = "reused_a";
    if (a != "reused_a" || b != "short_a")
      return 172;
    b = std::move(a);
    if (b != "reused_a" || !a.empty() || g_new_count != news)
      return 173;

    /* Heap -> Heap move construct & move assign */
    std::string h1("heap_string_exceeding_fifteen_chars_1");
    const char *h1_ptr = h1.data();
    std::string h2(std::move(h1));
    if (h2.data() != h1_ptr || !h1.empty() || h1.capacity() != 15u)
      return 174;
    std::string h3("heap_string_exceeding_fifteen_chars_3");
    const char *h2_ptr = h2.data();
    h3 = std::move(h2);
    if (h3.data() != h2_ptr || !h2.empty() || h3 != "heap_string_exceeding_fifteen_chars_1")
      return 175;

    /* Heap <- SSO and SSO <- Heap move assign */
    std::string s_in("inline_val");
    h3 = std::move(s_in);
    if (h3 != "inline_val" || h3.capacity() != 15u || !s_in.empty())
      return 176;
    std::string h4("another_heap_string_longer_than_15");
    const char *h4_ptr = h4.data();
    s_in = std::move(h4);
    if (s_in.data() != h4_ptr || !h4.empty() || h4.capacity() != 15u)
      return 177;

    /* swap across all 4 combinations: SSO<->SSO, SSO<->heap, heap<->SSO, heap<->heap */
    std::string sw_s1("aaa"), sw_s2("bbbbbb");
    sw_s1.swap(sw_s2);
    if (sw_s1 != "bbbbbb" || sw_s2 != "aaa")
      return 178;

    std::string sw_h1("heap_one_0123456789abcdef");
    const char *sw_h1_ptr = sw_h1.data();
    sw_s1.swap(sw_h1); /* SSO <-> heap */
    if (sw_s1 != "heap_one_0123456789abcdef" || sw_s1.data() != sw_h1_ptr ||
        sw_h1 != "bbbbbb" || sw_h1.capacity() != 15u)
      return 179;

    sw_s1.swap(sw_h1); /* heap <-> SSO */
    if (sw_h1 != "heap_one_0123456789abcdef" || sw_h1.data() != sw_h1_ptr ||
        sw_s1 != "bbbbbb" || sw_s1.capacity() != 15u)
      return 180;

    std::string sw_h2("heap_two_fedcba9876543210");
    const char *sw_h2_ptr = sw_h2.data();
    sw_h1.swap(sw_h2); /* heap <-> heap */
    if (sw_h1.data() != sw_h2_ptr || sw_h2.data() != sw_h1_ptr ||
        sw_h1 != "heap_two_fedcba9876543210" || sw_h2 != "heap_one_0123456789abcdef")
      return 181;
  }

  /* 3. Capacity reuse, self-assignment, overlapping slices, and nullptr safety */
  {
    std::string s;
    s.reserve(64u);
    const char *buf_ptr = s.data();
    const std::string src_long("012345678901234567890123456789");
    size_t news = g_new_count;
    size_t dels = g_delete_count;

    s = src_long;
    s = "short_again";
    s = "longer_cstr_that_fits_in_reserved_64_bytes_easily";
    s = std::string_view("string_view_assignment_reusing_heap_cap");
    if (s != "string_view_assignment_reusing_heap_cap" || s.data() != buf_ptr ||
        g_new_count != news || g_delete_count != dels)
      return 182;

    /* Self-assignment and overlapping slices in heap mode */
    s = static_cast<const std::string &>(s);
    if (s != "string_view_assignment_reusing_heap_cap")
      return 183;
    s = s.c_str() + 7;
    if (s != "view_assignment_reusing_heap_cap")
      return 184;
    s = std::string_view(s).substr(5u, 10u);
    if (s != "assignment")
      return 185;
    if (g_new_count != news || g_delete_count != dels)
      return 186;

    /* nullptr assignment resets to empty without allocation */
    const char *null_s = nullptr;
    s = null_s;
    if (!s.empty() || s.size() != 0u || s.c_str()[0] != '\0' ||
        g_new_count != news || g_delete_count != dels)
      return 187;

    /* Self-append in SSO and heap modes */
    std::string sa("abc");
    sa.append(sa.c_str(), sa.size());
    if (sa != "abcabc")
      return 188;
    std::string sh("0123456789abcdef");
    sh.append(sh.c_str() + 4, 8u);
    if (sh != "0123456789abcdef456789ab")
      return 189;
  }

  /* 4. All operator+ overloads: 0 allocs for short, <= 1 alloc for long, nullptr safe */
  {
    const std::string s_short("abc");
    const std::string s_long("0123456789abcdef");
    const char *null_s = nullptr;

    size_t news = g_new_count;
    {
      std::string r1 = s_short + s_short;
      std::string r2 = s_short + "def";
      std::string r3 = "xyz" + s_short;
      std::string r4 = s_short + '!';
      std::string r5 = s_short + null_s;
      std::string r6 = null_s + s_short;
      if (r1 != "abcabc" || r2 != "abcdef" || r3 != "xyzabc" ||
          r4 != "abc!" || r5 != "abc" || r6 != "abc")
        return 190;
    }
    if (g_new_count != news)
      return 191;

    news = g_new_count;
    {
      std::string r1 = s_long + s_long;
      if (r1 != "0123456789abcdef0123456789abcdef" || g_new_count != news + 1u)
        return 192;
      news = g_new_count;
      std::string r2 = s_long + "_tail_0123456789";
      if (r2 != "0123456789abcdef_tail_0123456789" || g_new_count != news + 1u)
        return 193;
      news = g_new_count;
      std::string r3 = "head_0123456789_" + s_long;
      if (r3 != "head_0123456789_0123456789abcdef" || g_new_count != news + 1u)
        return 194;
      news = g_new_count;
      std::string r4 = s_long + '!';
      if (r4 != "0123456789abcdef!" || g_new_count != news + 1u)
        return 195;
    }
  }

  /* 5. Integer to_string extremes and zero allocations for 32-bit ints */
  {
    size_t news = g_new_count;
    {
      std::string t0 = std::to_string(0);
      std::string tmin = std::to_string(INT_MIN);
      std::string tmax = std::to_string(INT_MAX);
      std::string tumax = std::to_string(UINT_MAX);
      if (t0 != "0" || tmin != "-2147483648" || tmax != "2147483647" || tumax != "4294967295")
        return 196;
    }
    if (g_new_count != news)
      return 197;

    if (std::to_string(0L) != "0" || std::to_string(-42L) != "-42" ||
        std::to_string(42UL) != "42")
      return 198;
    if (std::to_string(LLONG_MIN) != "-9223372036854775808" ||
        std::to_string(LLONG_MAX) != "9223372036854775807" ||
        std::to_string(ULLONG_MAX) != "18446744073709551615")
      return 199;
    std::string tf = std::to_string(1.5);
    if (tf.find("1.5") != 0u)
      return 200;
  }

  return 0;
}

struct TrackedObj {
  int val;
  static inline size_t copies = 0u;
  static inline size_t moves = 0u;
  static inline size_t live = 0u;

  explicit TrackedObj(int v = 0) : val(v) { ++live; }
  TrackedObj(const TrackedObj &o) : val(o.val) {
    ++copies;
    ++live;
  }
  TrackedObj(TrackedObj &&o) noexcept : val(o.val) {
    o.val = -1;
    ++moves;
    ++live;
  }
  TrackedObj &operator=(const TrackedObj &o) {
    val = o.val;
    ++copies;
    return *this;
  }
  TrackedObj &operator=(TrackedObj &&o) noexcept {
    val = o.val;
    o.val = -1;
    ++moves;
    return *this;
  }
  ~TrackedObj() { --live; }
};

#ifdef __cpp_exceptions
struct ThrowOnCopy {
  int val;
  static inline size_t countdown = 0u;
  static inline size_t live = 0u;

  explicit ThrowOnCopy(int v = 0) : val(v) { ++live; }
  ThrowOnCopy(const ThrowOnCopy &o) : val(o.val) {
    if (countdown > 0u) {
      --countdown;
      if (countdown == 0u)
        throw std::out_of_range("boom");
    }
    ++live;
  }
  ThrowOnCopy(ThrowOnCopy &&o) noexcept : val(o.val) { ++live; }
  ThrowOnCopy &operator=(const ThrowOnCopy &o) {
    if (countdown > 0u) {
      --countdown;
      if (countdown == 0u)
        throw std::out_of_range("boom");
    }
    val = o.val;
    return *this;
  }
  ThrowOnCopy &operator=(ThrowOnCopy &&o) noexcept {
    val = o.val;
    return *this;
  }
  ~ThrowOnCopy() { --live; }
};
#endif

static int check_vector_deque_perf_and_edge_cases() {
  /* 1. vector: 0 allocs on capacity-reusing copy & initializer_list assignment (trivial) */
  {
    std::vector<int> src = {10, 20, 30, 40, 50};
    std::vector<int> dst;
    dst.reserve(16u);
    dst.push_back(1);
    dst.push_back(2);

    size_t news0 = g_new_count;
    size_t dels0 = g_delete_count;
    dst = src;
    if (g_new_count != news0 || g_delete_count != dels0)
      return 210;
    if (dst.size() != 5u || dst.capacity() != 16u || dst[0] != 10 || dst[4] != 50)
      return 211;

    /* Shrink within capacity */
    dst = {7, 8};
    if (g_new_count != news0 || g_delete_count != dels0)
      return 212;
    if (dst.size() != 2u || dst[0] != 7 || dst[1] != 8)
      return 213;

    /* Assign empty initializer_list & empty vector without allocating */
    dst = {};
    if (g_new_count != news0 || g_delete_count != dels0 || !dst.empty())
      return 214;
    std::vector<int> empty_v;
    dst = empty_v;
    if (g_new_count != news0 || g_delete_count != dels0 || !dst.empty())
      return 215;

    /* Grow within existing capacity via initializer_list */
    dst = {1, 2, 3, 4, 5, 6, 7, 8};
    if (g_new_count != news0 || g_delete_count != dels0 || dst.size() != 8u || dst[7] != 8)
      return 216;

    /* Self-assignment must be a no-op with 0 allocations */
    std::vector<int> &self_ref = dst;
    dst = self_ref;
    if (g_new_count != news0 || g_delete_count != dels0 || dst.size() != 8u || dst[0] != 1)
      return 217;
  }

  /* 2. vector: 0 allocs on capacity-reusing assignment for non-trivial type */
  {
    TrackedObj::live = 0u;
    {
      std::vector<TrackedObj> src;
      for (int i = 0; i < 6; ++i)
        src.emplace_back(i * 10);
      std::vector<TrackedObj> dst;
      dst.reserve(10u);
      dst.emplace_back(1);
      dst.emplace_back(2);

      size_t news0 = g_new_count;
      size_t dels0 = g_delete_count;
      dst = src;
      if (g_new_count != news0 || g_delete_count != dels0 || dst.size() != 6u || dst[5].val != 50)
        return 218;

      /* Shrink within capacity */
      std::vector<TrackedObj> small;
      small.emplace_back(99);
      news0 = g_new_count;
      dels0 = g_delete_count;
      dst = small;
      if (g_new_count != news0 || g_delete_count != dels0 || dst.size() != 1u || dst[0].val != 99)
        return 219;

      /* Assign initializer_list within capacity */
      dst = {TrackedObj(3), TrackedObj(4), TrackedObj(5)};
      if (g_new_count != news0 || g_delete_count != dels0 || dst.size() != 3u || dst[2].val != 5)
        return 220;
    }
    if (TrackedObj::live != 0u)
      return 221;
  }

  /* 3. vector: single allocation on range ctor for pointers and random-access iterators,
        0 allocations for empty range, and SFINAE fallback for list/set iterators */
  {
    int arr[64];
    for (int i = 0; i < 64; ++i)
      arr[i] = i + 1;

    size_t news0 = g_new_count;
    std::vector<int> v_ptr(arr, arr + 64);
    if (g_new_count - news0 != 1u || v_ptr.size() != 64u || v_ptr[0] != 1 || v_ptr[63] != 64)
      return 222;

    const int *cptr = arr;
    news0 = g_new_count;
    std::vector<int> v_cptr(cptr, cptr + 64);
    if (g_new_count - news0 != 1u || v_cptr.size() != 64u || v_cptr[63] != 64)
      return 223;

    news0 = g_new_count;
    std::vector<int> v_empty(cptr, cptr);
    if (g_new_count != news0 || !v_empty.empty())
      return 224;

    /* Random-access iterator (deque::iterator) -> single allocation */
    std::deque<int> dq;
    for (int i = 0; i < 40; ++i)
      dq.push_back(i * 2);
    news0 = g_new_count;
    std::vector<int> v_dq(dq.begin(), dq.end());
    if (g_new_count - news0 != 1u || v_dq.size() != 40u || v_dq[0] != 0 || v_dq[39] != 78)
      return 225;

    /* Non-random-access iterators (list and set) -> SFINAE fallback */
    std::list<int> lst = {5, 10, 15, 20};
    std::vector<int> v_lst(lst.begin(), lst.end());
    if (v_lst.size() != 4u || v_lst[0] != 5 || v_lst[3] != 20)
      return 226;

    std::set<int> st = {30, 10, 20};
    std::vector<int> v_st(st.begin(), st.end());
    if (v_st.size() != 3u || v_st[0] != 10 || v_st[1] != 20 || v_st[2] != 30)
      return 227;
  }

  /* 4. vector: emplace/erase memmove edge cases + self-aliasing (trivial & non-trivial) */
  {
    std::vector<int> v = {1, 2, 3, 4};
    /* Self-aliasing insert & emplace triggering reallocation */
    v.insert(v.begin(), v[3]);
    if (v.size() != 5u || v[0] != 4 || v[1] != 1 || v[4] != 4)
      return 228;
    v.emplace(v.begin() + 2, v[0]);
    if (v.size() != 6u || v[2] != 4 || v[3] != 2)
      return 229;
    /* Erase last element (tail == 0) */
    auto it_end = v.erase(v.begin() + 5);
    if (it_end != v.end() || v.size() != 5u)
      return 230;
    /* Erase empty range */
    auto it_same = v.erase(v.begin() + 2, v.begin() + 2);
    if (it_same != v.begin() + 2 || v.size() != 5u)
      return 231;
    /* Erase range to end (tail == 0) */
    auto it_tail = v.erase(v.begin() + 3, v.end());
    if (it_tail != v.end() || v.size() != 3u || v[0] != 4 || v[1] != 1 || v[2] != 4)
      return 232;

    /* Non-trivial emplace & erase */
    TrackedObj::live = 0u;
    {
      std::vector<TrackedObj> nv;
      nv.emplace_back(10);
      nv.emplace_back(20);
      nv.emplace_back(30);
      nv.emplace(nv.begin() + 1, 15);
      if (nv.size() != 4u || nv[1].val != 15 || nv[3].val != 30)
        return 233;
      nv.erase(nv.begin() + 1, nv.begin() + 3);
      if (nv.size() != 2u || nv[0].val != 10 || nv[1].val != 30)
        return 234;
    }
    if (TrackedObj::live != 0u)
      return 235;
  }

  /* 5. deque: single allocation on initializer_list & copy ctor (wrapped & unwrapped),
        0 allocs on empty copy and capacity-reusing assignment */
  {
    size_t news0 = g_new_count;
    std::deque<int> dq_init = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12};
    if (g_new_count - news0 != 1u || dq_init.size() != 12u || dq_init[0] != 1 || dq_init[11] != 12)
      return 236;

    /* Create a wrapped ring buffer (head_ != 0 and elements wrap around cap_) */
    std::deque<int> wrapped;
    for (int i = 0; i < 20; ++i)
      wrapped.push_back(i);
    for (int i = 0; i < 13; ++i)
      wrapped.pop_front();
    for (int i = 20; i < 42; ++i)
      wrapped.push_back(i);
    /* wrapped now has 29 elements: 13..41, wrapped across cap_=32 */
    if (wrapped.size() != 29u || wrapped.front() != 13 || wrapped.back() != 41)
      return 237;

    news0 = g_new_count;
    std::deque<int> dq_copy(wrapped);
    if (g_new_count - news0 != 1u || dq_copy.size() != 29u)
      return 238;
    for (size_t i = 0u; i < 29u; ++i) {
      if (dq_copy[i] != static_cast<int>(13u + i))
        return 239;
    }
    /* Verify power-of-two bitmask invariant still holds on copied deque */
    dq_copy.push_front(12);
    dq_copy.push_back(42);
    if (dq_copy.front() != 12 || dq_copy.back() != 42 || dq_copy.size() != 31u)
      return 240;

    /* Empty deque copy must allocate 0 times */
    std::deque<int> empty_dq;
    news0 = g_new_count;
    std::deque<int> empty_copy(empty_dq);
    if (g_new_count != news0 || !empty_copy.empty())
      return 241;

    /* Capacity-reusing deque::operator= must perform 0 allocations/frees */
    news0 = g_new_count;
    size_t dels0 = g_delete_count;
    dq_copy = wrapped;
    if (g_new_count != news0 || g_delete_count != dels0 || dq_copy.size() != 29u ||
        dq_copy.front() != 13 || dq_copy.back() != 41)
      return 242;

    /* Self-assignment on deque */
    std::deque<int> &dq_self = dq_copy;
    dq_copy = dq_self;
    if (g_new_count != news0 || g_delete_count != dels0 || dq_copy.size() != 29u)
      return 243;

    /* Assign empty deque within capacity */
    dq_copy = empty_dq;
    if (g_new_count != news0 || g_delete_count != dels0 || !dq_copy.empty())
      return 244;
  }

  /* 6. deque: 0 extra moves on steady-state push/emplace & self-aliasing safety */
  {
    TrackedObj::live = 0u;
    {
      std::deque<TrackedObj> dq;
      /* Fill to 8 (cap=8), then pop 4 so size_=4 < cap_=8 */
      for (int i = 0; i < 8; ++i)
        dq.emplace_back(i);
      for (int i = 0; i < 4; ++i)
        dq.pop_front();

      /* Steady-state emplace_back & emplace_front: 0 copies, 0 moves */
      TrackedObj::copies = 0u;
      TrackedObj::moves = 0u;
      dq.emplace_back(100);
      dq.emplace_front(200);
      if (TrackedObj::copies != 0u || TrackedObj::moves != 0u)
        return 245;

      /* Steady-state push_back(const T&) & push_front(const T&): 1 copy each, 0 moves */
      TrackedObj lval(300);
      TrackedObj::copies = 0u;
      TrackedObj::moves = 0u;
      dq.push_back(lval);
      dq.push_front(lval);
      if (TrackedObj::copies != 2u || TrackedObj::moves != 0u)
        return 246;

      /* Now size_ == 8 == cap_; pop 2 to make room for rvalue push test */
      dq.pop_back();
      dq.pop_front();
      TrackedObj rval1(400);
      TrackedObj rval2(500);
      TrackedObj::copies = 0u;
      TrackedObj::moves = 0u;
      dq.push_back(std::move(rval1));
      dq.push_front(std::move(rval2));
      /* Exactly 1 move each (direct placement-new), no extra temporary move */
      if (TrackedObj::copies != 0u || TrackedObj::moves != 2u)
        return 247;

      /* Self-aliasing on slow path (size_ == cap_ == 8 triggers reallocation) */
      dq.push_back(dq.front());
      if (dq.size() != 9u || dq.back().val != 500)
        return 248;
      /* Self-aliasing on fast path (size_ < cap_ == 16) */
      dq.push_front(dq.back());
      if (dq.size() != 10u || dq.front().val != 500)
        return 249;

      /* Non-trivial deque copy-assignment reusing capacity (grow & shrink) */
      std::deque<TrackedObj> other;
      for (int i = 0; i < 6; ++i)
        other.emplace_back(i + 50);
      size_t news0 = g_new_count;
      size_t dels0 = g_delete_count;
      dq = other;
      if (g_new_count != news0 || g_delete_count != dels0 || dq.size() != 6u ||
          dq.front().val != 50 || dq.back().val != 55)
        return 250;

      for (int i = 6; i < 12; ++i)
        other.emplace_back(i + 50);
      news0 = g_new_count;
      dels0 = g_delete_count;
      dq = other;
      if (g_new_count != news0 || g_delete_count != dels0 || dq.size() != 12u ||
          dq.front().val != 50 || dq.back().val != 61)
        return 251;
    }
    if (TrackedObj::live != 0u)
      return 252;
  }

#ifdef __cpp_exceptions
  /* 7. Exception safety: throwing copy ctor during vector & deque ctors must not leak */
  {
    ThrowOnCopy::live = 0u;
    ThrowOnCopy::countdown = 0u;
    std::vector<ThrowOnCopy> vsrc;
    for (int i = 0; i < 6; ++i)
      vsrc.emplace_back(i);

    size_t news_before = g_new_count;
    size_t dels_before = g_delete_count;
    bool caught = false;
    ThrowOnCopy::countdown = 3u;
    try {
      std::vector<ThrowOnCopy> vbad(vsrc);
      (void)vbad;
    } catch (const std::out_of_range &) {
      caught = true;
    }
    ThrowOnCopy::countdown = 0u;
    if (!caught || (g_new_count - news_before) != (g_delete_count - dels_before) ||
        ThrowOnCopy::live != 6u)
      return 253;

    std::deque<ThrowOnCopy> dsrc;
    for (int i = 0; i < 6; ++i)
      dsrc.emplace_back(i);

    news_before = g_new_count;
    dels_before = g_delete_count;
    caught = false;
    ThrowOnCopy::countdown = 4u;
    try {
      std::deque<ThrowOnCopy> dbad(dsrc);
      (void)dbad;
    } catch (const std::out_of_range &) {
      caught = true;
    }
    ThrowOnCopy::countdown = 0u;
    if (!caught || (g_new_count - news_before) != (g_delete_count - dels_before) ||
        ThrowOnCopy::live != 12u)
      return 254;
  }
#endif

  return 0;
}

static int check_string_view_twoway_find() {
  constexpr std::string_view kSv = "RustAuto-CPP17-Full";
  static_assert(kSv.find('C') == 9u);
  static_assert(kSv.find("CPP17") == 9u);
  static_assert(kSv.find("") == 0u);
  static_assert(kSv.find("", kSv.size()) == kSv.size());
  static_assert(kSv.find("missing") == std::string_view::npos);

  volatile size_t sv_len = kSv.size();
  std::string_view sv(kSv.data(), sv_len);
  if (sv.find("CPP17") != 9u || sv.find("CPP17", 10u) != std::string_view::npos ||
      sv.find("") != 0u || sv.find("", sv_len) != sv_len ||
      sv.find("", sv_len + 1u) != std::string_view::npos ||
      sv.find("Full") != 15u)
    return 255;

  static const char kNulHaystack[] = {'a', 'b', '\0', 'c', 'd', '\0', 'e', 'f'};
  static const char kNulNeedle[] = {'\0', 'c', 'd', '\0', 'e'};
  volatile size_t nul_hlen = sizeof(kNulHaystack);
  volatile size_t nul_nlen = sizeof(kNulNeedle);
  std::string_view nul_h(kNulHaystack, nul_hlen);
  std::string_view nul_n(kNulNeedle, nul_nlen);
  if (nul_h.find('\0') != 2u || nul_h.find('\0', 3u) != 5u ||
      nul_h.find(nul_n) != 2u || nul_h.find(nul_n, 3u) != std::string_view::npos)
    return 256;

  /* Periodic and non-periodic needles via string_view::find and string::find */
  char rep_h[96];
  char rep_n[17];
  for (size_t i = 0u; i < 95u; ++i)
    rep_h[i] = 'a';
  rep_h[95] = 'b';
  for (size_t i = 0u; i < 16u; ++i)
    rep_n[i] = 'a';
  rep_n[16] = 'b';
  volatile size_t rep_hlen = sizeof(rep_h);
  volatile size_t rep_nlen = sizeof(rep_n);
  std::string_view rep_hv(rep_h, rep_hlen);
  std::string_view rep_nv(rep_n, rep_nlen);
  if (rep_hv.find(rep_nv) != 79u || rep_hv.find(rep_nv, 80u) != std::string_view::npos)
    return 257;

  std::string s_per("abababababababc");
  if (s_per.find("abababc") != 8u || s_per.find("abababd") != std::string::npos)
    return 258;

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
  rc = check_ordered_containers();
  if (rc) return rc;
  rc = check_probe_before_alloc_and_hash_reuse();
  if (rc) return rc;
  rc = check_batch2_edge_cases();
  if (rc) return rc;
  rc = check_string_sso_and_fast_paths();
  if (rc) return rc;
  rc = check_vector_deque_perf_and_edge_cases();
  if (rc) return rc;
  rc = check_string_view_twoway_find();
  if (rc) return rc;
  return 0;
}
