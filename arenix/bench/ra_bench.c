/*
 * ra_bench.c - benchmark driver: main(), timing, histograms, counters, output.
 *
 *   ./bench [--list] [--only a,b] [--reps N] [--warmup N] [--cpu N]
 *           [--param key=value]... [--csv FILE]
 */
#define _GNU_SOURCE
#include "ra_bench.h"
#include "ra_hooks.h"

#include <errno.h>
#include <linux/perf_event.h>
#include <sched.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

/* ra_hooks.c is linked only when RB_HOOKS=1; detect it at run time. */
extern ra_hook_counters_t ra_hooks __attribute__((weak));

/* ---------------------------------------------------------------------- */
/* Registry                                                                */
/* ---------------------------------------------------------------------- */

#define RB_MAX_CASES 256
typedef struct { const char* name; rb_case_fn fn; } rb_entry_t;
static rb_entry_t g_cases[RB_MAX_CASES];
static int g_ncases;

void rb_register(const char* name, rb_case_fn fn) {
    if (g_ncases < RB_MAX_CASES) {
        g_cases[g_ncases].name = name;
        g_cases[g_ncases].fn = fn;
        g_ncases++;
    } else {
        fprintf(stderr, "ra_bench: too many cases (max %d), ignoring %s\n", RB_MAX_CASES, name);
    }
}

/* ---------------------------------------------------------------------- */
/* Latency histogram: exact below 64 ticks, then 32 sub-buckets per power  */
/* of two (relative error < 3.2%).                                         */
/* ---------------------------------------------------------------------- */

#define H_SUB 32u
#define H_EXACT 64u
#define H_MAXEXP 42u
#define H_BUCKETS (H_EXACT + H_MAXEXP * H_SUB)

typedef struct {
    uint64_t b[H_BUCKETS];
    uint64_t n, max, sum;
} hist_t;

static unsigned h_index(uint64_t v) {
    if (v < H_EXACT) return (unsigned)v;
    unsigned msb = 63u - (unsigned)__builtin_clzll(v);
    unsigned e = msb - 5u;                       /* >= 1 */
    if (e > H_MAXEXP) return H_BUCKETS - 1;
    return H_EXACT + (e - 1u) * H_SUB + (unsigned)((v >> e) - H_SUB);
}
static double h_value(unsigned i) {             /* bucket midpoint */
    if (i < H_EXACT) return (double)i;
    unsigned e = (i - H_EXACT) / H_SUB + 1u;
    unsigned sub = (i - H_EXACT) % H_SUB;
    double lo = (double)((uint64_t)(H_SUB + sub) << e);
    return lo + (double)((uint64_t)1 << e) / 2.0;
}
static void h_add(hist_t* h, uint64_t v) {
    h->b[h_index(v)]++;
    h->n++;
    h->sum += v;
    if (v > h->max) h->max = v;
}
static double h_pct(const hist_t* h, double p) {
    if (!h->n) return 0;
    uint64_t want = (uint64_t)(p * (double)h->n);
    if (want >= h->n) want = h->n - 1;
    uint64_t acc = 0;
    for (unsigned i = 0; i < H_BUCKETS; i++) {
        acc += h->b[i];
        if (acc > want) return h_value(i);
    }
    return (double)h->max;
}

/* ---------------------------------------------------------------------- */
/* Hardware counters (perf_event_open), with graceful fallback             */
/* ---------------------------------------------------------------------- */

enum { C_CYCLES, C_INSTR, C_L1D, C_LLC, C_DTLB, C_N };
static const char* C_NAME[C_N] = {"cycles", "instructions", "L1D_miss", "LLC_miss", "dTLB_miss"};
static int g_fd[C_N] = {-1, -1, -1, -1, -1};

