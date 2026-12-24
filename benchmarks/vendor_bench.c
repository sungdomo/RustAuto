#include "vendor_bench.h"

static uint16_t crc16_u16(uint16_t crc, uint16_t data) {
  crc ^= data;
  for (uint32_t i = 0; i < 16u; ++i) {
    if ((crc & 1u) != 0u) {
      crc = (uint16_t)((crc >> 1) ^ 0xA001u);
    } else {
      crc >>= 1;
    }
  }
  return crc;
}

uint32_t bench_coremark(uint32_t iters) {
  int32_t a[144];
  int32_t b[144];
  int32_t c[144];
  uint32_t seed = 0x13579BDFu;
  uint16_t crc = 0u;
  uint32_t state = 0u;

  for (uint32_t iter = 0; iter < iters; ++iter) {
    for (uint32_t i = 0; i < 144u; ++i) {
      seed = seed * 1664525u + 1013904223u;
      a[i] = (int32_t)((seed >> 16) & 0xFFu) - 128;
      seed = seed * 1664525u + 1013904223u;
      b[i] = (int32_t)((seed >> 16) & 0xFFu) - 128;
    }

    for (uint32_t r = 0; r < 12u; ++r) {
      for (uint32_t col = 0; col < 12u; ++col) {
        int32_t acc = 0;
        for (uint32_t k = 0; k < 12u; ++k) {
          acc += a[r * 12u + k] * b[k * 12u + col];
        }
        c[r * 12u + col] = acc;
      }
    }

    for (uint32_t i = 0; i < 144u; ++i) {
      int32_t v = c[i];
      uint32_t cls = (uint32_t)v & 3u;
      if (state == 0u) {
        state = (cls == 0u) ? 1u : 2u;
      } else if (state == 1u) {
        state = (cls == 1u) ? 3u : 0u;
      } else if (state == 2u) {
        state = (cls == 2u) ? 0u : 3u;
      } else {
        state = (cls == 3u) ? 2u : 1u;
      }
      crc = crc16_u16(crc, (uint16_t)(((uint32_t)v ^ (state << 4)) & 0xFFFFu));
    }
  }
  return ((uint32_t)crc << 16) | (state & 0xFFFFu);
}

uint32_t bench_crc32(uint32_t iters) {
  uint8_t buf[256];
  uint32_t seed = 0xCAFEBABEu;
  for (uint32_t i = 0; i < 256u; ++i) {
    seed = seed * 1103515245u + 12345u;
    buf[i] = (uint8_t)(seed >> 16);
  }

  uint32_t crc = 0xFFFFFFFFu;
  for (uint32_t iter = 0; iter < iters; ++iter) {
    for (uint32_t i = 0; i < 256u; ++i) {
      crc ^= (uint32_t)buf[i];
      for (uint32_t b = 0; b < 8u; ++b) {
        uint32_t mask = (uint32_t)(-(int32_t)(crc & 1u));
        crc = (crc >> 1) ^ (0xEDB88320u & mask);
      }
    }
    crc ^= iter;
  }
  return ~crc;
}

uint32_t bench_fir(uint32_t iters) {
  int32_t taps[32];
  int32_t samples[64];
  uint32_t seed = 0x2468ACE0u;

  for (uint32_t i = 0; i < 32u; ++i) {
    taps[i] = (int32_t)(i + 1u) * 3 - 48;
  }
  for (uint32_t i = 0; i < 64u; ++i) {
    seed = seed * 1664525u + 1013904223u;
    samples[i] = (int32_t)((seed >> 18) & 0x3FFu) - 512;
  }

  uint32_t hash = 0x811C9DC5u;
  for (uint32_t iter = 0; iter < iters; ++iter) {
    int32_t shift = (int32_t)(iter & 7u);
    for (uint32_t n = 0; n < 32u; ++n) {
      int32_t acc = 0;
      for (uint32_t k = 0; k < 32u; ++k) {
        acc += (samples[n + k] + shift) * taps[k];
      }
      hash ^= (uint32_t)acc;
      hash *= 0x01000193u;
    }
  }
  return hash;
}

uint32_t bench_dfpu(uint32_t iters) {
  double m[9] = {
      0.9995, -0.0250, 0.0125,
      0.0250,  0.9990, -0.03125,
      -0.0125, 0.03125, 0.99925,
  };
  double v[3] = {1.25, -2.5, 0.75};
  float acc_f = 1.0f;

  for (uint32_t iter = 0; iter < iters; ++iter) {
    double nv[3];
    for (uint32_t r = 0; r < 3u; ++r) {
      double s = m[r * 3u + 0u] * v[0] + m[r * 3u + 1u] * v[1] + m[r * 3u + 2u] * v[2];
      nv[r] = s + 0.0009765625 * (double)(iter + r);
    }
    v[0] = nv[0];
    v[1] = nv[1];
    v[2] = nv[2];
    acc_f = acc_f * 0.9921875f + (float)(v[0] * 0.125 - v[1] * 0.0625 + v[2] * 0.25);
  }

  int32_t q0 = (int32_t)(v[0] * 1024.0);
  int32_t q1 = (int32_t)(v[1] * 1024.0);
  int32_t q2 = (int32_t)(v[2] * 1024.0);
  int32_t qf = (int32_t)(acc_f * 1024.0f);
  return ((uint32_t)q0 * 2654435761u) ^ ((uint32_t)q1 * 2246822519u) ^
         ((uint32_t)q2 * 3266489917u) ^ (uint32_t)qf;
}
