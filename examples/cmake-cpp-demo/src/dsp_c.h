#ifndef RUSTAUTO_DSP_C_H
#define RUSTAUTO_DSP_C_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
  int32_t acc;
  uint32_t crc;
} DspState;

void dsp_update(DspState *st, const int16_t *samples, size_t n, float gain);

#ifdef __cplusplus
}
#endif

#endif
