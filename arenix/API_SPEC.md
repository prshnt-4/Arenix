# Arenix: region allocator API specification v1

This document is the binding contract for every submission. `include/region_alloc.h` is the machine-readable part of it. Where the two disagree, this document wins.

The API is frozen at version 1 for the whole project. Any later change would be added as version 2, with reserved fields and new capability bits, and would not change anything described here.

---

## 1. Files

| File | Purpose |
|---|---|
| `include/region_alloc.h` | The API header. Do not modify. |
| `conformance/ra_test.c` | Conformance tests (T01–T23) |
| `conformance/ra_hooks.c`, `ra_hooks.h` | Count `malloc`-family calls and memory system calls made by the allocator |
| `conformance/run_conformance.sh` | Builds an allocator and runs the conformance tests (§13.1) |
| `bench/ra_bench.h`, `ra_bench.c` | Framework for benchmarking your own workloads (§13.2) |
| `bench/run_bench.sh` | Builds an allocator together with your benchmark cases and runs them |
| `ci/conformance.yml` | GitHub Actions workflow that runs the conformance tests on every push (§13.3) |

---

## 2. General rules

1. **Valid handles.** Every function taking `ra_region_t*` requires a live region returned by `ra_create`, except `ra_destroy`, which also accepts `NULL`. Passing anything else is undefined behaviour, and the harness never does it.
2. **No crashes on bad input that the spec defines.** Invalid alignments, impossible sizes and limit overruns return `NULL`. They never abort, throw, print or call `exit`.
3. **No output.** Submissions must not write to stdout or stderr.
4. **No exceptions or panics across the API boundary.** C++ must catch everything; Rust must use `panic = "abort"` or catch unwinds.
5. **Threading.** Calls on *different* regions may run at the same time on different threads. Calls on the *same* region are never concurrent. `ra_name`, `ra_api_version`, `ra_capabilities`, `ra_create` and `ra_destroy` must be thread-safe.
6. **Symbols.** The static library must export the 15 API functions and nothing else that could clash. It must not define `main`, and must not define or wrap `malloc`, `free`, `mmap` or any other libc symbol.

---

## 3. Types

### 3.1 `ra_config_t` (64 bytes)

| Field | Meaning |
|---|---|
| `capacity` | Bytes of memory that plain `ra_alloc` can use without growing (see §6). `0` selects an implementation default. Implementations may round it up. |
| `max_capacity` | Upper bound on `bytes_used` (§5). `0` means unbounded. If non-zero and smaller than `capacity`, `ra_create` returns `NULL`. |
| `flags` | `RA_CFG_*` bits. Unknown bits are ignored. A flag that cannot be honoured, such as huge pages that are unavailable, is silently ignored; `ra_create` must not fail because of it. |
| `epochs` | Size of the epoch ring (§9). `0` or `1` disables epochs. |
| `reserved0`, `reserved1`, `reserved[4]` | Set to zero by the caller; ignored by the implementation. |

`ra_create(NULL)` behaves exactly like an all-zero config.

### 3.2 `ra_request_t` (24 bytes)

| Field | Meaning |
|---|---|
| `size` | Bytes requested |
| `align` | `0` (treated as 1), or a power of two up to `RA_MAX_ALIGN` (4096) |
| `hint` | `RA_HINT_NONE`, `RA_HINT_HOT` or `RA_HINT_COLD`. Any other value is treated as `RA_HINT_NONE`. |
| `group` | Co-location group; `0` means no group. Every value is valid. |

Hints and groups affect only *where* memory is placed. They never change correctness, alignment, accounting or lifetime. An implementation without `RA_CAP_HINTS` or `RA_CAP_GROUPS` ignores them.

`hint` and `group` are `uint32_t` rather than enum types, because the size of an enum differs between C, C++ and Rust.

### 3.3 `ra_marker_t` (128 bytes)

An opaque value passed and returned by value. If an implementation needs more than 128 bytes of state for a marker, it may keep that state inside the region and store a reference in the marker. The harness never nests markers deeper than `RA_MAX_MARK_DEPTH` (64).

### 3.4 `ra_stats_t` (64 bytes)

`ra_get_stats` must write **every** field, including setting `reserved[]` to 0. The harness fills the struct with garbage before each call to check this. Field meanings are defined in §5.

---

## 4. Functions

