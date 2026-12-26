#ifndef RUSTAUTO_MIXED_NATIVE_H
#define RUSTAUTO_MIXED_NATIVE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct SensorSample {
  int32_t raw;
  int32_t gain;
} SensorSample;

int32_t c_sensor_scale(SensorSample s, int32_t *bias_out);
int32_t cpp_pid_eval(int32_t e0, int32_t e1);

#ifdef __cplusplus
}
#endif

#endif
