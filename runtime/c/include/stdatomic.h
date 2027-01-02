#ifndef _RUSTAUTO_STDATOMIC_H
#define _RUSTAUTO_STDATOMIC_H

#ifdef __cplusplus

/* C++23 [stdatomic.h.syn] compatibility: delegate to <atomic> instead of
 * exposing C-only _Bool/_Atomic under extern "C" or redefining
 * ATOMIC_FLAG_INIT. */
#include <atomic>

#ifndef _Atomic
#define _Atomic(T) ::std::atomic<T>
#endif

using ::std::memory_order;
using ::std::memory_order_relaxed;
using ::std::memory_order_consume;
using ::std::memory_order_acquire;
using ::std::memory_order_release;
using ::std::memory_order_acq_rel;
using ::std::memory_order_seq_cst;

using ::std::atomic_thread_fence;
using ::std::atomic_signal_fence;
using ::std::atomic_flag;

using ::std::atomic_bool;
using ::std::atomic_char;
using ::std::atomic_schar;
using ::std::atomic_uchar;
using ::std::atomic_short;
using ::std::atomic_ushort;
using ::std::atomic_int;
using ::std::atomic_uint;
using ::std::atomic_long;
using ::std::atomic_ulong;
using ::std::atomic_llong;
using ::std::atomic_ullong;
using ::std::atomic_int8_t;
using ::std::atomic_uint8_t;
using ::std::atomic_int16_t;
using ::std::atomic_uint16_t;
using ::std::atomic_int32_t;
using ::std::atomic_uint32_t;
using ::std::atomic_int64_t;
using ::std::atomic_uint64_t;
using ::std::atomic_size_t;
using ::std::atomic_ptrdiff_t;
using ::std::atomic_intptr_t;
using ::std::atomic_uintptr_t;

#else /* !__cplusplus */

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/* C11 7.17.1 Lock-free property macros. */
#ifdef __CLANG_ATOMIC_BOOL_LOCK_FREE
#define ATOMIC_BOOL_LOCK_FREE __CLANG_ATOMIC_BOOL_LOCK_FREE
#define ATOMIC_CHAR_LOCK_FREE __CLANG_ATOMIC_CHAR_LOCK_FREE
#define ATOMIC_CHAR16_T_LOCK_FREE __CLANG_ATOMIC_CHAR16_T_LOCK_FREE
#define ATOMIC_CHAR32_T_LOCK_FREE __CLANG_ATOMIC_CHAR32_T_LOCK_FREE
#define ATOMIC_WCHAR_T_LOCK_FREE __CLANG_ATOMIC_WCHAR_T_LOCK_FREE
#define ATOMIC_SHORT_LOCK_FREE __CLANG_ATOMIC_SHORT_LOCK_FREE
#define ATOMIC_INT_LOCK_FREE __CLANG_ATOMIC_INT_LOCK_FREE
#define ATOMIC_LONG_LOCK_FREE __CLANG_ATOMIC_LONG_LOCK_FREE
#define ATOMIC_LLONG_LOCK_FREE __CLANG_ATOMIC_LLONG_LOCK_FREE
#define ATOMIC_POINTER_LOCK_FREE __CLANG_ATOMIC_POINTER_LOCK_FREE
#elif defined(__GCC_ATOMIC_BOOL_LOCK_FREE)
#define ATOMIC_BOOL_LOCK_FREE __GCC_ATOMIC_BOOL_LOCK_FREE
#define ATOMIC_CHAR_LOCK_FREE __GCC_ATOMIC_CHAR_LOCK_FREE
#define ATOMIC_CHAR16_T_LOCK_FREE __GCC_ATOMIC_CHAR16_T_LOCK_FREE
#define ATOMIC_CHAR32_T_LOCK_FREE __GCC_ATOMIC_CHAR32_T_LOCK_FREE
#define ATOMIC_WCHAR_T_LOCK_FREE __GCC_ATOMIC_WCHAR_T_LOCK_FREE
#define ATOMIC_SHORT_LOCK_FREE __GCC_ATOMIC_SHORT_LOCK_FREE
#define ATOMIC_INT_LOCK_FREE __GCC_ATOMIC_INT_LOCK_FREE
#define ATOMIC_LONG_LOCK_FREE __GCC_ATOMIC_LONG_LOCK_FREE
#define ATOMIC_LLONG_LOCK_FREE __GCC_ATOMIC_LLONG_LOCK_FREE
#define ATOMIC_POINTER_LOCK_FREE __GCC_ATOMIC_POINTER_LOCK_FREE
#else
#define ATOMIC_BOOL_LOCK_FREE 2
#define ATOMIC_CHAR_LOCK_FREE 2
#define ATOMIC_CHAR16_T_LOCK_FREE 2
#define ATOMIC_CHAR32_T_LOCK_FREE 2
#define ATOMIC_WCHAR_T_LOCK_FREE 2
#define ATOMIC_SHORT_LOCK_FREE 2
#define ATOMIC_INT_LOCK_FREE 2
#define ATOMIC_LONG_LOCK_FREE 2
#define ATOMIC_LLONG_LOCK_FREE 0
#define ATOMIC_POINTER_LOCK_FREE 2
#endif