### Identity
| Function | Contract |
|---|---|
| `ra_name()` | Static, non-NULL string of 1–32 characters from `[A-Za-z0-9_-]`; the same on every call |
| `ra_api_version()` | Returns `RA_API_VERSION` (1) |
| `ra_capabilities()` | Bitwise OR of the `RA_CAP_*` bits actually implemented. No undefined bits; the same on every call. `RA_CAP_FREE`, `RA_CAP_EPOCHS` and `RA_CAP_PREFAULT` are tested for their behaviour (§11). `RA_CAP_HINTS`, `RA_CAP_GROUPS` and `RA_CAP_HUGEPAGES` affect only placement, so the tests check correctness only; their effect shows up in the benchmarks. |

### Lifecycle
| Function | Contract |
|---|---|
| `ra_create(cfg)` | Returns a new region, or `NULL` on an invalid config or when memory is exhausted |
| `ra_destroy(r)` | Releases everything the region holds. `NULL` is a no-op. Repeated create/destroy cycles must not leak (T23). |
| `ra_warmup(r)` | Prepares the region for the hot path: mapping, pre-faulting, filling chunk pools. It is idempotent, may be called at any time, must preserve the contents of live allocations, and must not change `bytes_requested`, `bytes_used` or `peak_bytes_used`. It may change `bytes_reserved` and `chunk_count`. |

### Allocation
**`ra_alloc(r, size, align)`** returns a pointer aligned to `align` (0 is treated as 1), or `NULL` in exactly these cases:
- `align` is not a power of two, or is larger than 4096
- `size` is impossible: the computation would overflow, or no memory can be obtained. Requests near `SIZE_MAX` must return `NULL` and must never wrap around.
- `max_capacity` would be exceeded (§6)

Requests larger than `capacity`, or larger than any internal chunk, must succeed when `max_capacity` is 0 and memory is available.

`size == 0` returns a valid, aligned, non-NULL pointer that the caller will not dereference. It need not be unique, and it adds 0 to `bytes_requested`.

The memory stays valid, and its contents untouched by the allocator, until it is released by `ra_rewind` past it, `ra_reset`, epoch expiry, `ra_free` or `ra_destroy`.

**`ra_alloc_ex(r, req)`** is the same as `ra_alloc`, plus placement hints. `req` must be non-NULL. With `hint = NONE` and `group = 0`, its results and accounting must be identical to `ra_alloc`.

**`ra_free(r, p, size)`**:
- `p == NULL` is a no-op.
- `size` must equal the size originally requested for `p`.
- `p` must have been allocated in the **current** epoch.
- Without `RA_CAP_FREE`, `ra_free` must be a harmless no-op.
- With `RA_CAP_FREE`, freed blocks must be reusable by later requests of the same size; see §8.
- After `ra_free`, the caller never touches `p` again.

### Bulk release
| Function | Contract |
|---|---|
| `ra_mark(r)` | Captures the state of the current epoch, covering **all** sub-regions (default, hot, cold, groups) |
| `ra_rewind(r, m)` | See §7 |
| `ra_reset(r)` | Releases every allocation in every epoch. `bytes_requested` and `bytes_used` become 0. The region keeps at least `capacity` bytes for reuse. All markers become invalid. |
| `ra_epoch_advance(r)` | See §9 |

### Introspection
`ra_get_stats(r, out)` fills `*out` (§5). It must not allocate or make system calls.

---

## 5. Accounting

| Field | Definition |
|---|---|
| `bytes_requested` | Sum of `size` over every successful allocation that has not been released by `ra_reset`, `ra_rewind` or epoch expiry. **`ra_free` does not decrease it.** Failed calls add nothing. |
| `bytes_used` | Bytes of the region's memory consumed by those allocations, including alignment padding, size-class rounding and chunk tails abandoned when moving to a new chunk. Reusing a freed block does not increase it. |
| `bytes_reserved` | Address space currently mapped or held by the region, including metadata |
| `peak_bytes_used` | Highest `bytes_used` since `ra_create`. Reset and rewind do not lower it. |
| `slow_path_count` | Number of allocations that left the fast path since `ra_create` |
| `chunk_count` | Number of memory chunks currently held, including spares |

These invariants always hold, and the harness checks them:
- `peak_bytes_used >= bytes_used`
- `bytes_reserved >= bytes_used`
- `bytes_used >= bytes_requested`, as long as `ra_free` has never been called on the region. With free-list reuse, `bytes_requested` can legitimately exceed `bytes_used`.
- `bytes_requested` exactly equals the harness's own running total (T13, T17, T20).

