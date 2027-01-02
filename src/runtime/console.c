#include <stdint.h>
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>

#if !defined(_WIN64) || !defined(__x86_64__)
#error Oak currently requires a Windows x64 C toolchain
#endif

/* The host owns this capability; Oak functions can only pass it around. */
typedef struct {
    FILE *output;
    int write_failed;
} OakProcess;

static void oak_write_line(OakProcess *process, int32_t value) {
    if (fprintf(process->output, "%" PRId32 "\n", value) < 0) {
        process->write_failed = 1;
    }
}

static int oak_finish(OakProcess *process, int32_t status) {
    if (fflush(process->output) == EOF || process->write_failed) {
        fputs("oak: stdout write failed\n", stderr);
        return 2;
    }
    return (int)status;
}

/* Runtime checks for `unproven` blocks. The compiler calls these only where it has no proof. */
static _Noreturn void oak_fail(int line, int column, const char *problem) {
    fflush(stdout);
    fprintf(stderr, "oak: %s:%d:%d: check failed: %s\n", oak_source, line, column, problem);
    exit(3);
}

static inline int32_t oak_to_int32(int64_t value, int line, int column) {
    if (value < INT32_MIN || value > INT32_MAX) {
        oak_fail(line, column, "value does not fit in Int32");
    }
    return (int32_t)value;
}

static inline int64_t oak_add(int64_t left, int64_t right, int line, int column) {
    int64_t result;
    if (__builtin_add_overflow(left, right, &result)) {
        oak_fail(line, column, "`+` overflows Int64");
    }
    return result;
}

static inline int64_t oak_subtract(int64_t left, int64_t right, int line, int column) {
    int64_t result;
    if (__builtin_sub_overflow(left, right, &result)) {
        oak_fail(line, column, "`-` overflows Int64");
    }
    return result;
}

static inline int64_t oak_multiply(int64_t left, int64_t right, int line, int column) {
    int64_t result;
    if (__builtin_mul_overflow(left, right, &result)) {
        oak_fail(line, column, "`*` overflows Int64");
    }
    return result;
}

static inline int64_t oak_divide(int64_t left, int64_t right, int line, int column) {
    if (right == 0) {
        oak_fail(line, column, "`/` by zero");
    }
    if (left == INT64_MIN && right == -1) {
        oak_fail(line, column, "`/` overflows Int64");
    }
    return left / right;
}

/* Any remainder by -1 is zero, and INT64_MIN % -1 would trap. */
static inline int64_t oak_guarded_remainder(int64_t left, int64_t right) {
    return right == -1 ? 0 : left % right;
}

static inline int64_t oak_remainder(int64_t left, int64_t right, int line, int column) {
    if (right == 0) {
        oak_fail(line, column, "`%` by zero");
    }
    return oak_guarded_remainder(left, right);
}
