#ifndef _RUSTAUTO_ERRNO_H
#define _RUSTAUTO_ERRNO_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Weak overridable hook returning the hardware core index (0..7).
 * On TriCore, the default implementation reads CORE_ID (CSFR 0xFE1C).
 * On RH850, the default implementation executes supervisor-mode `stsr 0, dst, 2`
 * (PEID); user-mode or virtualized guest firmware must override this weak symbol. */
uint32_t _rustauto_core_id(void);
int *__errno_location(void);
#define errno (*__errno_location())

#define EPERM   1
#define ENOENT  2
#define EIO     5
#define ENOMEM  12
#define EACCES  13
#define EFAULT  14
#define EBUSY   16
#define EINVAL  22
#define EDOM    33
#define ERANGE  34
#define ENOSYS  38

#ifdef __cplusplus
}
#endif

#endif
