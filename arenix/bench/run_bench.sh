#!/usr/bin/env bash
# run_bench.sh - build your allocator with your own benchmark cases and run them.
#
#   bench/run_bench.sh <submission_dir> <case_file.c|.cpp>... [-- <bench options>]
#
# <submission_dir>  folder with your CMakeLists.txt (STATIC target "region_alloc")
# <case_file>   one or more source files containing RB_CASE(...) blocks
#               (see bench/ra_bench.h)
#
# Bench options (after "--"):
#   --list                 list registered cases
#   --only a,b             run only the named cases
#   --reps N               measured runs per case (default 10)
#   --warmup N             unmeasured runs per case before measuring (default 1)
#   --cpu N                pin the process to CPU N
#   --param key=value      value readable in a case with rb_param()
#   --csv FILE             append results to FILE
#
# Environment:
#   CC / CXX     compilers (default clang/clang++ if present, else gcc/g++)
#   RB_LTO=1     link-time optimisation across your library and the cases
#                (clang + lld), so ra_alloc can be inlined into the case code
#   RB_HOOKS=1   count malloc-family calls and memory syscalls inside
#                rb_begin/rb_end blocks (adds a little overhead to malloc)
#   RB_FLAGS     extra compiler flags for everything
#   WORK_DIR     build output (default ./bench_build)
#
# Hardware counters need perf events; if they show "n/a", try
#   sudo sysctl kernel.perf_event_paranoid=1
set -uo pipefail

KIT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TEAM_DIR="${1:?usage: run_bench.sh <submission_dir> <case_file>... [-- <bench options>]}"
shift
CASES=()
while [[ $# -gt 0 && "$1" != "--" ]]; do CASES+=("$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"); shift; done
[[ "${1:-}" == "--" ]] && shift
ARGS=("$@")
[[ ${#CASES[@]} -gt 0 ]] || { echo "error: give at least one case file"; exit 2; }
[[ -f "$TEAM_DIR/CMakeLists.txt" ]] || { echo "error: $TEAM_DIR/CMakeLists.txt not found"; exit 2; }
TEAM_DIR="$(cd "$TEAM_DIR" && pwd)"
WORK="${WORK_DIR:-$PWD/bench_build}"
mkdir -p "$WORK"
WORK="$(cd "$WORK" && pwd)/$(basename "$TEAM_DIR")"
mkdir -p "$WORK"

if [[ -z "${CC:-}" ]]; then
  if command -v clang >/dev/null 2>&1; then CC=clang; CXX="${CXX:-clang++}"; else CC=gcc; CXX="${CXX:-g++}"; fi
fi
CXX="${CXX:-c++}"
JOBS="$(nproc 2>/dev/null || echo 2)"

FLAGS="-O3 -march=native -g ${RB_FLAGS:-}"
LDFLAGS=""
if [[ "${RB_LTO:-0}" == "1" ]]; then
  [[ "$CC" == *clang* ]] || { echo "error: RB_LTO=1 needs clang (set CC=clang CXX=clang++)"; exit 2; }
  FLAGS="$FLAGS -flto=thin"
  LDFLAGS="-flto=thin -fuse-ld=lld"
fi

echo "building $(basename "$TEAM_DIR") with $CC ($FLAGS)"
if ! cmake -S "$TEAM_DIR" -B "$WORK/lib" -DCMAKE_BUILD_TYPE=Release \
      -DCMAKE_C_COMPILER="$CC" -DCMAKE_CXX_COMPILER="$CXX" \
      -DCMAKE_C_FLAGS="$FLAGS" -DCMAKE_CXX_FLAGS="$FLAGS" \
      -DCMAKE_C_FLAGS_RELEASE="" -DCMAKE_CXX_FLAGS_RELEASE="" \
      -DCMAKE_EXE_LINKER_FLAGS="$LDFLAGS" \
      -DRA_INCLUDE_DIR="$KIT/include" > "$WORK/build.log" 2>&1 \
   || ! cmake --build "$WORK/lib" -j "$JOBS" >> "$WORK/build.log" 2>&1; then
  echo "BUILD FAILED:"; tail -n 25 "$WORK/build.log"; exit 1
fi
lib="$(find "$WORK/lib" -name 'libregion_alloc.a' | head -n 1)"
[[ -n "$lib" ]] || { echo "no libregion_alloc.a produced"; exit 1; }

INC=(-I"$KIT/include" -I"$KIT/bench" -I"$KIT/conformance")
objs=()
$CC -std=c11 $FLAGS "${INC[@]}" -c "$KIT/bench/ra_bench.c" -o "$WORK/ra_bench.o" || exit 1
objs+=("$WORK/ra_bench.o")
if [[ "${RB_HOOKS:-0}" == "1" ]]; then
  $CC -std=c11 -O2 -DRA_HOOKS -I"$KIT/conformance" -c "$KIT/conformance/ra_hooks.c" -o "$WORK/ra_hooks.o" || exit 1
  objs+=("$WORK/ra_hooks.o")
fi
i=0
for src in "${CASES[@]}"; do
  out="$WORK/case_$i.o"; i=$((i + 1))
  case "$src" in
    *.c)   $CC -std=c11 $FLAGS "${INC[@]}" -c "$src" -o "$out" || exit 1 ;;
    *.cc|*.cpp|*.cxx) $CXX -std=c++17 $FLAGS "${INC[@]}" -c "$src" -o "$out" || exit 1 ;;
    *) echo "error: unknown source type: $src"; exit 2 ;;
  esac
  objs+=("$out")
done
$CXX $FLAGS $LDFLAGS -o "$WORK/bench" "${objs[@]}" "$lib" -lpthread -ldl -lm || { echo "LINK FAILED"; exit 1; }

"$WORK/bench" "${ARGS[@]}"
