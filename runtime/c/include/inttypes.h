#ifndef _RUSTAUTO_INTTYPES_H
#define _RUSTAUTO_INTTYPES_H

#include <stdint.h>

/*
 * ISO C99/C11 <inttypes.h> format specifier macros.
 * Prefer compiler-predefined __*INT*_FMT*__ macros so both 32-bit ILP32
 * bare-metal targets (TriCore, RH850) and 64-bit LP64 host tests match
 * their exact <stdint.h> typedefs, with LP64/ILP32 fallbacks.
 */
#if defined(__LP64__)
#define _RA_FMT64_PFX  "l"
#define _RA_FMTPTR_PFX "l"
#define _RA_FMTMAX_PFX "l"
#else
#define _RA_FMT64_PFX  "ll"
#define _RA_FMTPTR_PFX ""
#define _RA_FMTMAX_PFX "ll"
#endif

/* Exact-width fprintf macros */
#ifdef __INT8_FMTd__
#define PRId8 __INT8_FMTd__
#else
#define PRId8 "hhd"
#endif
#ifdef __INT8_FMTi__
#define PRIi8 __INT8_FMTi__
#else
#define PRIi8 "hhi"
#endif
#ifdef __UINT8_FMTo__
#define PRIo8 __UINT8_FMTo__
#else
#define PRIo8 "hho"
#endif
#ifdef __UINT8_FMTu__
#define PRIu8 __UINT8_FMTu__
#else
#define PRIu8 "hhu"
#endif
#ifdef __UINT8_FMTx__
#define PRIx8 __UINT8_FMTx__
#else
#define PRIx8 "hhx"
#endif
#ifdef __UINT8_FMTX__
#define PRIX8 __UINT8_FMTX__
#else
#define PRIX8 "hhX"
#endif

#ifdef __INT16_FMTd__
#define PRId16 __INT16_FMTd__
#else
#define PRId16 "hd"
#endif
#ifdef __INT16_FMTi__
#define PRIi16 __INT16_FMTi__
#else
#define PRIi16 "hi"
#endif
#ifdef __UINT16_FMTo__
#define PRIo16 __UINT16_FMTo__
#else
#define PRIo16 "ho"
#endif
#ifdef __UINT16_FMTu__
#define PRIu16 __UINT16_FMTu__
#else
#define PRIu16 "hu"
#endif
#ifdef __UINT16_FMTx__
#define PRIx16 __UINT16_FMTx__
#else
#define PRIx16 "hx"
#endif
#ifdef __UINT16_FMTX__
#define PRIX16 __UINT16_FMTX__
#else
#define PRIX16 "hX"
#endif

#ifdef __INT32_FMTd__
#define PRId32 __INT32_FMTd__
#else
#define PRId32 "d"
#endif
#ifdef __INT32_FMTi__
#define PRIi32 __INT32_FMTi__
#else
#define PRIi32 "i"
#endif
#ifdef __UINT32_FMTo__
#define PRIo32 __UINT32_FMTo__
#else
#define PRIo32 "o"
#endif
#ifdef __UINT32_FMTu__
#define PRIu32 __UINT32_FMTu__
#else
#define PRIu32 "u"
#endif
#ifdef __UINT32_FMTx__
#define PRIx32 __UINT32_FMTx__
#else
#define PRIx32 "x"
#endif
#ifdef __UINT32_FMTX__
#define PRIX32 __UINT32_FMTX__
#else
#define PRIX32 "X"
#endif

