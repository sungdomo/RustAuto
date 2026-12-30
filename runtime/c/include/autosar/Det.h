#ifndef DET_H
#define DET_H

/*
 * RustAuto AUTOSAR Classic 4.x Det.h (SWS_DefaultErrorTracer, opt-in).
 */

#include <Std_Types.h>

#define DET_VENDOR_ID 0x0000U
#define DET_MODULE_ID 15U
#define DET_AR_RELEASE_MAJOR_VERSION 4U
#define DET_AR_RELEASE_MINOR_VERSION 4U
#define DET_AR_RELEASE_REVISION_VERSION 0U
#define DET_SW_MAJOR_VERSION 1U
#define DET_SW_MINOR_VERSION 0U
#define DET_SW_PATCH_VERSION 0U

#ifdef __cplusplus
extern "C" {
#endif

FUNC(Std_ReturnType, DET_CODE) Det_ReportError(
    uint16 ModuleId, uint8 InstanceId, uint8 ApiId, uint8 ErrorId);

FUNC(Std_ReturnType, DET_CODE) Det_ReportRuntimeError(
    uint16 ModuleId, uint8 InstanceId, uint8 ApiId, uint8 ErrorId);

FUNC(Std_ReturnType, DET_CODE) Det_ReportTransientFault(
    uint16 ModuleId, uint8 InstanceId, uint8 ApiId, uint8 FaultId);

FUNC(void, DET_CODE) Det_GetVersionInfo(
    P2VAR(Std_VersionInfoType, AUTOMATIC, DET_APPL_DATA) versioninfo);

#ifdef __cplusplus
}
#endif

#endif /* DET_H */
