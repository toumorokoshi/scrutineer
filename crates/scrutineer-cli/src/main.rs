mod git_diff;
mod paths;

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use rayon::prelude::*;
use scrutineer_core::{Finding, LanguageId, compute_file_diff};
use scrutineer_wasm::{RuleCompilerConfig, RuleEngine, load_or_compile_rule};
use serde::Serialize;
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

use crate::git_diff::{FileDiffInput, load_git_diff_inputs};
use crate::paths::{detect_scrutineer_home, resolve_assets};

const SUPPORTED_RULE_EXTENSIONS: &[&str] = &["ts", "wasm", "cwasm"];

#[derive(Debug, Serialize)]
struct CheckReport {
    files_checked: usize,
    rules_run: Vec<String>,
    findings: Vec<Finding>,
}

#[derive(Debug, Parser)]
#[command(
    name = "scrutineer",
    about = "Static analysis rules for code review diffs"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Run rules against a git diff range or explicit before/after file pair.
    Check {
        /// Rule file or directory containing .ts/.wasm/.cwasm rules (defaults to <SCRUTINEER_HOME>/rules).
        #[arg(long = "rules")]
        rules: Vec<PathBuf>,

        /// Git revision range to inspect (e.g. HEAD~1..HEAD or main...HEAD).
        #[arg(long)]
        git: Option<String>,

        /// Repository directory when using --git.
        #[arg(long, default_value = ".")]
        repo: PathBuf,

        /// Path to the "before" version of a single file.
        #[arg(long)]
        before: Option<PathBuf>,

        /// Path to the "after" version of a single file.
        #[arg(long)]
        after: Option<PathBuf>,

        /// Logical file path override for --before/--after mode.
        #[arg(long)]
        path: Option<String>,

        /// Explicit language override (rust, typescript, python).
        #[arg(long)]
        language: Option<String>,

        /// Directory for cached .cwasm files (defaults to <SCRUTINEER_HOME>/.scrutineer/cache).
        #[arg(long)]
        cache_dir: Option<PathBuf>,

        /// Path to scrutineer.wit (defaults to <SCRUTINEER_HOME>/wit/scrutineer.wit).
        #[arg(long)]
        wit: Option<PathBuf>,

        /// Path to toolchain/compile-rule.mjs (defaults to <SCRUTINEER_HOME>/toolchain/compile-rule.mjs).
        #[arg(long)]
        toolchain: Option<PathBuf>,

        /// Path to SDK entrypoint for cache invalidation (defaults to <SCRUTINEER_HOME>/sdk/src/index.ts).
        #[arg(long)]
        sdk: Option<PathBuf>,

        /// Emit machine-parseable JSON report directly to stdout (logs go to stderr).
        #[arg(long)]
        json: bool,
    },

    /// Precompile TypeScript/WASM rules into the .cwasm cache.
    Compile {
        /// Rule files or directories to compile (defaults to <SCRUTINEER_HOME>/rules).
        rules: Vec<PathBuf>,

        /// Directory for cached .cwasm files (defaults to <SCRUTINEER_HOME>/.scrutineer/cache).
        #[arg(long)]
        cache_dir: Option<PathBuf>,

        /// Path to scrutineer.wit (defaults to <SCRUTINEER_HOME>/wit/scrutineer.wit).
        #[arg(long)]
        wit: Option<PathBuf>,

        /// Path to toolchain/compile-rule.mjs (defaults to <SCRUTINEER_HOME>/toolchain/compile-rule.mjs).
        #[arg(long)]
        toolchain: Option<PathBuf>,

        /// Path to SDK entrypoint for cache invalidation (defaults to <SCRUTINEER_HOME>/sdk/src/index.ts).
        #[arg(long)]
        sdk: Option<PathBuf>,
    },
}

fn init_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_writer(io::stderr)
        .init();
}

fn is_rule_file(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| SUPPORTED_RULE_EXTENSIONS.contains(&ext))
}

fn discover_rule_paths(inputs: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for input in inputs {
        if input.is_dir() {
            let mut entries: Vec<PathBuf> = fs::read_dir(input)
                .with_context(|| format!("failed to read rules directory {}", input.display()))?
                .filter_map(|e| e.ok().map(|entry| entry.path()))
                .filter(|p| is_rule_file(p))
                .collect();
            entries.sort();
            paths.extend(entries);
        } else if is_rule_file(input) {
            paths.push(input.clone());
        } else {
            bail!(
                "rule path does not exist or has unsupported extension: {}",
                input.display()
            );
        }
    }
    Ok(paths)
}