#ifdef __INT64_FMTd__
#define PRId64 __INT64_FMTd__
#else
#define PRId64 _RA_FMT64_PFX "d"
#endif
#ifdef __INT64_FMTi__
#define PRIi64 __INT64_FMTi__
#else
#define PRIi64 _RA_FMT64_PFX "i"
#endif
#ifdef __UINT64_FMTo__
#define PRIo64 __UINT64_FMTo__
#else
#define PRIo64 _RA_FMT64_PFX "o"
#endif
#ifdef __UINT64_FMTu__
#define PRIu64 __UINT64_FMTu__
#else
#define PRIu64 _RA_FMT64_PFX "u"
#endif
#ifdef __UINT64_FMTx__
#define PRIx64 __UINT64_FMTx__
#else
#define PRIx64 _RA_FMT64_PFX "x"
#endif
#ifdef __UINT64_FMTX__
#define PRIX64 __UINT64_FMTX__
#else
#define PRIX64 _RA_FMT64_PFX "X"
#endif

/* Minimum-width (LEAST) fprintf macros */
#ifdef __INT_LEAST8_FMTd__
#define PRIdLEAST8 __INT_LEAST8_FMTd__
#else
#define PRIdLEAST8 PRId8
#endif
#ifdef __INT_LEAST8_FMTi__
#define PRIiLEAST8 __INT_LEAST8_FMTi__
#else
#define PRIiLEAST8 PRIi8
#endif
#ifdef __UINT_LEAST8_FMTo__
#define PRIoLEAST8 __UINT_LEAST8_FMTo__
#else
#define PRIoLEAST8 PRIo8
#endif
#ifdef __UINT_LEAST8_FMTu__
#define PRIuLEAST8 __UINT_LEAST8_FMTu__
#else
#define PRIuLEAST8 PRIu8
#endif
#ifdef __UINT_LEAST8_FMTx__
#define PRIxLEAST8 __UINT_LEAST8_FMTx__
#else
#define PRIxLEAST8 PRIx8
#endif
#ifdef __UINT_LEAST8_FMTX__
#define PRIXLEAST8 __UINT_LEAST8_FMTX__
#else
#define PRIXLEAST8 PRIX8
#endif

#ifdef __INT_LEAST16_FMTd__
#define PRIdLEAST16 __INT_LEAST16_FMTd__
#else
#define PRIdLEAST16 PRId16
#endif
#ifdef __INT_LEAST16_FMTi__
#define PRIiLEAST16 __INT_LEAST16_FMTi__
#else
#define PRIiLEAST16 PRIi16
#endif
#ifdef __UINT_LEAST16_FMTo__
#define PRIoLEAST16 __UINT_LEAST16_FMTo__
#else
#define PRIoLEAST16 PRIo16
#endif
#ifdef __UINT_LEAST16_FMTu__
#define PRIuLEAST16 __UINT_LEAST16_FMTu__
#else
#define PRIuLEAST16 PRIu16
#endif
#ifdef __UINT_LEAST16_FMTx__
#define PRIxLEAST16 __UINT_LEAST16_FMTx__
#else
#define PRIxLEAST16 PRIx16
#endif
#ifdef __UINT_LEAST16_FMTX__
#define PRIXLEAST16 __UINT_LEAST16_FMTX__
#else
#define PRIXLEAST16 PRIX16
#endif

#ifdef __INT_LEAST32_FMTd__
#define PRIdLEAST32 __INT_LEAST32_FMTd__
#else
#define PRIdLEAST32 PRId32
#endif
#ifdef __INT_LEAST32_FMTi__
#define PRIiLEAST32 __INT_LEAST32_FMTi__
#else
#define PRIiLEAST32 PRIi32
#endif
#ifdef __UINT_LEAST32_FMTo__
#define PRIoLEAST32 __UINT_LEAST32_FMTo__
#else
#define PRIoLEAST32 PRIo32
#endif
#ifdef __UINT_LEAST32_FMTu__
#define PRIuLEAST32 __UINT_LEAST32_FMTu__
#else
#define PRIuLEAST32 PRIu32
#endif
#ifdef __UINT_LEAST32_FMTx__
#define PRIxLEAST32 __UINT_LEAST32_FMTx__
#else
#define PRIxLEAST32 PRIx32
#endif
#ifdef __UINT_LEAST32_FMTX__
#define PRIXLEAST32 __UINT_LEAST32_FMTX__
#else
#define PRIXLEAST32 PRIX32
#endif