---

## 6. Capacity and limits

- **`capacity`** is the memory available to plain `ra_alloc` (and to `ra_alloc_ex` with `NONE`/`0`) without growing. Sub-regions for hints and groups may reserve memory beyond it.
- **Growth.** When `capacity` is exhausted, the region grows by obtaining more chunks, unless `max_capacity` forbids it.
- **`max_capacity`** bounds `bytes_used`. An allocation that would push `bytes_used` above `max_capacity` returns `NULL`, and `bytes_used` must never exceed `max_capacity`.
- **No early refusal.** For `max_capacity ≥ 1 MiB` and requests of at most 4 KiB, `ra_alloc` and `ra_alloc_ex` may return `NULL` because of the limit only when `bytes_used ≥ 0.9 × max_capacity`.
- **Epochs.** In epoch mode, `capacity` and `max_capacity` apply to **each epoch slot** separately.

---

## 7. Markers

- `ra_rewind(r, m)` releases every allocation made after `ra_mark` returned `m`, in all sub-regions. `bytes_requested` and `bytes_used` return exactly to their values at the time of `ra_mark`. `peak_bytes_used` is unchanged.
- Rewinding to `m` invalidates every marker taken after `m`. Marker `m` itself stays valid, so rewinding to it again is allowed.
- Rewinding past levels is allowed: with markers `m0 … m9`, `ra_rewind(m3)` directly is valid.
- Allocations made before `m` stay valid and keep their contents.
- Chunks obtained after `m` must be kept for reuse or released. They must not leak: `bytes_reserved` must stay bounded across repeated mark/grow/rewind cycles (T11).
- These invalidate all markers: `ra_reset`, `ra_epoch_advance`, `ra_destroy`. Using an invalid marker is undefined behaviour.

---

## 8. `ra_free` and reuse (`RA_CAP_FREE`)

- After freeing K blocks of size S (S ≤ 1024), allocating K new blocks of size S with the same or a smaller alignment must not increase `bytes_used` by more than 10% of K × S (T15).
- A reused block must satisfy the alignment of the **new** request.
- The allocator must never hand out memory that overlaps a live allocation. In particular, after `ra_rewind` or `ra_reset`, free-list entries pointing into released memory must be discarded or rebuilt (T16). The simplest correct approach is to clear the free lists on rewind and reset.

---

## 9. Epochs (`RA_CAP_EPOCHS`)

- **Enabled** when the capability is claimed **and** `cfg.epochs = N ≥ 2`.
- Memory allocated in an epoch stays valid through the next N − 1 calls to `ra_epoch_advance`. The N-th call releases it, and its slot is reused.
- `bytes_requested` and `bytes_used` are sums over the live epochs.
- Markers apply within the current epoch. `ra_epoch_advance` invalidates all markers.
- `ra_reset` releases all epochs. Allocations made after a reset start a fresh epoch, with the full N − 1 advance lifetime.
- **Disabled** (capability not claimed, or `epochs ≤ 1`): `ra_epoch_advance` is a no-op. It changes no data and no accounting.

---

## 10. Hot-path hygiene and pre-faulting

**Hygiene (mandatory, T21).** After `ra_warmup`, and while `bytes_used ≤ capacity`, the following calls must make **zero** `malloc`-family calls (malloc, calloc, realloc, memalign, aligned_alloc, posix_memalign, valloc, `operator new`) and **zero** memory system calls (mmap, munmap, mremap, madvise, mprotect, mlock, munlock, brk, sbrk):
- `ra_alloc`
- `ra_alloc_ex` with `NONE`/`0`
- `ra_mark`
- `ra_rewind`
- `ra_reset`
- `ra_get_stats`

This also applies after a `ra_reset`.

**Pre-faulting (T22, only when `RA_CAP_PREFAULT` is claimed).** With `RA_CFG_PREFAULT`, after `ra_warmup`, writing to fresh allocations within `capacity` must cause no page faults (the harness tolerates 16). Pages must be **write**-touched or mapped with `MAP_POPULATE` on a writable mapping. Reading alone maps the shared zero page, and the first write still faults.

---

## 11. Conformance tests

A submission is **conformant** when it builds and every test is PASS or SKIP in both the release build and the sanitizer build (AddressSanitizer and UndefinedBehaviorSanitizer). Only conformant submissions are ranked.

