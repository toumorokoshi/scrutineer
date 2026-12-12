# Scrutineer Architecture Specification

## Overview

Scrutineer is a static analysis engine for code review diffs built on:

- **Rust Core (`scrutineer-core`)**: Parses `before` and `after` source files with `tree-sitter`, extracts a language-agnostic semantic model using declarative `.scm` query profiles, and computes structural AST diffs.
- **WebAssembly Component Host (`scrutineer-wasm`)**: Runs sandboxed rules compiled to WebAssembly Components (`.wasm`) and AOT-compiled to `.cwasm` using `wasmtime` and WIT (WebAssembly Interface Types).
- **CLI (`scrutineer-cli`)**: Accepts either a `git` diff (`base..head`) or explicit `before`/`after` file pairs, compiles `.ts` rule files into cached `.cwasm` artifacts (one component per `.ts` file), runs them against changed files, and logs findings.

## Key Design Decisions

1. **One `.wasm`/`.cwasm` per `.ts` rule**: Each TypeScript rule is compiled independently into a WebAssembly Component (`.wasm`) and precompiled to native machine code (`.cwasm`) stored in a content-addressed cache keyed by source hash, WIT hash, Wasmtime version, and target triple.
2. **Language-agnostic rules via declarative profiles**: Each language grammar in `scrutineer-core` provides a `.scm` query file and a small profile struct (`comment_kinds`, `doc_style`). Rules operate on canonical `symbol-diff` objects (`function`, `method`, `type-def`, `variable`, `import-decl`) rather than language-specific tree-sitter node kinds, while still having `raw-node()` as an escape hatch.
3. **WIT Resources for lazy AST traversal**: `ast::node`, `semantic::symbol`, and `diff::file-diff` are WIT resources backed by in-memory Rust arenas so syntax trees are never eagerly serialized across the WASM boundary.
4. **Functional core, imperative shell**: All AST parsing, structural comparison, and rule evaluation are pure functions over data structures. Filesystem, git, subprocess compilation, and logging live in thin I/O wrappers.
5. **Dual diff inputs**: Both `git` ref ranges (`--git base..head`) and explicit file pairs (`--before <path> --after <path>`) are supported.

## Workspace Layout

- `wit/scrutineer.wit`: Canonical Component Model interface definitions.
- `crates/scrutineer-core`: Tree-sitter parsing, language profiles, structural AST equality, semantic symbol extraction & diffing.
- `crates/scrutineer-wasm`: Wasmtime component host, WIT resource tables, TypeScript → `.wasm` → `.cwasm` compiler and cache.
- `crates/scrutineer-cli`: CLI binary using `clap` and `tracing`.
- `toolchain/`: Node tooling (`esbuild`, `@bytecodealliance/componentize-js`, `typescript`) invoked on `.cwasm` cache misses.
- `sdk/`: TypeScript types and pure functional helper library (`@scrutineer/sdk`).
- `rules/`: Built-in and user static analysis rules in TypeScript.
- `examples/`: Example before/after diffs for testing and demonstration.
