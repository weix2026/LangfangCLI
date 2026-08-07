# langfang

[![License: Apache-2.0](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](LICENSE)

Rust-native high-concurrency runtime for the langfang strong/weak model pipeline.
This is an independent Rust implementation.

## Current native cut

- `rayon` parallel task execution with dependency-aware batches.
- Path-scope validation before dispatch, preventing unrelated tasks from
  entering a conflicting batch.
- SIMD-accelerated common-prefix checks on x86_64 SSE2, with scalar fallback.
- Process-compatible model boundary: configured command receives prompt on
  stdin and returns JSON on stdout, so existing GeekAI adapters can be reused.
- Native task-pack validation, gate execution, and JSONL ledger writing.
- CLI commands: `swarm`, `check`, `stats`, `bench-simd`.

## Build and run

```bash
cargo fmt
cargo test
cargo run -- --root .. check ../tasks/*.json
cargo run -- --root .. --concurrency 300 swarm ../tasks/*.json
cargo run -- --root .. bench-simd 10000000
```

Cargo now uses the official crates.io source because the configured rsproxy
mirror did not resolve dependencies. `cargo test` and `cargo build --release`
pass; the SIMD benchmark completes 1,000,000 prefix checks in about 1.9 ms on
the current machine.

## Performance boundary

SIMD is applied only to the measured path-prefix hot path. Model calls and
shell gates dominate wall time, so the large concurrency win comes from Rayon
batch scheduling and avoiding per-task Git worktrees. The next production step
is replacing shell gate execution with a sandboxed, structured gate runner and
adding a content-addressed hardlink/COW workspace layer; blindly adding SIMD
there would not improve end-to-end throughput.
