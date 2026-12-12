use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::NamedTempFile;
use tracing::{debug, info};
use wasmtime::Engine;
use wasmtime::component::Component;

use crate::cache::{DEFAULT_WORLD_NAME, cache_cwasm_path, compute_cache_key};
use crate::error::WasmError;

const NODE_BINARY: &str = "node";

#[derive(Debug, Clone)]
pub struct RuleCompilerConfig {
    pub wit_path: PathBuf,
    pub toolchain_script: PathBuf,
    pub sdk_path: Option<PathBuf>,
    pub cache_dir: PathBuf,
}

#[derive(Clone)]
pub struct CompiledRule {
    pub source_path: PathBuf,
    pub cwasm_path: Option<PathBuf>,
    pub component: Component,
}

fn target_fingerprint() -> String {
    format!(
        "{}-{}-wasmtime-51",
        std::env::consts::ARCH,
        std::env::consts::OS
    )
}

fn read_bytes(path: &Path) -> Result<Vec<u8>, WasmError> {
    fs::read(path).map_err(|source| WasmError::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn compile_ts_to_wasm(
    config: &RuleCompilerConfig,
    ts_path: &Path,
    wasm_out: &Path,
) -> Result<(), WasmError> {
    let output = Command::new(NODE_BINARY)
        .arg(&config.toolchain_script)
        .arg("--input")
        .arg(ts_path)
        .arg("--wit")
        .arg(&config.wit_path)
        .arg("--world")
        .arg(DEFAULT_WORLD_NAME)
        .arg("--output")
        .arg(wasm_out)
        .output()
        .map_err(|source| WasmError::Io {
            path: config.toolchain_script.clone(),
            source,
        })?;

    if !output.status.success() {
        return Err(WasmError::TsCompileFailed {
            path: ts_path.to_path_buf(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    Ok(())
}

fn write_cwasm_atomically(cwasm_path: &Path, bytes: &[u8]) -> Result<(), WasmError> {
    if let Some(parent) = cwasm_path.parent() {
        fs::create_dir_all(parent).map_err(|source| WasmError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let tmp_path = cwasm_path.with_extension("cwasm.tmp");
    fs::write(&tmp_path, bytes).map_err(|source| WasmError::Io {
        path: tmp_path.clone(),
        source,
    })?;
    fs::rename(&tmp_path, cwasm_path).map_err(|source| WasmError::Io {
        path: cwasm_path.to_path_buf(),
        source,
    })?;
    Ok(())
}

/// Compile or load a `.ts`, `.wasm`, or `.cwasm` rule into a ready-to-run `CompiledRule`.
pub fn load_or_compile_rule(
    engine: &Engine,
    config: &RuleCompilerConfig,
    rule_path: &Path,
) -> Result<CompiledRule, WasmError> {
    let ext = rule_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();

    match ext {
        "cwasm" => {
            debug!(path = %rule_path.display(), "loading precompiled .cwasm rule");
            // SAFETY: `.cwasm` files loaded here are produced by the matching Wasmtime engine.
            let component = unsafe { Component::deserialize_file(engine, rule_path)? };
            Ok(CompiledRule {
                source_path: rule_path.to_path_buf(),
                cwasm_path: Some(rule_path.to_path_buf()),
                component,
            })
        }
        "wasm" => {
            let wasm_bytes = read_bytes(rule_path)?;
            let wit_bytes = read_bytes(&config.wit_path)?;
            let key = compute_cache_key(&wasm_bytes, &wit_bytes, &[], &target_fingerprint());
            let cwasm_path = cache_cwasm_path(&config.cache_dir, &key);
            if !cwasm_path.exists() {
                info!(rule = %rule_path.display(), "precompiling .wasm to .cwasm");
                let cwasm_bytes = engine.precompile_component(&wasm_bytes)?;
                write_cwasm_atomically(&cwasm_path, &cwasm_bytes)?;
            }
            // SAFETY: `.cwasm` was just produced or cached by this engine with matching fingerprint.
            let component = unsafe { Component::deserialize_file(engine, &cwasm_path)? };
            Ok(CompiledRule {
                source_path: rule_path.to_path_buf(),
                cwasm_path: Some(cwasm_path),
                component,
            })
        }
        "ts" => {
            let ts_bytes = read_bytes(rule_path)?;
            let wit_bytes = read_bytes(&config.wit_path)?;
            let sdk_bytes = config
                .sdk_path
                .as_ref()
                .filter(|p| p.exists())
                .map(|p| read_bytes(p))
                .transpose()?;
            let extra: Vec<&[u8]> = sdk_bytes.iter().map(|b| b.as_slice()).collect();
            let key = compute_cache_key(&ts_bytes, &wit_bytes, &extra, &target_fingerprint());
            let cwasm_path = cache_cwasm_path(&config.cache_dir, &key);

            if cwasm_path.exists() {
                debug!(rule = %rule_path.display(), cache = %cwasm_path.display(), "using cached .cwasm");
            } else {
                info!(rule = %rule_path.display(), "compiling .ts rule to .wasm and .cwasm");
                let tmp_wasm = NamedTempFile::new().map_err(|source| WasmError::Io {
                    path: rule_path.to_path_buf(),
                    source,
                })?;
                compile_ts_to_wasm(config, rule_path, tmp_wasm.path())?;
                let wasm_bytes = read_bytes(tmp_wasm.path())?;
                let cwasm_bytes = engine.precompile_component(&wasm_bytes)?;
                write_cwasm_atomically(&cwasm_path, &cwasm_bytes)?;
            }

            // SAFETY: `.cwasm` was produced by this engine with matching target & version fingerprint.
            let component = unsafe { Component::deserialize_file(engine, &cwasm_path)? };
            Ok(CompiledRule {
                source_path: rule_path.to_path_buf(),
                cwasm_path: Some(cwasm_path),
                component,
            })
        }
        _ => Err(WasmError::UnsupportedRuleFormat(rule_path.to_path_buf())),
    }
}
