mod git_diff;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use rayon::prelude::*;
use scrutineer_core::{Finding, LanguageId, compute_file_diff};
use scrutineer_wasm::{DEFAULT_CACHE_DIR, RuleCompilerConfig, RuleEngine, load_or_compile_rule};
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

use crate::git_diff::{FileDiffInput, load_git_diff_inputs};

const DEFAULT_RULES_DIR: &str = "rules";
const DEFAULT_WIT_PATH: &str = "wit/scrutineer.wit";
const DEFAULT_TOOLCHAIN_SCRIPT: &str = "toolchain/compile-rule.mjs";
const DEFAULT_SDK_PATH: &str = "sdk/src/index.ts";
const SUPPORTED_RULE_EXTENSIONS: &[&str] = &["ts", "wasm", "cwasm"];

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
        /// Rule file or directory containing .ts/.wasm/.cwasm rules.
        #[arg(long = "rules", default_value = DEFAULT_RULES_DIR)]
        rules: Vec<PathBuf>,

        /// Git revision range to inspect (e.g. HEAD~1..HEAD).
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

        /// Directory for cached .cwasm files.
        #[arg(long, default_value = DEFAULT_CACHE_DIR)]
        cache_dir: PathBuf,

        /// Path to scrutineer.wit.
        #[arg(long, default_value = DEFAULT_WIT_PATH)]
        wit: PathBuf,

        /// Path to toolchain/compile-rule.mjs.
        #[arg(long, default_value = DEFAULT_TOOLCHAIN_SCRIPT)]
        toolchain: PathBuf,

        /// Emit findings as JSON via structured log output.
        #[arg(long)]
        json: bool,
    },

    /// Precompile TypeScript/WASM rules into the .cwasm cache.
    Compile {
        /// Rule files or directories to compile.
        #[arg(required = true)]
        rules: Vec<PathBuf>,

        /// Directory for cached .cwasm files.
        #[arg(long, default_value = DEFAULT_CACHE_DIR)]
        cache_dir: PathBuf,

        /// Path to scrutineer.wit.
        #[arg(long, default_value = DEFAULT_WIT_PATH)]
        wit: PathBuf,

        /// Path to toolchain/compile-rule.mjs.
        #[arg(long, default_value = DEFAULT_TOOLCHAIN_SCRIPT)]
        toolchain: PathBuf,
    },
}

fn init_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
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

fn log_findings(findings: &[Finding], as_json: bool) -> Result<()> {
    if as_json {
        let json = serde_json::to_string_pretty(findings)?;
        info!("{json}");
        return Ok(());
    }

    if findings.is_empty() {
        info!("No issues found.");
        return Ok(());
    }

    for finding in findings {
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

    match cli.command {
        Commands::Compile {
            rules,
            cache_dir,
            wit,
            toolchain,
        } => {
            let engine = RuleEngine::new()?;
            let config = RuleCompilerConfig {
                wit_path: wit,
                toolchain_script: toolchain,
                sdk_path: Some(PathBuf::from(DEFAULT_SDK_PATH)),
                cache_dir,
            };
            let rule_paths = discover_rule_paths(&rules)?;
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
            json,
        } => {
            let diff_inputs = match (git, before.is_some() || after.is_some()) {
                (Some(range), false) => load_git_diff_inputs(&repo, &range)?,
                (None, true) => vec![load_pair_diff_input(before, after, path, language)?],
                (Some(_), true) => bail!("specify either --git or --before/--after, not both"),
                (None, false) => bail!("must specify either --git <range> or --before/--after"),
            };

            let engine = RuleEngine::new()?;
            let config = RuleCompilerConfig {
                wit_path: wit,
                toolchain_script: toolchain,
                sdk_path: Some(PathBuf::from(DEFAULT_SDK_PATH)),
                cache_dir,
            };

            let rule_paths = discover_rule_paths(&rules)?;
            let compiled_rules = rule_paths
                .iter()
                .map(|p| load_or_compile_rule(engine.engine(), &config, p))
                .collect::<Result<Vec<_>, _>>()?;

            let parsed_diffs = diff_inputs
                .into_iter()
                .map(|input| {
                    compute_file_diff(input.path, input.language, input.before, input.after)
                        .map(Arc::new)
                })
                .collect::<Result<Vec<_>, _>>()?;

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

            log_findings(&findings, json)?;

            if findings.is_empty() {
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
