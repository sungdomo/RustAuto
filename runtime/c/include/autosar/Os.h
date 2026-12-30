#ifndef OS_H
#define OS_H

/*
 * RustAuto AUTOSAR Classic 4.x Os.h (SWS_Os, opt-in).
 */

#include <Std_Types.h>

#define OS_VENDOR_ID 0x0000U
#define OS_MODULE_ID 1U
#define OS_AR_RELEASE_MAJOR_VERSION 4U
#define OS_AR_RELEASE_MINOR_VERSION 4U
#define OS_AR_RELEASE_REVISION_VERSION 0U
#define OS_SW_MAJOR_VERSION 1U
#define OS_SW_MINOR_VERSION 0U
#define OS_SW_PATCH_VERSION 0U

/* Standard OSEK / AUTOSAR OS error codes */
#ifndef E_OS_ACCESS
#define E_OS_ACCESS ((StatusType)1U)
#endif
#ifndef E_OS_CALLEVEL
#define E_OS_CALLEVEL ((StatusType)2U)
#endif
#ifndef E_OS_ID
#define E_OS_ID ((StatusType)3U)
#endif
#ifndef E_OS_LIMIT
#define E_OS_LIMIT ((StatusType)4U)
#endif
#ifndef E_OS_NOFUNC
#define E_OS_NOFUNC ((StatusType)5U)
#endif
#ifndef E_OS_RESOURCE
#define E_OS_RESOURCE ((StatusType)6U)
#endif
#ifndef E_OS_STATE
#define E_OS_STATE ((StatusType)7U)
#endif
#ifndef E_OS_VALUE
#define E_OS_VALUE ((StatusType)8U)
#endif

/* Standard OSEK / AUTOSAR OS task states */
#ifndef SUSPENDED
#define SUSPENDED ((TaskStateType)0U)
#endif
#ifndef READY
#define READY ((TaskStateType)1U)
#endif
#ifndef WAITING
#define WAITING ((TaskStateType)2U)
#endif
#ifndef RUNNING
#define RUNNING ((TaskStateType)3U)
#endif

#ifndef OSDEFAULTAPPMODE
#define OSDEFAULTAPPMODE ((AppModeType)0U)
#endif

/* Standard AUTOSAR OS types */
typedef uint16 TaskType;
typedef P2VAR(TaskType, TYPEDEF, OS_APPL_DATA) TaskRefType;
typedef uint8 TaskStateType;
typedef P2VAR(TaskStateType, TYPEDEF, OS_APPL_DATA) TaskStateRefType;
typedef uint16 ResourceType;
typedef uint32 EventMaskType;
typedef P2VAR(EventMaskType, TYPEDEF, OS_APPL_DATA) EventMaskRefType;
typedef uint32 TickType;
typedef P2VAR(TickType, TYPEDEF, OS_APPL_DATA) TickRefType;
typedef uint16 AlarmType;
typedef uint16 CounterType;
typedef uint16 CoreIdType;
typedef uint16 SpinlockIdType;
typedef uint8 AppModeType;

/* Task and ISR declaration/definition macros */
#ifndef TASK
#define TASK(TaskName) FUNC(void, OS_CODE) Os_Task_##TaskName(void)
#endif
#ifndef ISR
#define ISR(IsrName) FUNC(void, OS_CODE) Os_Isr_##IsrName(void)
#endif
#ifndef DeclareTask
#define DeclareTask(TaskName) extern CONST(TaskType, OS_CONST) TaskName
#endif
#ifndef DeclareResource
#define DeclareResource(ResName) extern CONST(ResourceType, OS_CONST) ResName
#endif

#ifdef __cplusplus
extern "C" {
#endif

FUNC(StatusType, OS_CODE) ActivateTask(TaskType TaskID);
FUNC(StatusType, OS_CODE) TerminateTask(void);
FUNC(StatusType, OS_CODE) GetResource(ResourceType ResID);
FUNC(StatusType, OS_CODE) ReleaseResource(ResourceType ResID);
FUNC(void, OS_CODE) DisableAllInterrupts(void);
FUNC(void, OS_CODE) EnableAllInterrupts(void);
FUNC(void, OS_CODE) SuspendAllInterrupts(void);
FUNC(void, OS_CODE) ResumeAllInterrupts(void);
FUNC(CoreIdType, OS_CODE) GetCoreID(void);
FUNC(void, OS_CODE) StartOS(AppModeType Mode);
FUNC(void, OS_CODE) ShutdownOS(StatusType Error);

#ifdef __cplusplus
}
#endif

#endif /* OS_H */