The official evaluation runs these same tests. Its random seeds may differ from the default, so check your allocator with several `--seed` values.

| ID | Name | What it checks |
|---|---|---|
| T01 | identity | API version, name format, capability bits |
| T02 | lifecycle | `NULL` and zero configs, invalid `max_capacity`, all flags and unknown bits, `ra_destroy(NULL)`, warmup is idempotent and preserves data and accounting |
| T03 | alignment | Every alignment 0–4096 × 16 sizes, through `ra_alloc` and `ra_alloc_ex` with each hint |
| T04 | invalid_args | Non-power-of-two and too-large alignments, sizes near `SIZE_MAX`, requests above `max_capacity`; failures leave accounting unchanged |
| T05 | zero_size | Zero-size requests return aligned, non-NULL pointers and add 0 to `bytes_requested` |
| T06 | integrity_overlap | 100k random allocations with growth: contents intact and no overlap |
| T07 | growth_large | 32 MiB of growth from a 64 KiB capacity; single 8 MiB and 48 MiB requests |
| T08 | max_capacity | Limit respected, ≥ 90% usable before `NULL`, region usable after `NULL`, reset restores space |
| T09 | markers_basic | Exact restore of accounting, rewinding twice to one marker, no overlap after rewind, peak preserved |
| T10 | markers_nested | 64 nested levels, unwinding one at a time and skipping levels, with mixed hints |
| T11 | markers_reuse | 10k mark/alloc/rewind cycles under `max_capacity`; no chunk leaks across growth |
| T12 | reset | 1000 reset cycles under `max_capacity`; `bytes_reserved` bounded; marker after reset |
| T13 | stats_exact | `bytes_requested` exact over 50k mixed operations, including failed calls |
| T14 | alloc_ex | `NONE`/`0` equivalent to `ra_alloc`, unknown hints accepted, rewind and reset across sub-regions |
| T15 | free | `ra_free` is harmless; with `RA_CAP_FREE`, reuse ≥ 90% and alignment honoured on reuse |
| T16 | free_rewind | `RA_CAP_FREE` only: no double hand-out after free + rewind or reset |
| T17 | epochs | `RA_CAP_EPOCHS`: N-epoch lifetime, per-slot limits, exact totals, markers inside an epoch; otherwise checks the no-op behaviour |
| T18 | multi_region | 8 regions with different configs interleaved, one destroyed and one reset midway |
| T19 | threads | 4 threads, each with its own region, at the same time |
| T20 | fuzz | 80k random operations checked against a model of the expected behaviour, including epochs, frees and markers |
| T21 | hygiene | §10 hygiene rule (release build only) |
| T22 | prefault | §10 pre-fault rule (release build, `RA_CAP_PREFAULT` only) |
| T23 | leaks | 300 create/use/destroy cycles: mapped bytes and heap blocks do not grow |

---

## 12. Submission format

```
<enrollment_no>/
├── CMakeLists.txt   # STATIC library target named exactly "region_alloc"
├── src/ ...
├── README.md        # build notes and the capabilities you claim
├── DESIGN.md        # design and trade-offs
└── ai_logs/         # AI usage statement and chat histories (see the problem statement)
```

- Include the header through `RA_INCLUDE_DIR`, which the harness passes to CMake:
  `target_include_directories(region_alloc PRIVATE ${RA_INCLUDE_DIR})`
- Your CMake must respect `CMAKE_C_FLAGS` and `CMAKE_CXX_FLAGS`, because the harness injects sanitizer flags through them. Do not hard-code `-O3` in a way that overrides them; set optimisation through your own target options if needed.
- C (C11+), C++ (C++17+) and Rust (`crate-type = ["staticlib"]`, wrapped in CMake so that the target produces `libregion_alloc.a`) are all accepted.
- Platform: the final evaluation runs on **Linux x86-64**; your code must build there with clang ≥ 14 and gcc ≥ 11. You may develop and test on Linux arm64 (for example Docker or a virtual machine on an Apple silicon Mac), but avoid x86-only code without a fallback (such as `_mm_prefetch` or `rdtsc`; use `__builtin_prefetch` instead), and confirm x86-64 conformance with the GitHub Actions workflow (§13.3).

## 13. Local tools

### 13.1 Conformance

