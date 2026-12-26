#include "mixed_native.h"

#include <cstdint>

class PidAccumulator {
  int32_t kp_;
  int32_t ki_;
  int32_t integral_{0};

public:
  constexpr PidAccumulator(int32_t kp, int32_t ki) : kp_(kp), ki_(ki) {}
  int32_t step(int32_t err) {
    integral_ += err;
    return kp_ * err + ki_ * integral_;
  }
};

extern "C" int32_t cpp_pid_eval(int32_t e0, int32_t e1) {
  PidAccumulator pid(3, 2);
  return pid.step(e0) + pid.step(e1);
}