/* C11 7.17.3 Memory ordering constants. */
typedef enum memory_order {
  memory_order_relaxed = __ATOMIC_RELAXED,
  memory_order_consume = __ATOMIC_CONSUME,
  memory_order_acquire = __ATOMIC_ACQUIRE,
  memory_order_release = __ATOMIC_RELEASE,
  memory_order_acq_rel = __ATOMIC_ACQ_REL,
  memory_order_seq_cst = __ATOMIC_SEQ_CST
} memory_order;

/* C11 7.17.4 Fences. */
static inline void atomic_thread_fence(memory_order __order) {
  __atomic_thread_fence(__order);
}

static inline void atomic_signal_fence(memory_order __order) {
  __atomic_signal_fence(__order);
}

#define kill_dependency(y) (y)

/* C11 7.17.6 Atomic integer typedefs. */
#define _RUSTAUTO_ATOMIC_TYPEDEF(base, alias) typedef _Atomic(base) alias

_RUSTAUTO_ATOMIC_TYPEDEF(_Bool, atomic_bool);
_RUSTAUTO_ATOMIC_TYPEDEF(char, atomic_char);
_RUSTAUTO_ATOMIC_TYPEDEF(signed char, atomic_schar);
_RUSTAUTO_ATOMIC_TYPEDEF(unsigned char, atomic_uchar);
_RUSTAUTO_ATOMIC_TYPEDEF(short, atomic_short);
_RUSTAUTO_ATOMIC_TYPEDEF(unsigned short, atomic_ushort);
_RUSTAUTO_ATOMIC_TYPEDEF(int, atomic_int);
_RUSTAUTO_ATOMIC_TYPEDEF(unsigned int, atomic_uint);
_RUSTAUTO_ATOMIC_TYPEDEF(long, atomic_long);
_RUSTAUTO_ATOMIC_TYPEDEF(unsigned long, atomic_ulong);
_RUSTAUTO_ATOMIC_TYPEDEF(long long, atomic_llong);
_RUSTAUTO_ATOMIC_TYPEDEF(unsigned long long, atomic_ullong);
_RUSTAUTO_ATOMIC_TYPEDEF(uint_least16_t, atomic_char16_t);
_RUSTAUTO_ATOMIC_TYPEDEF(uint_least32_t, atomic_char32_t);
_RUSTAUTO_ATOMIC_TYPEDEF(wchar_t, atomic_wchar_t);
_RUSTAUTO_ATOMIC_TYPEDEF(int_least8_t, atomic_int_least8_t);
_RUSTAUTO_ATOMIC_TYPEDEF(uint_least8_t, atomic_uint_least8_t);
_RUSTAUTO_ATOMIC_TYPEDEF(int_least16_t, atomic_int_least16_t);
_RUSTAUTO_ATOMIC_TYPEDEF(uint_least16_t, atomic_uint_least16_t);
_RUSTAUTO_ATOMIC_TYPEDEF(int_least32_t, atomic_int_least32_t);
_RUSTAUTO_ATOMIC_TYPEDEF(uint_least32_t, atomic_uint_least32_t);
_RUSTAUTO_ATOMIC_TYPEDEF(int_least64_t, atomic_int_least64_t);
_RUSTAUTO_ATOMIC_TYPEDEF(uint_least64_t, atomic_uint_least64_t);
_RUSTAUTO_ATOMIC_TYPEDEF(int_fast8_t, atomic_int_fast8_t);
_RUSTAUTO_ATOMIC_TYPEDEF(uint_fast8_t, atomic_uint_fast8_t);
_RUSTAUTO_ATOMIC_TYPEDEF(int_fast16_t, atomic_int_fast16_t);
_RUSTAUTO_ATOMIC_TYPEDEF(uint_fast16_t, atomic_uint_fast16_t);
_RUSTAUTO_ATOMIC_TYPEDEF(int_fast32_t, atomic_int_fast32_t);
_RUSTAUTO_ATOMIC_TYPEDEF(uint_fast32_t, atomic_uint_fast32_t);
_RUSTAUTO_ATOMIC_TYPEDEF(int_fast64_t, atomic_int_fast64_t);
_RUSTAUTO_ATOMIC_TYPEDEF(uint_fast64_t, atomic_uint_fast64_t);
_RUSTAUTO_ATOMIC_TYPEDEF(intptr_t, atomic_intptr_t);
_RUSTAUTO_ATOMIC_TYPEDEF(uintptr_t, atomic_uintptr_t);
_RUSTAUTO_ATOMIC_TYPEDEF(size_t, atomic_size_t);
_RUSTAUTO_ATOMIC_TYPEDEF(ptrdiff_t, atomic_ptrdiff_t);
_RUSTAUTO_ATOMIC_TYPEDEF(intmax_t, atomic_intmax_t);
_RUSTAUTO_ATOMIC_TYPEDEF(uintmax_t, atomic_uintmax_t);