fn load_pair_diff_input(
    before: Option<PathBuf>,
    after: Option<PathBuf>,
    logical_path: Option<String>,
    language_override: Option<String>,
) -> Result<FileDiffInput> {
    let display_path = logical_path
        .or_else(|| after.as_ref().map(|p| p.display().to_string()))
        .or_else(|| before.as_ref().map(|p| p.display().to_string()))
        .context("either --before or --after must be provided")?;

    let language = match language_override {
        Some(lang) => LanguageId::from_name(&lang)?,
        None => {
            let probe = after
                .as_deref()
                .or(before.as_deref())
                .unwrap_or_else(|| Path::new(&display_path));
            LanguageId::from_path(probe)?
        }
    };

    let before_src = before
        .as_ref()
        .map(|p| fs::read_to_string(p).with_context(|| format!("failed to read {}", p.display())))
        .transpose()?;
    let after_src = after
        .as_ref()
        .map(|p| fs::read_to_string(p).with_context(|| format!("failed to read {}", p.display())))
        .transpose()?;

    Ok(FileDiffInput {
        path: display_path,
        language,
        before: before_src,
        after: after_src,
    })
}

fn output_report(report: &CheckReport, as_json: bool) -> Result<()> {
    if as_json {
        let mut stdout = io::stdout().lock();
        serde_json::to_writer_pretty(&mut stdout, report)?;
        writeln!(stdout)?;
        return Ok(());
    }

    if report.findings.is_empty() {
        info!(
            files_checked = report.files_checked,
            rules_run = report.rules_run.len(),
            "No issues found."
        );
        return Ok(());
    }

    for finding in &report.findings {
        let line = finding.span.start.row + 1;
        let col = finding.span.start.column + 1;
        warn!(
            rule = %finding.rule_id,
            file = %finding.file_path,
            line,
            col,
            "{}",
            finding.message
        );
    }
    Ok(())
}

fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    let home = detect_scrutineer_home();

    match cli.command {
        Commands::Compile {
            rules,
            cache_dir,
            wit,
            toolchain,
            sdk,
        } => {
            let assets = resolve_assets(&home, &rules, wit, toolchain, sdk, cache_dir);
            let engine = RuleEngine::new()?;
            let config = RuleCompilerConfig {
                wit_path: assets.wit,
                toolchain_script: assets.toolchain,
                sdk_path: Some(assets.sdk),
                cache_dir: assets.cache_dir,
            };
            let rule_paths = discover_rule_paths(&assets.rules)?;
            for rule_path in rule_paths {
                let compiled = load_or_compile_rule(engine.engine(), &config, &rule_path)?;
                let meta = engine.rule_meta(&compiled)?;
                info!(
                    rule_id = %meta.id,
                    source = %rule_path.display(),
                    cwasm = ?compiled.cwasm_path,
                    "compiled rule"
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Check {
            rules,
            git,
            repo,
            before,
            after,
            path,
            language,
            cache_dir,
            wit,
            toolchain,
            sdk,
            json,
        } => {
            let diff_inputs = match (git, before.is_some() || after.is_some()) {
                (Some(range), false) => load_git_diff_inputs(&repo, &range)?,
                (None, true) => vec![load_pair_diff_input(before, after, path, language)?],
                (Some(_), true) => bail!("specify either --git or --before/--after, not both"),
                (None, false) => bail!("must specify either --git <range> or --before/--after"),
            };

            let assets = resolve_assets(&home, &rules, wit, toolchain, sdk, cache_dir);
            let engine = RuleEngine::new()?;
            let config = RuleCompilerConfig {
                wit_path: assets.wit,
                toolchain_script: assets.toolchain,
                sdk_path: Some(assets.sdk),
                cache_dir: assets.cache_dir,
            };

            let rule_paths = discover_rule_paths(&assets.rules)?;
            let compiled_rules = rule_paths
                .iter()
                .map(|p| load_or_compile_rule(engine.engine(), &config, p))
                .collect::<Result<Vec<_>, _>>()?;

            let rules_run = compiled_rules
                .iter()
                .map(|rule| engine.rule_meta(rule).map(|m| m.id))
                .collect::<Result<Vec<_>, _>>()?;

            let parsed_diffs = diff_inputs
                .into_iter()
                .map(|input| {
                    compute_file_diff(input.path, input.language, input.before, input.after)
                        .map(Arc::new)
                })
                .collect::<Result<Vec<_>, _>>()?;

            let files_checked = parsed_diffs.len();

            let findings: Vec<Finding> = parsed_diffs
                .par_iter()
                .flat_map_iter(|file_diff| {
                    compiled_rules
                        .iter()
                        .map(move |rule| (rule, Arc::clone(file_diff)))
                })
                .map(|(rule, file_diff)| engine.run_rule(rule, file_diff))
                .collect::<Result<Vec<Vec<Finding>>, _>>()?
                .into_iter()
                .flatten()
                .collect();

            let report = CheckReport {
                files_checked,
                rules_run,
                findings,
            };

            output_report(&report, json)?;

            if report.findings.is_empty() {
                Ok(ExitCode::SUCCESS)
            } else {
                Ok(ExitCode::from(1))
            }
        }
    }
}

fn main() -> ExitCode {
    init_logging();
    match run() {
        Ok(code) => code,
        Err(err) => {
            error!("{err:#}");
            ExitCode::from(2)
        }
    }
}