```bash
conformance/run_conformance.sh path/to/your_submission
conformance/run_conformance.sh path/to/your_submission -- --only T09,T10 --seed 42
```

The script builds your library in a release build and in a sanitizer build, runs every test in both, and ends with `RESULT: CONFORMANT` or `RESULT: NOT CONFORMANT`.

Options after `--` go to the test binary:

| Option | Effect |
|---|---|
| `--only T09,T10` | Run only the listed tests |
| `--seed N` | Use a different random seed |
| `--no-fork` | Run tests in one process, which makes debugging in gdb easier |
| `--list` | List the tests |

The script prefers clang and falls back to gcc if clang's sanitizer runtime is not installed. Set `CC` and `CXX` to choose compilers yourself.

### 13.2 Benchmarking

The drive includes a benchmarking framework, but no benchmark workloads. The official benchmarks are not published; write your own to guide your design.

A benchmark case is a function written with the `RB_CASE` macro in any `.c` or `.cpp` file. Inside a case, use:
- `rb_begin(ctx)` and `rb_end(ctx, ops)` to measure a block of work. This reports time per operation, hardware counters per operation (cycles, instructions, L1D, LLC and dTLB misses), page faults and, optionally, `malloc` and system-call counts.
- `RB_TIME(ctx, statement)` to time a single operation. This reports a latency distribution (mean, p50, p90, p99, p99.9 and max), with timer overhead subtracted.
- `rb_param(ctx, "key", default)` to read values passed on the command line.

`bench/ra_bench.h` documents the full interface.

```bash
bench/run_bench.sh path/to/your_submission my_cases.c [more_cases.cpp ...] -- [options]
```

| Option | Effect |
|---|---|
| `--reps N` | Measured runs per case (default 10) |
| `--warmup N` | Unmeasured runs per case before measuring (default 1) |
| `--only a,b` | Run only the listed cases |
| `--cpu N` | Pin the process to CPU N |
| `--param key=value` | Pass a value to the cases |
| `--csv FILE` | Append results to a CSV file |
| `--list` | List the registered cases |

| Environment variable | Effect |
|---|---|
| `RB_LTO=1` | Link-time optimisation across your library and the cases (clang and lld), so the fast path can be inlined as it would be in a real program |
| `RB_HOOKS=1` | Count `malloc`-family calls and memory system calls inside measured blocks |
| `RB_FLAGS` | Extra compiler flags |

Hardware counters need access to perf events. If they show `n/a`, run `sudo sysctl kernel.perf_event_paranoid=1`, or use a machine where perf events are allowed.

The framework runs on Linux x86-64 and Linux arm64. On arm64 the timer usually ticks at a low fixed rate (24 MHz on Apple silicon, about 42 ns per tick), so `RB_TIME` cannot measure single fast operations there; use `rb_begin`/`rb_end` blocks instead. Numbers from arm64, virtual machines or emulation are only useful for comparing your own versions with each other.

### 13.3 Conformance on GitHub Actions

`ci/conformance.yml` runs the conformance tests on GitHub's Linux machines every time you push, so you can check the official x86-64 result from any operating system.

1. Copy the drive's `include/` and `conformance/` folders into your repository inside a folder named `arenix/`.
2. Copy `ci/conformance.yml` to `.github/workflows/conformance.yml` in your repository.
3. Commit and push.

Each commit then shows a tick or a cross. The full output is in the repository's **Actions** tab, with a short summary at the top of each run.

The workflow runs on x86-64, the same architecture as the final evaluation, so its result is the official conformance result.

GitHub's machines are shared virtual machines, so use the workflow for correctness, not for timing.

---

## 14. Usage examples

These examples show how a program uses the API. They work with any conforming allocator. Error checks on `ra_create` and `ra_alloc` are left out for brevity; real code should handle `NULL`.

### 14.1 Per-request memory with reset

Everything a request needs comes from one region, which is reset in O(1) when the request is done.

```c
void serve_requests(int n) {
    ra_config_t cfg = {0};
    cfg.capacity = 8u << 20;                 /* 8 MiB per request                */
    cfg.flags    = RA_CFG_PREFAULT;          /* no page faults while serving     */
    ra_region_t* arena = ra_create(&cfg);
    ra_warmup(arena);                        /* before the latency-critical loop */

    for (int i = 0; i < n; i++) {
        request_t* req = ra_alloc(arena, sizeof(request_t), _Alignof(request_t));
        char* buf = ra_alloc(arena, 4096, 64);
        snprintf(buf, 4096, "request %d", i);
        handle(req);
        ra_reset(arena);                     /* all of this request's memory freed */
    }
    ra_destroy(arena);
}
```

