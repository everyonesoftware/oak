#include <stdint.h>
#include <inttypes.h>
#include <stdio.h>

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
