# Design Decision Log

## 2026-12-12: Initial Architecture — Rust + Tree-sitter + WIT Components + `.cwasm`

- **WIT Resources for Lazy AST Access**: Chose WebAssembly Component Model (`wit/scrutineer.wit`) with `resource` handles (`ast::node`, `semantic::symbol`, `diff::file-diff`) backed by in-memory Rust arenas in `wasmtime`, avoiding eager serialization of full syntax trees across the WASM boundary.
- **Language-Agnostic Rules via Declarative `.scm` Profiles**: Normalized language-specific syntax into a canonical `semantic::symbol-diff` model in `scrutineer-core` using per-language tree-sitter `.scm` queries and metadata (`comment_kinds`, `doc_style`, `wrapper_kinds`). Rules like `rules/doc-comment-requires-code-change.ts` work across Rust, TypeScript, and Python without language-specific branches, while retaining `raw-node()` as an escape hatch.
- **One `.wasm`/`.cwasm` per `.ts` Rule with Content-Addressed Caching**: Each `.ts` rule is bundled via `esbuild`, componentized via `@bytecodealliance/componentize-js` with all WASI features disabled (guaranteeing pure, sandboxed execution with zero WASI imports), and AOT-precompiled via Wasmtime into `.scrutineer/cache/<sha256>.cwasm`.
- **Dual Diff Inputs**: Supported both `--git <base>..<head>` and `--before <path> --after <path>` modes in `scrutineer-cli`.
- **Functional Core, Imperative Shell**: Kept tree-sitter parsing, structural AST comparison, symbol diffing, cache-key hashing, and git output parsing as pure functions over data structures, with I/O isolated to thin CLI/compiler wrappers.

## 2026-12-12: Portability, Clean JSON Output, and Merge-Base Semantics

- **CWD-Independent Asset Resolution**: Added `SCRUTINEER_HOME` env override, `--sdk` flag, and ordered fallback detection (CWD → executable ancestors → compile-time workspace root) so an installed `scrutineer` binary works from any directory without extra flags.
- **Clean JSON `stdout`**: Routed `tracing_subscriber` output to `stderr` and wrote raw JSON (`{ files_checked, rules_run, findings }`) directly to `stdout` when `--json` is passed so callers can parse output reliably and distinguish "0 findings on N files" from "0 supported files".
- **Three-Dot Merge-Base Diffing**: Distinguished `base..head` (two-dot) from `base...head` (three-dot) in `git_diff.rs`, resolving `git merge-base base head` for three-dot ranges so unrelated commits on `base` are excluded from PR reviews.
- **Release Install Recipe**: Added `just install` (`cargo install --path crates/scrutineer-cli && scrutineer compile`) to put an optimized binary on `PATH` with a prewarmed `.cwasm` cache.