### 14.2 Scratch memory with mark and rewind

A function borrows temporary memory and gives it back on return, without disturbing anything allocated earlier.

```c
size_t count_words(ra_region_t* r, const char* line) {
    ra_marker_t m = ra_mark(r);              /* bookmark */
    size_t n = strlen(line);
    token_t* toks = ra_alloc(r, n * sizeof(token_t), _Alignof(token_t));
    size_t count = 0;
    for (size_t i = 0; i < n; i++)
        if (line[i] != ' ' && (i == 0 || line[i - 1] == ' ')) toks[count++].text = &line[i];
    ra_rewind(r, m);                         /* scratch released; older data untouched */
    return count;
}
```

### 14.3 Placement hints in an order book

Frequently read orders go to the hot area, grouped with their price level. Rarely read audit records go to the cold area.

```c
order_t* add_order(ra_region_t* r, level_t* level, uint64_t id, uint32_t qty) {
    ra_request_t hot = { .size = sizeof(order_t), .align = 64,
                         .hint = RA_HINT_HOT, .group = (uint32_t)level->price };
    order_t* o = ra_alloc_ex(r, &hot);       /* near its price level, in the hot area */

    ra_request_t cold = { .size = sizeof(audit_t), .align = 8, .hint = RA_HINT_COLD };
    audit_t* a = ra_alloc_ex(r, &cold);      /* rarely read: kept out of the hot area */

    o->id = id; o->price = level->price; o->qty = qty;
    o->next = level->head;
    level->head = o;
    return o;
}
```

On an allocator without `RA_CAP_HINTS` or `RA_CAP_GROUPS`, the same code works; the hints are ignored.

### 14.4 Streaming with epochs

Each batch lives for a fixed number of epochs and is then recycled automatically. Requires `RA_CAP_EPOCHS`.

```c
void stream(int batches) {
    ra_config_t cfg = {0};
    cfg.capacity = 1u << 20;                 /* per epoch slot                          */
    cfg.epochs   = 3;                        /* current batch + the 2 before it valid   */
    ra_region_t* r = ra_create(&cfg);

    for (int b = 0; b < batches; b++) {
        sample_t* batch = ra_alloc(r, 1000 * sizeof(sample_t), _Alignof(sample_t));
        read_batch(batch, 1000);             /* batches b-1 and b-2 are still readable  */
        ra_epoch_advance(r);                 /* batch b-2 is released by this advance   */
    }
    ra_destroy(r);
}
```

### 14.5 A bounded region and its statistics

`max_capacity` caps memory use; the allocator returns `NULL` instead of growing past it.

```c
ra_config_t cfg = {0};
cfg.capacity     = 1u << 20;
cfg.max_capacity = 4u << 20;                 /* never use more than 4 MiB */
ra_region_t* r = ra_create(&cfg);

while (ra_alloc(r, 512, 16) != NULL) { }    /* fill until the limit */

ra_stats_t st;
ra_get_stats(r, &st);
printf("requested %llu B, used %llu B (padding %llu B), peak %llu B\n",
       (unsigned long long)st.bytes_requested, (unsigned long long)st.bytes_used,
       (unsigned long long)(st.bytes_used - st.bytes_requested),
       (unsigned long long)st.peak_bytes_used);
ra_destroy(r);
```

### 14.6 Freeing a single block

Useful for objects whose lifetime ends early. Pass the size originally requested.

```c
conn_t* c = ra_alloc(r, sizeof(conn_t), _Alignof(conn_t));
/* ... the connection closes early ... */
ra_free(r, c, sizeof(conn_t));
conn_t* c2 = ra_alloc(r, sizeof(conn_t), _Alignof(conn_t));   /* may reuse c's memory */
```

With `RA_CAP_FREE` the block can be reused; without it, `ra_free` does nothing and the memory returns at the next rewind or reset.

### 14.7 Checking what an allocator supports

```c
uint32_t caps = ra_capabilities();
printf("%s (API v%u): free-list reuse %s, epochs %s\n", ra_name(), ra_api_version(),
       (caps & RA_CAP_FREE) ? "yes" : "no", (caps & RA_CAP_EPOCHS) ? "yes" : "no");
```
