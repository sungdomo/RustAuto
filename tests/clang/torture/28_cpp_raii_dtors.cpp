#include <stdint.h>

struct Log {
  uint32_t hash;
  uint32_t count;
  void push(uint32_t v) {
    hash = (hash * 131u) ^ v;
    ++count;
  }
};

struct Guard {
  Log *log;
  uint32_t id;
  Guard(Log *l, uint32_t i) : log(l), id(i) { log->push(id * 2u + 1u); }
  ~Guard() { log->push(id * 2u + 2u); }
};

__attribute__((noinline)) static uint32_t inner_fn(Log *log, uint32_t x) {
  Guard g1(log, 10u + x);
  if (x & 1u) {
    Guard g2(log, 20u + x);
    return x + 1u;
  }
  {
    Guard g3(log, 30u + x);
    log->push(x ^ 0x55u);
  }
  return x + 2u;
}

extern "C" unsigned rust_main(void) {
  Log log{ 0x811C9DC5u, 0u };
  uint32_t acc = 0;
  {
    Guard root(&log, 1u);
    for (uint32_t i = 0; i < 4u; ++i) {
      Guard iter(&log, 50u + i);
      acc += inner_fn(&log, i);
      if (i == 2u) continue;
      Guard tail(&log, 70u + i);
      log.push(acc);
    }
  }
  return log.hash ^ (log.count << 8) ^ acc;
}
