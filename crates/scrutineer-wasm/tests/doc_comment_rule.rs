use std::path::PathBuf;
use std::sync::Arc;

use scrutineer_core::{LanguageId, Severity, compute_file_diff};
use scrutineer_wasm::{RuleCompilerConfig, RuleEngine, load_or_compile_rule};
use tempfile::TempDir;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

#[test]
fn doc_comment_rule_compiles_to_cwasm_and_runs_across_languages() {
    let root = workspace_root();
    let cache_dir = TempDir::new().expect("temp cache dir");

    let engine = RuleEngine::new().expect("engine init");
    let config = RuleCompilerConfig {
        wit_path: root.join("wit/scrutineer.wit"),
        toolchain_script: root.join("toolchain/compile-rule.mjs"),
        sdk_path: Some(root.join("sdk/src/index.ts")),
        cache_dir: cache_dir.path().to_path_buf(),
    };

    let rule_path = root.join("rules/doc-comment-requires-code-change.ts");

    // First load compiles .ts -> .wasm -> .cwasm into cache.
    let compiled =
        load_or_compile_rule(engine.engine(), &config, &rule_path).expect("compile rule");
    let cwasm_path = compiled.cwasm_path.as_ref().expect("cwasm cached");
    assert!(cwasm_path.exists());

    // Second load hits the .cwasm cache directly.
    let cached =
        load_or_compile_rule(engine.engine(), &config, &rule_path).expect("load cached rule");
    assert_eq!(cached.cwasm_path.as_deref(), Some(cwasm_path.as_path()));

    let meta = engine.rule_meta(&cached).expect("rule meta");
    assert_eq!(meta.id, "doc-comment-requires-code-change");
    assert!(meta.languages.is_none());

    // 1. Rust: `add` changed doc comment only (flag), `subtract` changed doc + body (allow).
    let rust_before = r#"
/// Computes the sum of two integers.
pub fn add(a: i32, b: i32) -> i32 {
    a + b
}

/// Computes the difference of two integers.
pub fn subtract(a: i32, b: i32) -> i32 {
    a - b
}
"#;
    let rust_after = r#"
/// Computes the sum of two 32-bit integers quickly.
pub fn add(a: i32, b: i32) -> i32 {
    a + b
}

/// Computes the saturating difference of two integers.
pub fn subtract(a: i32, b: i32) -> i32 {
    a.saturating_sub(b)
}
"#;
    let rust_diff = Arc::new(
        compute_file_diff(
            "math.rs".into(),
            LanguageId::Rust,
            Some(rust_before.into()),
            Some(rust_after.into()),
        )
        .expect("rust diff"),
    );
    let rust_findings = engine.run_rule(&cached, rust_diff).expect("run rust");
    assert_eq!(rust_findings.len(), 1);
    assert_eq!(rust_findings[0].rule_id, "doc-comment-requires-code-change");
    assert_eq!(rust_findings[0].severity, Severity::Warning);
    assert!(rust_findings[0].message.contains("add"));

    // 2. TypeScript: doc comment changed only -> 1 finding.
    let ts_before = "/** Adds two numbers. */\nexport function add(a: number, b: number): number { return a + b; }\n";
    let ts_after = "/** Adds two numbers together. */\nexport function add(a: number, b: number): number { return a + b; }\n";
    let ts_diff = Arc::new(
        compute_file_diff(
            "math.ts".into(),
            LanguageId::TypeScript,
            Some(ts_before.into()),
            Some(ts_after.into()),
        )
        .expect("ts diff"),
    );
    let ts_findings = engine.run_rule(&cached, ts_diff).expect("run ts");
    assert_eq!(ts_findings.len(), 1);
    assert!(ts_findings[0].message.contains("add"));

    // 3. Python: docstring changed only -> 1 finding.
    let py_before =
        "def add(a: int, b: int) -> int:\n    \"\"\"Return sum.\"\"\"\n    return a + b\n";
    let py_after =
        "def add(a: int, b: int) -> int:\n    \"\"\"Return total sum.\"\"\"\n    return a + b\n";
    let py_diff = Arc::new(
        compute_file_diff(
            "math.py".into(),
            LanguageId::Python,
            Some(py_before.into()),
            Some(py_after.into()),
        )
        .expect("py diff"),
    );
    let py_findings = engine.run_rule(&cached, py_diff).expect("run py");
    assert_eq!(py_findings.len(), 1);
    assert!(py_findings[0].message.contains("add"));

    // 4. Python: docstring AND code changed -> 0 findings.
    let py_code_changed =
        "def add(a: int, b: int) -> int:\n    \"\"\"Return product.\"\"\"\n    return a * b\n";
    let py_clean_diff = Arc::new(
        compute_file_diff(
            "math.py".into(),
            LanguageId::Python,
            Some(py_before.into()),
            Some(py_code_changed.into()),
        )
        .expect("py clean diff"),
    );
    let py_clean_findings = engine
        .run_rule(&cached, py_clean_diff)
        .expect("run py clean");
    assert!(py_clean_findings.is_empty());
}
