#include <stdint.h>

typedef struct {
  int32_t raw;
  int32_t gain;
} SensorSample;

int32_t c_sensor_scale(SensorSample s, int32_t *bias_out) {
  int32_t scaled = s.raw * s.gain;
  if (bias_out)
    *bias_out = scaled + 7;
  return scaled - 3;
}