#ifdef __INT_LEAST64_FMTd__
#define PRIdLEAST64 __INT_LEAST64_FMTd__
#else
#define PRIdLEAST64 PRId64
#endif
#ifdef __INT_LEAST64_FMTi__
#define PRIiLEAST64 __INT_LEAST64_FMTi__
#else
#define PRIiLEAST64 PRIi64
#endif
#ifdef __UINT_LEAST64_FMTo__
#define PRIoLEAST64 __UINT_LEAST64_FMTo__
#else
#define PRIoLEAST64 PRIo64
#endif
#ifdef __UINT_LEAST64_FMTu__
#define PRIuLEAST64 __UINT_LEAST64_FMTu__
#else
#define PRIuLEAST64 PRIu64
#endif
#ifdef __UINT_LEAST64_FMTx__
#define PRIxLEAST64 __UINT_LEAST64_FMTx__
#else
#define PRIxLEAST64 PRIx64
#endif
#ifdef __UINT_LEAST64_FMTX__
#define PRIXLEAST64 __UINT_LEAST64_FMTX__
#else
#define PRIXLEAST64 PRIX64
#endif

/* Fastest minimum-width (FAST) fprintf macros */
#ifdef __INT_FAST8_FMTd__
#define PRIdFAST8 __INT_FAST8_FMTd__
#else
#define PRIdFAST8 PRId8
#endif
#ifdef __INT_FAST8_FMTi__
#define PRIiFAST8 __INT_FAST8_FMTi__
#else
#define PRIiFAST8 PRIi8
#endif
#ifdef __UINT_FAST8_FMTo__
#define PRIoFAST8 __UINT_FAST8_FMTo__
#else
#define PRIoFAST8 PRIo8
#endif
#ifdef __UINT_FAST8_FMTu__
#define PRIuFAST8 __UINT_FAST8_FMTu__
#else
#define PRIuFAST8 PRIu8
#endif
#ifdef __UINT_FAST8_FMTx__
#define PRIxFAST8 __UINT_FAST8_FMTx__
#else
#define PRIxFAST8 PRIx8
#endif
#ifdef __UINT_FAST8_FMTX__
#define PRIXFAST8 __UINT_FAST8_FMTX__
#else
#define PRIXFAST8 PRIX8
#endif

#ifdef __INT_FAST16_FMTd__
#define PRIdFAST16 __INT_FAST16_FMTd__
#else
#define PRIdFAST16 PRId16
#endif
#ifdef __INT_FAST16_FMTi__
#define PRIiFAST16 __INT_FAST16_FMTi__
#else
#define PRIiFAST16 PRIi16
#endif
#ifdef __UINT_FAST16_FMTo__
#define PRIoFAST16 __UINT_FAST16_FMTo__
#else
#define PRIoFAST16 PRIo16
#endif
#ifdef __UINT_FAST16_FMTu__
#define PRIuFAST16 __UINT_FAST16_FMTu__
#else
#define PRIuFAST16 PRIu16
#endif
#ifdef __UINT_FAST16_FMTx__
#define PRIxFAST16 __UINT_FAST16_FMTx__
#else
#define PRIxFAST16 PRIx16
#endif
#ifdef __UINT_FAST16_FMTX__
#define PRIXFAST16 __UINT_FAST16_FMTX__
#else
#define PRIXFAST16 PRIX16
#endif

#ifdef __INT_FAST32_FMTd__
#define PRIdFAST32 __INT_FAST32_FMTd__
#else
#define PRIdFAST32 PRId32
#endif
#ifdef __INT_FAST32_FMTi__
#define PRIiFAST32 __INT_FAST32_FMTi__
#else
#define PRIiFAST32 PRIi32
#endif
#ifdef __UINT_FAST32_FMTo__
#define PRIoFAST32 __UINT_FAST32_FMTo__
#else
#define PRIoFAST32 PRIo32
#endif
#ifdef __UINT_FAST32_FMTu__
#define PRIuFAST32 __UINT_FAST32_FMTu__
#else
#define PRIuFAST32 PRIu32
#endif
#ifdef __UINT_FAST32_FMTx__
#define PRIxFAST32 __UINT_FAST32_FMTx__
#else
#define PRIxFAST32 PRIx32
#endif
#ifdef __UINT_FAST32_FMTX__
#define PRIXFAST32 __UINT_FAST32_FMTX__
#else
#define PRIXFAST32 PRIX32
#endif