#undef _RUSTAUTO_ATOMIC_TYPEDEF

/* Suppress Clang -Watomic-alignment around intentional 64-bit libcall lowering
 * on 32-bit targets (max_atomic_width = 32) so -Wall -Werror builds stay clean. */
#if defined(__clang__)
#define _RUSTAUTO_ATOMIC_DIAG_PUSH                                             \
  _Pragma("clang diagnostic push")                                             \
      _Pragma("clang diagnostic ignored \"-Watomic-alignment\"")
#define _RUSTAUTO_ATOMIC_DIAG_POP _Pragma("clang diagnostic pop")
#else
#define _RUSTAUTO_ATOMIC_DIAG_PUSH
#define _RUSTAUTO_ATOMIC_DIAG_POP
#endif

/* C11 7.17.2 Initialization and 7.17.5 Lock-free query. */
#define ATOMIC_VAR_INIT(value) (value)

#if defined(__clang__)
#define atomic_init(obj, value)                                                \
  do {                                                                         \
    _RUSTAUTO_ATOMIC_DIAG_PUSH                                                 \
    __c11_atomic_init((obj), (value));                                         \
    _RUSTAUTO_ATOMIC_DIAG_POP                                                  \
  } while (0)

#define atomic_is_lock_free(obj) __c11_atomic_is_lock_free(sizeof(*(obj)))

/* C11 7.17.7 Generic operations on atomic types. */
#define atomic_store_explicit(obj, desired, order)                             \
  do {                                                                         \
    _RUSTAUTO_ATOMIC_DIAG_PUSH                                                 \
    __c11_atomic_store((obj), (desired), (order));                             \
    _RUSTAUTO_ATOMIC_DIAG_POP                                                  \
  } while (0)

#define atomic_store(obj, desired)                                             \
  atomic_store_explicit((obj), (desired), memory_order_seq_cst)

#define atomic_load_explicit(obj, order)                                       \
  __extension__({                                                              \
    _RUSTAUTO_ATOMIC_DIAG_PUSH                                                 \
    __typeof__(__c11_atomic_load((obj), (order))) _ra_val =                    \
        __c11_atomic_load((obj), (order));                                     \
    _RUSTAUTO_ATOMIC_DIAG_POP                                                  \
    _ra_val;                                                                   \
  })

#define atomic_load(obj) atomic_load_explicit((obj), memory_order_seq_cst)

#define atomic_exchange_explicit(obj, desired, order)                          \
  __extension__({                                                              \
    _RUSTAUTO_ATOMIC_DIAG_PUSH                                                 \
    __typeof__(__c11_atomic_exchange((obj), (desired), (order))) _ra_prev =    \
        __c11_atomic_exchange((obj), (desired), (order));                      \
    _RUSTAUTO_ATOMIC_DIAG_POP                                                  \
    _ra_prev;                                                                  \
  })

#define atomic_exchange(obj, desired)                                          \
  atomic_exchange_explicit((obj), (desired), memory_order_seq_cst)

