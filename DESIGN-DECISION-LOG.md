# Design Decision Log

## 2026-12-12: Initial Architecture — Rust + Tree-sitter + WIT Components + `.cwasm`

- **WIT Resources for Lazy AST Access**: Chose WebAssembly Component Model (`wit/scrutineer.wit`) with `resource` handles (`ast::node`, `semantic::symbol`, `diff::file-diff`) backed by in-memory Rust arenas in `wasmtime`, avoiding eager serialization of full syntax trees across the WASM boundary.
- **Language-Agnostic Rules via Declarative `.scm` Profiles**: Normalized language-specific syntax into a canonical `semantic::symbol-diff` model in `scrutineer-core` using per-language tree-sitter `.scm` queries and metadata (`comment_kinds`, `doc_style`, `wrapper_kinds`). Rules like `rules/doc-comment-requires-code-change.ts` work across Rust, TypeScript, and Python without language-specific branches, while retaining `raw-node()` as an escape hatch.
- **One `.wasm`/`.cwasm` per `.ts` Rule with Content-Addressed Caching**: Each `.ts` rule is bundled via `esbuild`, componentized via `@bytecodealliance/componentize-js` with all WASI features disabled (guaranteeing pure, sandboxed execution with zero WASI imports), and AOT-precompiled via Wasmtime into `.scrutineer/cache/<sha256>.cwasm`.
- **Dual Diff Inputs**: Supported both `--git <base>..<head>` and `--before <path> --after <path>` modes in `scrutineer-cli`.
- **Functional Core, Imperative Shell**: Kept tree-sitter parsing, structural AST comparison, symbol diffing, cache-key hashing, and git output parsing as pure functions over data structures, with I/O isolated to thin CLI/compiler wrappers.
