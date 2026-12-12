use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum WasmError {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("unsupported rule extension: {0}")]
    UnsupportedRuleFormat(PathBuf),

    #[error("TypeScript rule compilation failed for {path}: {stderr}")]
    TsCompileFailed { path: PathBuf, stderr: String },

    #[error("wasmtime error: {0}")]
    Wasmtime(#[from] wasmtime::Error),
}
