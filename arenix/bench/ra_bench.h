/*
 * ra_bench.h - benchmarking framework for region_alloc.h submissions.
 *
 * The framework supplies main(), timing, latency histograms, hardware
 * counters and reporting. You supply the workloads: write one or more source
 * files containing RB_CASE blocks and build them with bench/run_bench.sh.
 *
 * Defining a case
 * ---------------
 *     #include "ra_bench.h"
 *
 *     RB_CASE(case_name) {
 *         ... set up (not measured) ...
 *         rb_begin(ctx);
 *         ... code to measure as a block ...
 *         rb_end(ctx, number_of_operations_performed);
 *
 *         ... and/or time individual operations:
 *         RB_TIME(ctx, statement);
 *         ... tear down (not measured) ...
 *     }
 *
 * Every case is run (warmup + reps) times. Each run is a fresh call of the
 * case body, so create and destroy regions inside the body.
 *
 * Two kinds of measurement, usable together in one case:
 *   rb_begin / rb_end  block measurement: wall time per operation, hardware
 *                      counters per operation, page faults, and (with
 *                      RB_HOOKS=1) malloc-family calls and memory syscalls.
 *   RB_TIME / rb_record  per-operation latency distribution (p50 ... max),
 *                      measured with the TSC; timer overhead is subtracted.
 *
 * Parameters: run with --param key=value and read with rb_param(ctx, "key", default).
 *
 * Platforms: Linux x86-64 (timer: TSC) and Linux arm64 (timer: CNTVCT_EL0).
 *
 * On arm64 the timer usually runs at a low fixed rate (24 MHz on Apple
 * silicon, about 42 ns per tick), so RB_TIME cannot resolve single fast
 * operations there; the driver prints the resolution at start-up. Use
 * rb_begin/rb_end blocks for arm64 measurements. Official evaluation runs
 * on x86-64.
 */
#ifndef RA_BENCH_H
#define RA_BENCH_H

#include <stddef.h>
#include <stdint.h>

#include "region_alloc.h"

#if !defined(__x86_64__) && !defined(__aarch64__)
#error "ra_bench supports Linux x86-64 and arm64 only"
#endif

#ifdef __cplusplus
extern "C" {
#endif

typedef struct rb_ctx rb_ctx_t;
typedef void (*rb_case_fn)(rb_ctx_t* ctx);

/* Registration (used by RB_CASE; you normally do not call it directly). */
void rb_register(const char* name, rb_case_fn fn);

/* Block measurement. Calls may repeat within one run; results accumulate.
   `ops` is the number of operations performed between begin and end. */
void rb_begin(rb_ctx_t* ctx);
void rb_end(rb_ctx_t* ctx, uint64_t ops);

/* Record one per-operation latency, in TSC ticks (stop - start). */
void rb_record(rb_ctx_t* ctx, uint64_t ticks);

/* Run information. */
uint64_t    rb_param(const rb_ctx_t* ctx, const char* key, uint64_t def);
uint32_t    rb_rep(const rb_ctx_t* ctx);        /* 0-based run index (warmup and measured runs counted separately) */
int         rb_is_warmup(const rb_ctx_t* ctx);  /* 1 during warmup runs */
const char* rb_case_name(const rb_ctx_t* ctx);

/* Serialising timer reads for timing short operations.
   x86-64: TSC.  arm64: virtual counter, with ISB barriers so the read is
   not reordered around the code being timed. */
#if defined(__x86_64__)
static inline uint64_t rb_tsc_start(void) {
    uint32_t lo, hi;
    __asm__ volatile("lfence\n\trdtsc\n\tlfence" : "=a"(lo), "=d"(hi) :: "memory");
    return ((uint64_t)hi << 32) | lo;
}
static inline uint64_t rb_tsc_stop(void) {
    uint32_t lo, hi, aux;
    __asm__ volatile("rdtscp\n\tlfence" : "=a"(lo), "=d"(hi), "=c"(aux) :: "memory");
    (void)aux;
    return ((uint64_t)hi << 32) | lo;
}
#else
static inline uint64_t rb_tsc_start(void) {
    uint64_t v;
    __asm__ volatile("isb\n\tmrs %0, cntvct_el0\n\tisb" : "=r"(v) :: "memory");
    return v;
}
static inline uint64_t rb_tsc_stop(void) {
    uint64_t v;
    __asm__ volatile("isb\n\tmrs %0, cntvct_el0\n\tisb" : "=r"(v) :: "memory");
    return v;
}
#endif

/* Keep a value alive / force memory to be considered used. */
#define RB_KEEP(x) __asm__ volatile("" : : "g"(x) : "memory")
static inline void rb_clobber(void) { __asm__ volatile("" ::: "memory"); }

#define RB_TIME(ctx, stmt)                         \
    do {                                           \
        uint64_t rb_t0_ = rb_tsc_start();          \
        stmt;                                      \
        uint64_t rb_t1_ = rb_tsc_stop();           \
        rb_record((ctx), rb_t1_ - rb_t0_);         \
    } while (0)

#define RB_CASE(name)                                                        \
    static void rb_case_##name(rb_ctx_t* ctx);                               \
    __attribute__((constructor)) static void rb_register_##name(void) {      \
        rb_register(#name, rb_case_##name);                                 \
    }                                                                        \
    static void rb_case_##name(rb_ctx_t* ctx)

#ifdef __cplusplus
}
#endif

#endif /* RA_BENCH_H */