#define atomic_compare_exchange_strong_explicit(obj, expected, desired, succ,  \
                                                fail)                          \
  __extension__({                                                              \
    _RUSTAUTO_ATOMIC_DIAG_PUSH                                                 \
    _Bool _ra_ok = __c11_atomic_compare_exchange_strong(                       \
        (obj), (expected), (desired), (succ), (fail));                         \
    _RUSTAUTO_ATOMIC_DIAG_POP                                                  \
    _ra_ok;                                                                    \
  })

#define atomic_compare_exchange_strong(obj, expected, desired)                 \
  atomic_compare_exchange_strong_explicit(                                     \
      (obj), (expected), (desired), memory_order_seq_cst,                      \
      memory_order_seq_cst)

#define atomic_compare_exchange_weak_explicit(obj, expected, desired, succ,    \
                                              fail)                            \
  __extension__({                                                              \
    _RUSTAUTO_ATOMIC_DIAG_PUSH                                                 \
    _Bool _ra_ok = __c11_atomic_compare_exchange_weak(                         \
        (obj), (expected), (desired), (succ), (fail));                         \
    _RUSTAUTO_ATOMIC_DIAG_POP                                                  \
    _ra_ok;                                                                    \
  })

#define atomic_compare_exchange_weak(obj, expected, desired)                   \
  atomic_compare_exchange_weak_explicit((obj), (expected), (desired),          \
                                        memory_order_seq_cst,                  \
                                        memory_order_seq_cst)

#define atomic_fetch_add_explicit(obj, operand, order)                         \
  __extension__({                                                              \
    _RUSTAUTO_ATOMIC_DIAG_PUSH                                                 \
    __typeof__(__c11_atomic_fetch_add((obj), (operand), (order))) _ra_prev =   \
        __c11_atomic_fetch_add((obj), (operand), (order));                     \
    _RUSTAUTO_ATOMIC_DIAG_POP                                                  \
    _ra_prev;                                                                  \
  })

#define atomic_fetch_add(obj, operand)                                         \
  atomic_fetch_add_explicit((obj), (operand), memory_order_seq_cst)

#define atomic_fetch_sub_explicit(obj, operand, order)                         \
  __extension__({                                                              \
    _RUSTAUTO_ATOMIC_DIAG_PUSH                                                 \
    __typeof__(__c11_atomic_fetch_sub((obj), (operand), (order))) _ra_prev =   \
        __c11_atomic_fetch_sub((obj), (operand), (order));                     \
    _RUSTAUTO_ATOMIC_DIAG_POP                                                  \
    _ra_prev;                                                                  \
  })

#define atomic_fetch_sub(obj, operand)                                         \
  atomic_fetch_sub_explicit((obj), (operand), memory_order_seq_cst)

#define atomic_fetch_or_explicit(obj, operand, order)                          \
  __extension__({                                                              \
    _RUSTAUTO_ATOMIC_DIAG_PUSH                                                 \
    __typeof__(__c11_atomic_fetch_or((obj), (operand), (order))) _ra_prev =    \
        __c11_atomic_fetch_or((obj), (operand), (order));                      \
    _RUSTAUTO_ATOMIC_DIAG_POP                                                  \
    _ra_prev;                                                                  \
  })

#define atomic_fetch_or(obj, operand)                                          \
  atomic_fetch_or_explicit((obj), (operand), memory_order_seq_cst)

#define atomic_fetch_xor_explicit(obj, operand, order)                         \
  __extension__({                                                              \
    _RUSTAUTO_ATOMIC_DIAG_PUSH                                                 \
    __typeof__(__c11_atomic_fetch_xor((obj), (operand), (order))) _ra_prev =   \
        __c11_atomic_fetch_xor((obj), (operand), (order));                     \
    _RUSTAUTO_ATOMIC_DIAG_POP                                                  \
    _ra_prev;                                                                  \
  })

#define atomic_fetch_xor(obj, operand)                                         \
  atomic_fetch_xor_explicit((obj), (operand), memory_order_seq_cst)

#define atomic_fetch_and_explicit(obj, operand, order)                         \
  __extension__({                                                              \
    _RUSTAUTO_ATOMIC_DIAG_PUSH                                                 \
    __typeof__(__c11_atomic_fetch_and((obj), (operand), (order))) _ra_prev =   \
        __c11_atomic_fetch_and((obj), (operand), (order));                     \
    _RUSTAUTO_ATOMIC_DIAG_POP                                                  \
    _ra_prev;                                                                  \
  })