#ifdef __INT_FAST64_FMTd__
#define PRIdFAST64 __INT_FAST64_FMTd__
#else
#define PRIdFAST64 PRId64
#endif
#ifdef __INT_FAST64_FMTi__
#define PRIiFAST64 __INT_FAST64_FMTi__
#else
#define PRIiFAST64 PRIi64
#endif
#ifdef __UINT_FAST64_FMTo__
#define PRIoFAST64 __UINT_FAST64_FMTo__
#else
#define PRIoFAST64 PRIo64
#endif
#ifdef __UINT_FAST64_FMTu__
#define PRIuFAST64 __UINT_FAST64_FMTu__
#else
#define PRIuFAST64 PRIu64
#endif
#ifdef __UINT_FAST64_FMTx__
#define PRIxFAST64 __UINT_FAST64_FMTx__
#else
#define PRIxFAST64 PRIx64
#endif
#ifdef __UINT_FAST64_FMTX__
#define PRIXFAST64 __UINT_FAST64_FMTX__
#else
#define PRIXFAST64 PRIX64
#endif

/* Greatest-width (MAX) fprintf macros */
#ifdef __INTMAX_FMTd__
#define PRIdMAX __INTMAX_FMTd__
#else
#define PRIdMAX _RA_FMTMAX_PFX "d"
#endif
#ifdef __INTMAX_FMTi__
#define PRIiMAX __INTMAX_FMTi__
#else
#define PRIiMAX _RA_FMTMAX_PFX "i"
#endif
#ifdef __UINTMAX_FMTo__
#define PRIoMAX __UINTMAX_FMTo__
#else
#define PRIoMAX _RA_FMTMAX_PFX "o"
#endif
#ifdef __UINTMAX_FMTu__
#define PRIuMAX __UINTMAX_FMTu__
#else
#define PRIuMAX _RA_FMTMAX_PFX "u"
#endif
#ifdef __UINTMAX_FMTx__
#define PRIxMAX __UINTMAX_FMTx__
#else
#define PRIxMAX _RA_FMTMAX_PFX "x"
#endif
#ifdef __UINTMAX_FMTX__
#define PRIXMAX __UINTMAX_FMTX__
#else
#define PRIXMAX _RA_FMTMAX_PFX "X"
#endif

/* Pointer-width (PTR) fprintf macros */
#ifdef __INTPTR_FMTd__
#define PRIdPTR __INTPTR_FMTd__
#else
#define PRIdPTR _RA_FMTPTR_PFX "d"
#endif
#ifdef __INTPTR_FMTi__
#define PRIiPTR __INTPTR_FMTi__
#else
#define PRIiPTR _RA_FMTPTR_PFX "i"
#endif
#ifdef __UINTPTR_FMTo__
#define PRIoPTR __UINTPTR_FMTo__
#else
#define PRIoPTR _RA_FMTPTR_PFX "o"
#endif
#ifdef __UINTPTR_FMTu__
#define PRIuPTR __UINTPTR_FMTu__
#else
#define PRIuPTR _RA_FMTPTR_PFX "u"
#endif
#ifdef __UINTPTR_FMTx__
#define PRIxPTR __UINTPTR_FMTx__
#else
#define PRIxPTR _RA_FMTPTR_PFX "x"
#endif
#ifdef __UINTPTR_FMTX__
#define PRIXPTR __UINTPTR_FMTX__
#else
#define PRIXPTR _RA_FMTPTR_PFX "X"
#endif