static int perf_open(uint32_t type, uint64_t config) {
    struct perf_event_attr a;
    memset(&a, 0, sizeof a);
    a.size = sizeof a;
    a.type = type;
    a.config = config;
    a.exclude_kernel = 1;
    a.exclude_hv = 1;
    return (int)syscall(SYS_perf_event_open, &a, 0, -1, -1, 0);
}
static void counters_open(void) {
    g_fd[C_CYCLES] = perf_open(PERF_TYPE_HARDWARE, PERF_COUNT_HW_CPU_CYCLES);
    g_fd[C_INSTR]  = perf_open(PERF_TYPE_HARDWARE, PERF_COUNT_HW_INSTRUCTIONS);
    g_fd[C_L1D]    = perf_open(PERF_TYPE_HW_CACHE, PERF_COUNT_HW_CACHE_L1D |
                               (PERF_COUNT_HW_CACHE_OP_READ << 8) | (PERF_COUNT_HW_CACHE_RESULT_MISS << 16));
    g_fd[C_LLC]    = perf_open(PERF_TYPE_HARDWARE, PERF_COUNT_HW_CACHE_MISSES);
    g_fd[C_DTLB]   = perf_open(PERF_TYPE_HW_CACHE, PERF_COUNT_HW_CACHE_DTLB |
                               (PERF_COUNT_HW_CACHE_OP_READ << 8) | (PERF_COUNT_HW_CACHE_RESULT_MISS << 16));
}
static void counters_read(uint64_t out[C_N]) {
    for (int i = 0; i < C_N; i++) {
        uint64_t v = 0;
        if (g_fd[i] >= 0 && read(g_fd[i], &v, sizeof v) != (ssize_t)sizeof v) v = 0;
        out[i] = v;
    }
}

/* ---------------------------------------------------------------------- */
/* TSC calibration                                                         */
/* ---------------------------------------------------------------------- */

static double g_ns_per_tick = 1.0;
static uint64_t g_timer_overhead;

static uint64_t mono_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000000000ull + (uint64_t)ts.tv_nsec;
}
static void calibrate(void) {
    uint64_t n0 = mono_ns(), t0 = rb_tsc_start();
    while (mono_ns() - n0 < 100000000ull) {}
    uint64_t n1 = mono_ns(), t1 = rb_tsc_stop();
    g_ns_per_tick = (double)(n1 - n0) / (double)(t1 - t0);
    uint64_t best = UINT64_MAX;
    for (int i = 0; i < 100000; i++) {
        uint64_t a = rb_tsc_start();
        uint64_t b = rb_tsc_stop();
        if (b - a < best) best = b - a;
    }
    g_timer_overhead = best;
}

/* ---------------------------------------------------------------------- */
/* Context                                                                 */
/* ---------------------------------------------------------------------- */

#define MAX_PARAMS 32
typedef struct { char key[64]; uint64_t val; } param_t;
static param_t g_params[MAX_PARAMS];
static int g_nparams;

typedef struct {
    uint64_t ops, ns, faults, mallocs, syscalls;
    uint64_t ctr[C_N];
    int sections;
} rep_t;

struct rb_ctx {
    const char* name;
    uint32_t rep;
    int warmup;
    int in_section;
    hist_t* hist;
    rep_t cur;
    /* state at rb_begin */
    uint64_t t_ns, flt, mal, sys;
    uint64_t c0[C_N];
};

static uint64_t faults_now(void) {
    struct rusage u;
    getrusage(RUSAGE_SELF, &u);
    return (uint64_t)(u.ru_minflt + u.ru_majflt);
}

void rb_begin(rb_ctx_t* ctx) {
    if (ctx->in_section) { fprintf(stderr, "ra_bench: %s: nested rb_begin\n", ctx->name); exit(2); }
    ctx->in_section = 1;
    if (&ra_hooks) { ctx->mal = ra_hooks.malloc_calls; ctx->sys = ra_hooks.syscalls; }
    ctx->flt = faults_now();
    counters_read(ctx->c0);
    ctx->t_ns = mono_ns();
}

void rb_end(rb_ctx_t* ctx, uint64_t ops) {
    uint64_t t1 = mono_ns();
    uint64_t c1[C_N];
    counters_read(c1);
    uint64_t f1 = faults_now();
    if (!ctx->in_section) { fprintf(stderr, "ra_bench: %s: rb_end without rb_begin\n", ctx->name); exit(2); }
    ctx->in_section = 0;
    if (ctx->warmup) return;
    ctx->cur.sections++;
    ctx->cur.ops += ops;
    ctx->cur.ns += t1 - ctx->t_ns;
    ctx->cur.faults += f1 - ctx->flt;
    for (int i = 0; i < C_N; i++) ctx->cur.ctr[i] += c1[i] - ctx->c0[i];
    if (&ra_hooks) {
        ctx->cur.mallocs += ra_hooks.malloc_calls - ctx->mal;
        ctx->cur.syscalls += ra_hooks.syscalls - ctx->sys;
    }
}

