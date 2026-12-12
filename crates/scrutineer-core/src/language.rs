use std::path::Path;

use crate::error::CoreError;

const RUST_SYMBOLS_QUERY: &str = include_str!("../languages/rust/symbols.scm");
const TYPESCRIPT_SYMBOLS_QUERY: &str = include_str!("../languages/typescript/symbols.scm");
const PYTHON_SYMBOLS_QUERY: &str = include_str!("../languages/python/symbols.scm");

const RUST_COMMENT_KINDS: &[&str] = &["line_comment", "block_comment"];
const TYPESCRIPT_COMMENT_KINDS: &[&str] = &["comment"];
const PYTHON_COMMENT_KINDS: &[&str] = &["comment"];

const RUST_CONTAINER_KINDS: &[&str] = &["impl_item", "trait_item", "mod_item"];
const TYPESCRIPT_CONTAINER_KINDS: &[&str] = &["class_declaration", "module"];
const PYTHON_CONTAINER_KINDS: &[&str] = &["class_definition"];

const RUST_SKIP_SIBLING_KINDS: &[&str] = &["attribute_item"];
const TYPESCRIPT_SKIP_SIBLING_KINDS: &[&str] = &["decorator"];
const PYTHON_SKIP_SIBLING_KINDS: &[&str] = &["decorator"];

const RUST_WRAPPER_KINDS: &[&str] = &[];
const TYPESCRIPT_WRAPPER_KINDS: &[&str] = &["export_statement"];
const PYTHON_WRAPPER_KINDS: &[&str] = &["decorated_definition"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LanguageId {
    Rust,
    TypeScript,
    Python,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocStyle {
    /// Comments immediately preceding the declaration (e.g. `///`, `/** ... */`).
    LeadingSiblings,
    /// First string literal statement inside the function/class body (Python docstrings).
    FirstBodyString,
}

#[derive(Debug, Clone)]
pub struct LanguageProfile {
    pub id: LanguageId,
    pub name: &'static str,
    pub ts_language: tree_sitter::Language,
    pub symbols_query: &'static str,
    pub comment_kinds: &'static [&'static str],
    pub container_kinds: &'static [&'static str],
    pub skip_sibling_kinds: &'static [&'static str],
    pub wrapper_kinds: &'static [&'static str],
    pub doc_style: DocStyle,
}

impl LanguageId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::TypeScript => "typescript",
            Self::Python => "python",
        }
    }

    pub fn from_name(name: &str) -> Result<Self, CoreError> {
        match name.to_ascii_lowercase().as_str() {
            "rust" | "rs" => Ok(Self::Rust),
            "typescript" | "ts" | "tsx" => Ok(Self::TypeScript),
            "python" | "py" => Ok(Self::Python),
            other => Err(CoreError::UnsupportedLanguage(other.to_string())),
        }
    }

    pub fn from_path(path: &Path) -> Result<Self, CoreError> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .ok_or_else(|| CoreError::UnsupportedLanguage(path.display().to_string()))?;
        Self::from_name(ext)
    }

    pub fn profile(self) -> LanguageProfile {
        match self {
            Self::Rust => LanguageProfile {
                id: Self::Rust,
                name: "rust",
                ts_language: tree_sitter_rust::LANGUAGE.into(),
                symbols_query: RUST_SYMBOLS_QUERY,
                comment_kinds: RUST_COMMENT_KINDS,
                container_kinds: RUST_CONTAINER_KINDS,
                skip_sibling_kinds: RUST_SKIP_SIBLING_KINDS,
                wrapper_kinds: RUST_WRAPPER_KINDS,
                doc_style: DocStyle::LeadingSiblings,
            },
            Self::TypeScript => LanguageProfile {
                id: Self::TypeScript,
                name: "typescript",
                ts_language: tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                symbols_query: TYPESCRIPT_SYMBOLS_QUERY,
                comment_kinds: TYPESCRIPT_COMMENT_KINDS,
                container_kinds: TYPESCRIPT_CONTAINER_KINDS,
                skip_sibling_kinds: TYPESCRIPT_SKIP_SIBLING_KINDS,
                wrapper_kinds: TYPESCRIPT_WRAPPER_KINDS,
                doc_style: DocStyle::LeadingSiblings,
            },
            Self::Python => LanguageProfile {
                id: Self::Python,
                name: "python",
                ts_language: tree_sitter_python::LANGUAGE.into(),
                symbols_query: PYTHON_SYMBOLS_QUERY,
                comment_kinds: PYTHON_COMMENT_KINDS,
                container_kinds: PYTHON_CONTAINER_KINDS,
                skip_sibling_kinds: PYTHON_SKIP_SIBLING_KINDS,
                wrapper_kinds: PYTHON_WRAPPER_KINDS,
                doc_style: DocStyle::FirstBodyString,
            },
        }
    }
}