/* Exact-width fscanf macros */
#define SCNd8  PRId8
#define SCNi8  PRIi8
#define SCNo8  PRIo8
#define SCNu8  PRIu8
#define SCNx8  PRIx8

#define SCNd16 PRId16
#define SCNi16 PRIi16
#define SCNo16 PRIo16
#define SCNu16 PRIu16
#define SCNx16 PRIx16

#define SCNd32 PRId32
#define SCNi32 PRIi32
#define SCNo32 PRIo32
#define SCNu32 PRIu32
#define SCNx32 PRIx32

#define SCNd64 PRId64
#define SCNi64 PRIi64
#define SCNo64 PRIo64
#define SCNu64 PRIu64
#define SCNx64 PRIx64

/* Minimum-width (LEAST) fscanf macros */
#define SCNdLEAST8  PRIdLEAST8
#define SCNiLEAST8  PRIiLEAST8
#define SCNoLEAST8  PRIoLEAST8
#define SCNuLEAST8  PRIuLEAST8
#define SCNxLEAST8  PRIxLEAST8

#define SCNdLEAST16 PRIdLEAST16
#define SCNiLEAST16 PRIiLEAST16
#define SCNoLEAST16 PRIoLEAST16
#define SCNuLEAST16 PRIuLEAST16
#define SCNxLEAST16 PRIxLEAST16

#define SCNdLEAST32 PRIdLEAST32
#define SCNiLEAST32 PRIiLEAST32
#define SCNoLEAST32 PRIoLEAST32
#define SCNuLEAST32 PRIuLEAST32
#define SCNxLEAST32 PRIxLEAST32

#define SCNdLEAST64 PRIdLEAST64
#define SCNiLEAST64 PRIiLEAST64
#define SCNoLEAST64 PRIoLEAST64
#define SCNuLEAST64 PRIuLEAST64
#define SCNxLEAST64 PRIxLEAST64

/* Fastest minimum-width (FAST) fscanf macros */
#define SCNdFAST8  PRIdFAST8
#define SCNiFAST8  PRIiFAST8
#define SCNoFAST8  PRIoFAST8
#define SCNuFAST8  PRIuFAST8
#define SCNxFAST8  PRIxFAST8

#define SCNdFAST16 PRIdFAST16
#define SCNiFAST16 PRIiFAST16
#define SCNoFAST16 PRIoFAST16
#define SCNuFAST16 PRIuFAST16
#define SCNxFAST16 PRIxFAST16

#define SCNdFAST32 PRIdFAST32
#define SCNiFAST32 PRIiFAST32
#define SCNoFAST32 PRIoFAST32
#define SCNuFAST32 PRIuFAST32
#define SCNxFAST32 PRIxFAST32

#define SCNdFAST64 PRIdFAST64
#define SCNiFAST64 PRIiFAST64
#define SCNoFAST64 PRIoFAST64
#define SCNuFAST64 PRIuFAST64
#define SCNxFAST64 PRIxFAST64

/* Greatest-width (MAX) fscanf macros */
#define SCNdMAX PRIdMAX
#define SCNiMAX PRIiMAX
#define SCNoMAX PRIoMAX
#define SCNuMAX PRIuMAX
#define SCNxMAX PRIxMAX

/* Pointer-width (PTR) fscanf macros */
#define SCNdPTR PRIdPTR
#define SCNiPTR PRIiPTR
#define SCNoPTR PRIoPTR
#define SCNuPTR PRIuPTR
#define SCNxPTR PRIxPTR

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
  intmax_t quot;
  intmax_t rem;
} imaxdiv_t;

intmax_t imaxabs(intmax_t j);
imaxdiv_t imaxdiv(intmax_t numer, intmax_t denom);
intmax_t strtoimax(const char *nptr, char **endptr, int base);
uintmax_t strtoumax(const char *nptr, char **endptr, int base);

#ifdef __cplusplus
}
#endif

#endif
