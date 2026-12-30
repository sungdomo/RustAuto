#ifndef COMPILER_CFG_H
#define COMPILER_CFG_H

/*
 * RustAuto AUTOSAR Classic 4.x default Compiler_Cfg.h (opt-in).
 *
 * Projects may override this header by placing their own Compiler_Cfg.h on the
 * user include path (-I), which takes precedence over -isystem include/autosar.
 * Individual memory and pointer class macros may also be overridden prior to
 * including <Compiler.h>.
 */

#ifndef REGSPACE
#define REGSPACE
#endif

/* Application / SW-C memory classes */
#ifndef APPL_CODE
#define APPL_CODE
#endif
#ifndef APPL_CONST
#define APPL_CONST
#endif
#ifndef APPL_DATA
#define APPL_DATA
#endif
#ifndef SWC_CODE
#define SWC_CODE
#endif
#ifndef SWC_CONST
#define SWC_CONST
#endif
#ifndef SWC_VAR_NO_INIT
#define SWC_VAR_NO_INIT
#endif
#ifndef SWC_VAR_CLEARED
#define SWC_VAR_CLEARED
#endif
#ifndef SWC_VAR_INIT
#define SWC_VAR_INIT
#endif
#ifndef SWC_APPL_DATA
#define SWC_APPL_DATA
#endif
#ifndef SWC_APPL_CONST
#define SWC_APPL_CONST
#endif

/* RTE memory classes */
#ifndef RTE_CODE
#define RTE_CODE
#endif
#ifndef RTE_CONST
#define RTE_CONST
#endif
#ifndef RTE_APPL_CODE
#define RTE_APPL_CODE
#endif
#ifndef RTE_APPL_DATA
#define RTE_APPL_DATA
#endif
#ifndef RTE_APPL_CONST
#define RTE_APPL_CONST
#endif
#ifndef RTE_VAR_NO_INIT
#define RTE_VAR_NO_INIT
#endif
#ifndef RTE_VAR_CLEARED
#define RTE_VAR_CLEARED
#endif
#ifndef RTE_VAR_INIT
#define RTE_VAR_INIT
#endif

/* BSW memory classes */
#ifndef BSW_CODE
#define BSW_CODE
#endif
#ifndef BSW_CONST
#define BSW_CONST
#endif
#ifndef BSW_VAR_NO_INIT
#define BSW_VAR_NO_INIT
#endif
#ifndef BSW_VAR_CLEARED
#define BSW_VAR_CLEARED
#endif
#ifndef BSW_VAR_INIT
#define BSW_VAR_INIT
#endif
#ifndef BSW_APPL_DATA
#define BSW_APPL_DATA
#endif
#ifndef BSW_APPL_CONST
#define BSW_APPL_CONST
#endif

/* MCAL memory classes */
#ifndef MCAL_CODE
#define MCAL_CODE
#endif
#ifndef MCAL_CONST
#define MCAL_CONST
#endif
#ifndef MCAL_VAR_NO_INIT
#define MCAL_VAR_NO_INIT
#endif
#ifndef MCAL_VAR_CLEARED
#define MCAL_VAR_CLEARED
#endif
#ifndef MCAL_VAR_INIT
#define MCAL_VAR_INIT
#endif
#ifndef MCAL_APPL_DATA
#define MCAL_APPL_DATA
#endif
#ifndef MCAL_APPL_CONST
#define MCAL_APPL_CONST
#endif

/* OS memory classes */
#ifndef OS_CODE
#define OS_CODE
#endif
#ifndef OS_CONST
#define OS_CONST
#endif
#ifndef OS_VAR_NO_INIT
#define OS_VAR_NO_INIT
#endif
#ifndef OS_VAR_CLEARED
#define OS_VAR_CLEARED
#endif
#ifndef OS_VAR_INIT
#define OS_VAR_INIT
#endif
#ifndef OS_APPL_DATA
#define OS_APPL_DATA
#endif

/* DET memory classes */
#ifndef DET_CODE
#define DET_CODE
#endif
#ifndef DET_APPL_DATA
#define DET_APPL_DATA
#endif

#endif /* COMPILER_CFG_H */