#define atomic_fetch_and(obj, operand)                                         \
  atomic_fetch_and_explicit((obj), (operand), memory_order_seq_cst)
#else
#define atomic_init(obj, value) (*(obj) = (value))
#define atomic_is_lock_free(obj) __atomic_is_lock_free(sizeof(*(obj)), (obj))
#define atomic_store_explicit(obj, desired, order)                             \
  __atomic_store_n((obj), (desired), (order))
#define atomic_store(obj, desired)                                             \
  atomic_store_explicit((obj), (desired), memory_order_seq_cst)
#define atomic_load_explicit(obj, order) __atomic_load_n((obj), (order))
#define atomic_load(obj) atomic_load_explicit((obj), memory_order_seq_cst)
#define atomic_exchange_explicit(obj, desired, order)                          \
  __atomic_exchange_n((obj), (desired), (order))
#define atomic_exchange(obj, desired)                                          \
  atomic_exchange_explicit((obj), (desired), memory_order_seq_cst)
#define atomic_compare_exchange_strong_explicit(obj, expected, desired, succ,  \
                                                fail)                          \
  __atomic_compare_exchange_n((obj), (expected), (desired), false, (succ),     \
                              (fail))
#define atomic_compare_exchange_strong(obj, expected, desired)                 \
  atomic_compare_exchange_strong_explicit(                                     \
      (obj), (expected), (desired), memory_order_seq_cst,                      \
      memory_order_seq_cst)
#define atomic_compare_exchange_weak_explicit(obj, expected, desired, succ,    \
                                              fail)                            \
  __atomic_compare_exchange_n((obj), (expected), (desired), true, (succ),      \
                              (fail))
#define atomic_compare_exchange_weak(obj, expected, desired)                   \
  atomic_compare_exchange_weak_explicit((obj), (expected), (desired),          \
                                        memory_order_seq_cst,                  \
                                        memory_order_seq_cst)
#define atomic_fetch_add_explicit(obj, operand, order)                         \
  __atomic_fetch_add((obj), (operand), (order))
#define atomic_fetch_add(obj, operand)                                         \
  atomic_fetch_add_explicit((obj), (operand), memory_order_seq_cst)
#define atomic_fetch_sub_explicit(obj, operand, order)                         \
  __atomic_fetch_sub((obj), (operand), (order))
#define atomic_fetch_sub(obj, operand)                                         \
  atomic_fetch_sub_explicit((obj), (operand), memory_order_seq_cst)
#define atomic_fetch_or_explicit(obj, operand, order)                          \
  __atomic_fetch_or((obj), (operand), (order))
#define atomic_fetch_or(obj, operand)                                          \
  atomic_fetch_or_explicit((obj), (operand), memory_order_seq_cst)
#define atomic_fetch_xor_explicit(obj, operand, order)                         \
  __atomic_fetch_xor((obj), (operand), (order))
#define atomic_fetch_xor(obj, operand)                                         \
  atomic_fetch_xor_explicit((obj), (operand), memory_order_seq_cst)
#define atomic_fetch_and_explicit(obj, operand, order)                         \
  __atomic_fetch_and((obj), (operand), (order))
#define atomic_fetch_and(obj, operand)                                         \
  atomic_fetch_and_explicit((obj), (operand), memory_order_seq_cst)
#endif

/* C11 7.17.8 Atomic flag type and operations. */
typedef struct atomic_flag {
  atomic_bool _Value;
} atomic_flag;

#define ATOMIC_FLAG_INIT {0}

static inline _Bool atomic_flag_test_and_set_explicit(
    volatile atomic_flag *__object, memory_order __order) {
#if defined(__clang__)
  return __c11_atomic_exchange(&__object->_Value, 1, __order);
#else
  return __atomic_test_and_set(&__object->_Value, __order);
#endif
}

static inline _Bool atomic_flag_test_and_set(volatile atomic_flag *__object) {
  return atomic_flag_test_and_set_explicit(__object, memory_order_seq_cst);
}

static inline void atomic_flag_clear_explicit(volatile atomic_flag *__object,
                                              memory_order __order) {
#if defined(__clang__)
  __c11_atomic_store(&__object->_Value, 0, __order);
#else
  __atomic_clear(&__object->_Value, __order);
#endif
}

static inline void atomic_flag_clear(volatile atomic_flag *__object) {
  atomic_flag_clear_explicit(__object, memory_order_seq_cst);
}

#endif /* __cplusplus */

#endif