void rb_record(rb_ctx_t* ctx, uint64_t ticks) {
    if (ctx->warmup) return;
    h_add(ctx->hist, ticks > g_timer_overhead ? ticks - g_timer_overhead : 0);
}

uint64_t rb_param(const rb_ctx_t* ctx, const char* key, uint64_t def) {
    (void)ctx;
    for (int i = 0; i < g_nparams; i++)
        if (!strcmp(g_params[i].key, key)) return g_params[i].val;
    return def;
}
uint32_t rb_rep(const rb_ctx_t* ctx) { return ctx->rep; }
int rb_is_warmup(const rb_ctx_t* ctx) { return ctx->warmup; }
const char* rb_case_name(const rb_ctx_t* ctx) { return ctx->name; }

/* ---------------------------------------------------------------------- */
/* Reporting                                                               */
/* ---------------------------------------------------------------------- */

static int cmp_double(const void* a, const void* b) {
    double x = *(const double*)a, y = *(const double*)b;
    return (x > y) - (x < y);
}

typedef struct {
    double nsop_med, nsop_min, nsop_max;
    double ops_per_rep, faults_per_rep, mallocs_per_rep, syscalls_per_rep;
    double ctr_per_op[C_N];
    int have_sections;
} summary_t;

static summary_t summarise(const rep_t* reps, uint32_t n) {
    summary_t s;
    memset(&s, 0, sizeof s);
    double* v = (double*)calloc(n ? n : 1, sizeof(double));
    uint32_t k = 0;
    uint64_t ops = 0, flt = 0, mal = 0, sys = 0, ctr[C_N] = {0};
    for (uint32_t i = 0; i < n; i++) {
        if (!reps[i].sections || !reps[i].ops) continue;
        v[k++] = (double)reps[i].ns / (double)reps[i].ops;
        ops += reps[i].ops; flt += reps[i].faults; mal += reps[i].mallocs; sys += reps[i].syscalls;
        for (int c = 0; c < C_N; c++) ctr[c] += reps[i].ctr[c];
    }
    if (k) {
        qsort(v, k, sizeof *v, cmp_double);
        s.have_sections = 1;
        s.nsop_med = (k % 2) ? v[k / 2] : (v[k / 2 - 1] + v[k / 2]) / 2.0;
        s.nsop_min = v[0];
        s.nsop_max = v[k - 1];
        s.ops_per_rep = (double)ops / k;
        s.faults_per_rep = (double)flt / k;
        s.mallocs_per_rep = (double)mal / k;
        s.syscalls_per_rep = (double)sys / k;
        for (int c = 0; c < C_N; c++) s.ctr_per_op[c] = ops ? (double)ctr[c] / (double)ops : 0;
    }
    free(v);
    return s;
}

static void fmt_ctr(char* buf, size_t n, int c, double v) {
    if (g_fd[c] < 0) snprintf(buf, n, "n/a");
    else snprintf(buf, n, "%.3f", v);
}

/* ---------------------------------------------------------------------- */
/* main                                                                    */
/* ---------------------------------------------------------------------- */

static int selected(const char* only, const char* name) {
    if (!only) return 1;
    size_t len = strlen(name);
    const char* p = only;
    while ((p = strstr(p, name)) != NULL) {
        int start_ok = (p == only) || p[-1] == ',';
        int end_ok = p[len] == 0 || p[len] == ',';
        if (start_ok && end_ok) return 1;
        p += len;
    }
    return 0;
}

static void usage(const char* argv0) {
    fprintf(stderr,
            "usage: %s [--list] [--only a,b] [--reps N] [--warmup N] [--cpu N]\n"
            "          [--param key=value]... [--csv FILE]\n", argv0);
}

