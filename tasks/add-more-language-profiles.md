# Add Additional Language Profiles

## Description
Currently `scrutineer-core` ships declarative `.scm` language profiles for Rust, TypeScript, and Python. Adding Go, Java, C++, and JavaScript will extend all language-agnostic rules automatically.

## Suggested Fix
Add `tree-sitter-go`, `tree-sitter-java`, and `tree-sitter-cpp` dependencies to `crates/scrutineer-core`, add corresponding `languages/<lang>/symbols.scm` files, and register them in `LanguageId::profile`.
