pub mod ast;
pub mod error;
pub mod language;
pub mod semantic;
pub mod types;

pub use ast::{
    NodeRef, ParsedTree, QueryCaptureData, QueryMatchData, run_query, structural_equals,
};
pub use error::CoreError;
pub use language::{DocStyle, LanguageId, LanguageProfile};
pub use semantic::{
    ExtractedSymbol, FileDiffData, SymbolDiffData, compute_file_diff, extract_symbols,
    normalize_comment,
};
pub use types::{ChangeKind, CommentBlock, Finding, Point, RuleMeta, Severity, Span, SymbolKind};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_doc_comment_only_change_detected() {
        let before = r#"
/// Computes the sum of two numbers.
pub fn add(a: i32, b: i32) -> i32 {
    a + b
}
"#;
        let after = r#"
/// Computes the sum of two integers quickly.
pub fn add(a: i32, b: i32) -> i32 {
    a + b
}
"#;
        let diff = compute_file_diff(
            "math.rs".into(),
            LanguageId::Rust,
            Some(before.into()),
            Some(after.into()),
        )
        .expect("diff should succeed");

        assert_eq!(diff.symbol_diffs.len(), 1);
        let sym = &diff.symbol_diffs[0];
        assert_eq!(sym.kind, SymbolKind::Function);
        assert_eq!(sym.change, ChangeKind::Modified);
        assert!(sym.doc_changed);
        assert!(!sym.signature_changed);
        assert!(!sym.body_changed);
    }

    #[test]
    fn rust_doc_comment_and_body_change_detected() {
        let before = r#"
/// Computes the sum of two numbers.
pub fn add(a: i32, b: i32) -> i32 {
    a + b
}
"#;
        let after = r#"
/// Computes the saturating sum of two numbers.
pub fn add(a: i32, b: i32) -> i32 {
    a.saturating_add(b)
}
"#;
        let diff = compute_file_diff(
            "math.rs".into(),
            LanguageId::Rust,
            Some(before.into()),
            Some(after.into()),
        )
        .expect("diff should succeed");

        let sym = &diff.symbol_diffs[0];
        assert!(sym.doc_changed);
        assert!(!sym.signature_changed);
        assert!(sym.body_changed);
    }

    #[test]
    fn typescript_doc_comment_only_change_detected() {
        let before = r#"
/** Adds two numbers. */
export function add(a: number, b: number): number {
  return a + b;
}
"#;
        let after = r#"
/** Adds two numbers together. */
export function add(a: number, b: number): number {
  // inline comment should not count as a code change
  return a + b;
}
"#;
        let diff = compute_file_diff(
            "math.ts".into(),
            LanguageId::TypeScript,
            Some(before.into()),
            Some(after.into()),
        )
        .expect("diff should succeed");

        let sym = &diff.symbol_diffs[0];
        assert_eq!(sym.kind, SymbolKind::Function);
        assert_eq!(sym.change, ChangeKind::Modified);
        assert!(sym.doc_changed);
        assert!(!sym.signature_changed);
        assert!(!sym.body_changed);
    }

    #[test]
    fn python_docstring_only_change_detected() {
        let before = r#"
def add(a: int, b: int) -> int:
    """Add two numbers."""
    return a + b
"#;
        let after = r#"
def add(a: int, b: int) -> int:
    """Add two integers together."""
    return a + b
"#;
        let diff = compute_file_diff(
            "math.py".into(),
            LanguageId::Python,
            Some(before.into()),
            Some(after.into()),
        )
        .expect("diff should succeed");

        let sym = &diff.symbol_diffs[0];
        assert_eq!(sym.kind, SymbolKind::Function);
        assert_eq!(sym.change, ChangeKind::Modified);
        assert!(sym.doc_changed);
        assert!(!sym.signature_changed);
        assert!(!sym.body_changed);
    }

    #[test]
    fn python_docstring_and_code_change_detected() {
        let before = r#"
def add(a: int, b: int) -> int:
    """Add two numbers."""
    return a + b
"#;
        let after = r#"
def add(a: int, b: int) -> int:
    """Multiply two numbers."""
    return a * b
"#;
        let diff = compute_file_diff(
            "math.py".into(),
            LanguageId::Python,
            Some(before.into()),
            Some(after.into()),
        )
        .expect("diff should succeed");

        let sym = &diff.symbol_diffs[0];
        assert!(sym.doc_changed);
        assert!(sym.body_changed);
    }

    #[test]
    fn normalize_comment_strips_delimiters() {
        assert_eq!(normalize_comment("/// Hello\n/// World"), "Hello\nWorld");
        assert_eq!(normalize_comment("/**\n * Foo bar\n */"), "Foo bar");
        assert_eq!(normalize_comment("\"\"\"Python doc.\"\"\""), "Python doc.");
    }
}
