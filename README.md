# Arenix

A Cache-Aware Region Allocator in Rust.

ACM Student Chapter, IIT Roorkee.

## Overview

Arenix is a systems programming project focused on region-based memory allocation, memory reuse, cache locality, and allocation performance.

## Development Environment

- Rust
- Cargo
- CMake
- Git
- macOS ARM64

## Target Platform

Linux x86-64

## Build

```bash
cargo build --release
```

### CMake Build

```bash
cmake -S . -B build -DCMAKE_BUILD_TYPE=Release -DRA_INCLUDE_DIR="$PWD/arenix/include"
cmake --build build
```

## Current Status

- [x] Development environment setup
- [x] Official resource organization
- [x] Rust static library configuration
- [x] Initial CMake integration on macOS
- [ ] C API implementation
- [ ] Region allocator
- [ ] Memory alignment
- [ ] Chunk management
- [ ] Mark and rewind
- [ ] Statistics
- [ ] Linux conformance testing
- [ ] Performance benchmarking
- [ ] Cache-aware optimization

## Capabilities

No optional allocator capabilities are currently implemented.

## AI Usage

AI assistance is documented in the `ai_logs` directory.