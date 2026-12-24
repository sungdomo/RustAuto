#include <stdint.h>

/* ISO 26262-6 ASIL D MC/DC safety decision function:
 *   brake_req = (speed_ok && (obstacle || manual_override))
 * Independence pairs (4 minimum test vectors):
 *   V1: (1, 1, 0) -> 1   (baseline TRUE)
 *   V2: (0, 1, 0) -> 0   (flips speed_ok)
 *   V3: (1, 0, 1) -> 1   (flips manual_override; obstacle=0)
 *   V4: (1, 0, 0) -> 0   (flips obstacle vs V1, flips manual_override vs V3)
 */
int safety_brake_decision(int speed_ok, int obstacle, int manual_override) {
  if (speed_ok && (obstacle || manual_override)) {
    return 1;
  }
  return 0;
}
