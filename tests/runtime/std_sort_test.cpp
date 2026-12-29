#include <algorithm>
#include <array>
#include <cstdint>

/* 1. Compile-time constexpr std::sort verification */
constexpr bool test_constexpr_sort() {
  std::array<int, 8> a = {7, -2, 5, 5, 0, 9, -2, 1};
  std::sort(a.begin(), a.end());
  for (size_t i = 1; i < a.size(); ++i) {
    if (a[i - 1] > a[i])
      return false;
  }
  return a[0] == -2 && a[1] == -2 && a[2] == 0 && a[3] == 1 &&
         a[4] == 5 && a[5] == 5 && a[6] == 7 && a[7] == 9;
}
static_assert(test_constexpr_sort(), "constexpr std::sort failed");

struct MoveOnly {
  int32_t key;
  uint32_t tag;
  bool *self_moved;

  explicit MoveOnly(int32_t k = 0, uint32_t t = 0, bool *sm = nullptr)
      : key(k), tag(t), self_moved(sm) {}
  MoveOnly(const MoveOnly &) = delete;
  MoveOnly &operator=(const MoveOnly &) = delete;
  MoveOnly(MoveOnly &&o) noexcept
      : key(o.key), tag(o.tag), self_moved(o.self_moved) {
    o.key = -9999;
    o.tag = 0u;
  }
  MoveOnly &operator=(MoveOnly &&o) noexcept {
    if (this == &o) {
      if (self_moved)
        *self_moved = true;
      return *this;
    }
    key = o.key;
    tag = o.tag;
    self_moved = o.self_moved;
    o.key = -9999;
    o.tag = 0u;
    return *this;
  }
};

struct Pack5 {
  uint8_t bytes[5];
};
static_assert(sizeof(Pack5) == 5u);

struct Record64 {
  int32_t key;
  uint32_t payload[15];
};
static_assert(sizeof(Record64) == 64u);

static uint32_t xorshift32(uint32_t &s) {
  uint32_t x = s;
  x ^= x << 13;
  x ^= x >> 17;
  x ^= x << 5;
  s = x;
  return x;
}

int main() {
  /* Empty and 1-element */
  int32_t one[1] = {42};
  std::sort(one, one);
  std::sort(one, one + 1);
  if (one[0] != 42)
    return 1;

  /* All-equal and duplicates */
  std::array<int32_t, 8> eq = {3, 3, 3, 3, 3, 3, 3, 3};
  std::sort(eq.begin(), eq.end());
  for (int32_t v : eq) {
    if (v != 3)
      return 2;
  }

  /* Reverse-sorted */
  std::array<int32_t, 32> rev{};
  for (size_t i = 0; i < rev.size(); ++i)
    rev[i] = static_cast<int32_t>(rev.size() - i);
  std::sort(rev.begin(), rev.end());
  for (size_t i = 0; i < rev.size(); ++i) {
    if (rev[i] != static_cast<int32_t>(i + 1u))
      return 3;
  }

  /* Unaligned / 5-byte struct */
  std::array<Pack5, 6> p5 = {{{{5, 1, 2, 3, 4}},
                              {{1, 9, 8, 7, 6}},
                              {{4, 2, 3, 4, 5}},
                              {{2, 6, 5, 4, 3}},
                              {{6, 0, 1, 2, 3}},
                              {{3, 4, 5, 6, 7}}}};
  std::sort(p5.begin(), p5.end(), [](const Pack5 &a, const Pack5 &b) {
    return a.bytes[0] < b.bytes[0];
  });
  for (size_t i = 0; i < p5.size(); ++i) {
    if (p5[i].bytes[0] != static_cast<uint8_t>(i + 1u))
      return 4;
  }

  /* Move-only type with self-move detection */
  bool self_moved = false;
  std::array<MoveOnly, 10> mo = {
      MoveOnly(9, 90u, &self_moved),  MoveOnly(2, 20u, &self_moved),
      MoveOnly(9, 90u, &self_moved),  MoveOnly(-5, 50u, &self_moved),
      MoveOnly(0, 10u, &self_moved),  MoveOnly(4, 40u, &self_moved),
      MoveOnly(-5, 50u, &self_moved), MoveOnly(7, 70u, &self_moved),
      MoveOnly(1, 15u, &self_moved),  MoveOnly(3, 30u, &self_moved),
  };
  std::sort(mo.begin(), mo.end(), [](const MoveOnly &a, const MoveOnly &b) {
    return a.key < b.key;
  });
  if (self_moved)
    return 5;
  for (size_t i = 1; i < mo.size(); ++i) {
    if (mo[i - 1u].key > mo[i].key)
      return 6;
  }

  /* 64-byte struct array + Floyd comparison count bound */
  static Record64 recs[1024];
  uint32_t seed = 0x12345678u;
  for (size_t i = 0; i < 1024u; ++i) {
    int32_t k = static_cast<int32_t>(xorshift32(seed));
    recs[i].key = k;
    for (size_t j = 0; j < 15u; ++j)
      recs[i].payload[j] = static_cast<uint32_t>(k) ^ static_cast<uint32_t>(j * 13u + 3u);
  }
  uint64_t cmps = 0;
  std::sort(recs, recs + 1024u, [&cmps](const Record64 &a, const Record64 &b) {
    ++cmps;
    return a.key < b.key;
  });
  for (size_t i = 0; i < 1024u; ++i) {
    if (i > 0u && recs[i - 1u].key > recs[i].key)
      return 7;
    for (size_t j = 0; j < 15u; ++j) {
      if (recs[i].payload[j] != (static_cast<uint32_t>(recs[i].key) ^ static_cast<uint32_t>(j * 13u + 3u)))
        return 8;
    }
  }
  if (cmps >= 14000u)
    return 9;

  return 0;
}
