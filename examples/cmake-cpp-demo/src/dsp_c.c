#include "dsp_c.h"

#include <math.h>

void dsp_update(DspState *st, const int16_t *samples, size_t n, float gain) {
  if (!st || !samples)
    return;
  uint32_t h = st->crc ? st->crc : 2166136261u;
  int32_t acc = st->acc;
  for (size_t i = 0; i < n; ++i) {
    float scaled = (float)samples[i] * gain;
    int32_t v = (int32_t)floorf(scaled + 0.5f);
    acc += v;
    h = (h ^ (uint32_t)acc) * 16777619u;
  }
  st->acc = acc;
  st->crc = h;
}
