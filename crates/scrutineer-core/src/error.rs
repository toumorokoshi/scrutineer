use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("unsupported language for path: {0}")]
    UnsupportedLanguage(String),

    #[error("failed to set tree-sitter language: {0}")]
    LanguageSetup(String),

    #[error("tree-sitter failed to parse source")]
    ParseFailed,

    #[error("invalid tree-sitter query: {0}")]
    InvalidQuery(String),
}
