# Scrutineer

A static analysis engine for code review diffs powered by **Rust**, **tree-sitter**, and **WebAssembly Components (`.cwasm`)** with **TypeScript rules**.

## Architecture

- **`scrutineer-core`**: Parses `before` and `after` source trees with `tree-sitter` and normalizes them into a language-agnostic semantic model using declarative `.scm` query profiles (Rust, TypeScript, Python).
- **`scrutineer-wasm`**: Hosts rules via `wasmtime` and WebAssembly Interface Types (`wit/scrutineer.wit`), exposing AST and semantic diff objects lazily as WIT resources. Automatically compiles `.ts` rules → `.wasm` (via `esbuild` + `componentize-js` with all WASI features disabled for pure sandboxing) → native `.cwasm` stored in a content-addressed cache (`.scrutineer/cache/`).
- **`scrutineer-cli`**: CLI accepting either a git revision range (`--git base..head`) or explicit file pairs (`--before` / `--after`), evaluating rules in parallel with `rayon`.

See [specs/architecture.md](specs/architecture.md) for full details.

## Quickstart

1. Install the JS componentize toolchain (only needed on `.ts` rule cache misses):

```bash
just setup-toolchain
```

2. Run the built-in `doc-comment-requires-code-change` rule against the example diffs:

```bash
# Rust example (flags `add`, ignores `subtract` where code also changed)
cargo run -p scrutineer-cli -- check \
  --before examples/rust/before.rs \
  --after examples/rust/after.rs

# TypeScript example
cargo run -p scrutineer-cli -- check \
  --before examples/typescript/before.ts \
  --after examples/typescript/after.ts

# Python example
cargo run -p scrutineer-cli -- check \
  --before examples/python/before.py \
  --after examples/python/after.py

# Git diff range
cargo run -p scrutineer-cli -- check --git HEAD~1..HEAD
```

3. Precompile `.ts` rules into the `.cwasm` cache:

```bash
cargo run -p scrutineer-cli -- compile rules/
```

## Development

```bash
just build   # Build workspace
just test    # Run unit and integration tests
just lint    # Run rustfmt --check and clippy -D warnings
just fix     # Auto-format and auto-fix lints
```