int main(int argc, char** argv) {
    const char* only = NULL;
    const char* csv = NULL;
    uint32_t reps = 10, warmup = 1;
    int cpu = -1, list = 0;
    for (int i = 1; i < argc; i++) {
        if (!strcmp(argv[i], "--list")) list = 1;
        else if (!strcmp(argv[i], "--only") && i + 1 < argc) only = argv[++i];
        else if (!strcmp(argv[i], "--reps") && i + 1 < argc) reps = (uint32_t)strtoul(argv[++i], NULL, 0);
        else if (!strcmp(argv[i], "--warmup") && i + 1 < argc) warmup = (uint32_t)strtoul(argv[++i], NULL, 0);
        else if (!strcmp(argv[i], "--cpu") && i + 1 < argc) cpu = atoi(argv[++i]);
        else if (!strcmp(argv[i], "--csv") && i + 1 < argc) csv = argv[++i];
        else if (!strcmp(argv[i], "--param") && i + 1 < argc) {
            const char* kv = argv[++i];
            const char* eq = strchr(kv, '=');
            if (!eq || g_nparams >= MAX_PARAMS || (size_t)(eq - kv) >= sizeof g_params[0].key) {
                fprintf(stderr, "bad --param '%s' (expected key=value)\n", kv);
                return 2;
            }
            memcpy(g_params[g_nparams].key, kv, (size_t)(eq - kv));
            g_params[g_nparams].key[eq - kv] = 0;
            g_params[g_nparams].val = strtoull(eq + 1, NULL, 0);
            g_nparams++;
        } else { usage(argv[0]); return 2; }
    }
    if (reps == 0) reps = 1;

    if (list) {
        for (int i = 0; i < g_ncases; i++) printf("%s\n", g_cases[i].name);
        return 0;
    }
    if (g_ncases == 0) {
        fprintf(stderr, "ra_bench: no cases registered. Add source files containing RB_CASE(...) blocks.\n");
        return 2;
    }

    if (cpu >= 0) {
        cpu_set_t set;
        CPU_ZERO(&set);
        CPU_SET(cpu, &set);
        if (sched_setaffinity(0, sizeof set, &set) != 0)
            fprintf(stderr, "warning: could not pin to CPU %d: %s\n", cpu, strerror(errno));
    }
    calibrate();
    counters_open();

    int nctr = 0;
    for (int c = 0; c < C_N; c++) nctr += g_fd[c] >= 0;
#if defined(__x86_64__)
    const char* arch = "x86-64";
#else
    const char* arch = "arm64";
#endif
    printf("ra_bench  allocator=%s caps=0x%02x  arch=%s  timer=%.3f GHz (%.2f ns/tick)  "
           "timer overhead=%.1f ns  reps=%u warmup=%u cpu=%d\n",
           ra_name(), ra_capabilities(), arch, 1.0 / g_ns_per_tick, g_ns_per_tick,
           (double)g_timer_overhead * g_ns_per_tick, reps, warmup, cpu);
    if (g_ns_per_tick > 2.0)
        printf("note: timer resolution is %.1f ns, so RB_TIME latencies of fast operations are "
               "not meaningful here; use rb_begin/rb_end blocks.\n", g_ns_per_tick);
#if !defined(__x86_64__)
    printf("note: official evaluation runs on x86-64; arm64 numbers are for your own comparisons only.\n");
#endif
    printf("hardware counters: %s   malloc/syscall counting: %s\n",
           nctr == C_N ? "available" : nctr ? "partial" : "unavailable (check perf_event_paranoid)",
           &ra_hooks ? "on" : "off (build with RB_HOOKS=1)");

    FILE* out = NULL;
    if (csv) {
        int exists = access(csv, F_OK) == 0;
        out = fopen(csv, "a");
        if (!out) { perror(csv); return 2; }
        if (!exists)
            fprintf(out, "allocator,case,reps,ops_per_rep,ns_per_op_median,ns_per_op_min,ns_per_op_max,"
                         "lat_samples,lat_mean_ns,lat_p50_ns,lat_p90_ns,lat_p99_ns,lat_p999_ns,lat_max_ns,"
                         "cycles_per_op,instr_per_op,l1d_miss_per_op,llc_miss_per_op,dtlb_miss_per_op,"
                         "faults_per_rep,mallocs_per_rep,syscalls_per_rep\n");
    }

    hist_t* hist = (hist_t*)calloc(1, sizeof(hist_t));
    rep_t* rr = (rep_t*)calloc(reps, sizeof(rep_t));
    for (int ci = 0; ci < g_ncases; ci++) {
        if (!selected(only, g_cases[ci].name)) continue;
        memset(hist, 0, sizeof *hist);
        memset(rr, 0, reps * sizeof(rep_t));
        rb_ctx_t ctx;
        memset(&ctx, 0, sizeof ctx);
        ctx.name = g_cases[ci].name;
        ctx.hist = hist;

        ctx.warmup = 1;
        for (uint32_t w = 0; w < warmup; w++) {
            ctx.rep = w;
            g_cases[ci].fn(&ctx);
        }
        ctx.warmup = 0;
        for (uint32_t r = 0; r < reps; r++) {
            ctx.rep = r;
            memset(&ctx.cur, 0, sizeof ctx.cur);
            g_cases[ci].fn(&ctx);
            if (ctx.in_section) {
                fprintf(stderr, "ra_bench: %s: rb_begin without rb_end\n", ctx.name);
                return 2;
            }
            rr[r] = ctx.cur;
        }

        summary_t s = summarise(rr, reps);
        printf("\n== %s\n", ctx.name);
        char cb[C_N][32];
        for (int c = 0; c < C_N; c++) fmt_ctr(cb[c], sizeof cb[c], c, s.ctr_per_op[c]);
        if (s.have_sections) {
            printf("  block    : %.0f ops/rep   ns/op median %.3f   min %.3f   max %.3f\n",
                   s.ops_per_rep, s.nsop_med, s.nsop_min, s.nsop_max);
            printf("  per op   : cycles %s   instructions %s   L1D miss %s   LLC miss %s   dTLB miss %s\n",
                   cb[C_CYCLES], cb[C_INSTR], cb[C_L1D], cb[C_LLC], cb[C_DTLB]);
            if (&ra_hooks)
                printf("  per rep  : page faults %.1f   malloc calls %.1f   memory syscalls %.1f\n",
                       s.faults_per_rep, s.mallocs_per_rep, s.syscalls_per_rep);
            else
                printf("  per rep  : page faults %.1f\n", s.faults_per_rep);
        }
        double tk = g_ns_per_tick;
        if (hist->n) {
            printf("  latency  : n=%llu   mean %.1f   p50 %.1f   p90 %.1f   p99 %.1f   p99.9 %.1f   max %.1f  (ns)\n",
                   (unsigned long long)hist->n, (double)hist->sum / (double)hist->n * tk,
                   h_pct(hist, 0.50) * tk, h_pct(hist, 0.90) * tk, h_pct(hist, 0.99) * tk,
                   h_pct(hist, 0.999) * tk, (double)hist->max * tk);
        }
        if (!s.have_sections && !hist->n)
            printf("  (no measurements: call rb_begin/rb_end or RB_TIME in the case)\n");

        if (out) {
            fprintf(out, "%s,%s,%u,%.0f,%.4f,%.4f,%.4f,%llu,%.2f,%.2f,%.2f,%.2f,%.2f,%.2f,",
                    ra_name(), ctx.name, reps, s.ops_per_rep, s.nsop_med, s.nsop_min, s.nsop_max,
                    (unsigned long long)hist->n,
                    hist->n ? (double)hist->sum / (double)hist->n * tk : 0.0,
                    h_pct(hist, 0.50) * tk, h_pct(hist, 0.90) * tk, h_pct(hist, 0.99) * tk,
                    h_pct(hist, 0.999) * tk, (double)hist->max * tk);
            for (int c = 0; c < C_N; c++) {
                if (g_fd[c] >= 0) fprintf(out, "%.4f,", s.ctr_per_op[c]);
                else fprintf(out, ",");
            }
            if (&ra_hooks)
                fprintf(out, "%.1f,%.1f,%.1f\n", s.faults_per_rep, s.mallocs_per_rep, s.syscalls_per_rep);
            else
                fprintf(out, "%.1f,,\n", s.faults_per_rep);
        }
    }
    (void)C_NAME;
    if (out) fclose(out);
    free(hist);
    free(rr);
    return 0;
}
