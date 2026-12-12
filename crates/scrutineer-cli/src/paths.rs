use std::env;
use std::path::{Path, PathBuf};

use scrutineer_wasm::DEFAULT_CACHE_DIR;

pub const SCRUTINEER_HOME_ENV: &str = "SCRUTINEER_HOME";
pub const DEFAULT_RULES_REL: &str = "rules";
pub const DEFAULT_WIT_REL: &str = "wit/scrutineer.wit";
pub const DEFAULT_TOOLCHAIN_REL: &str = "toolchain/compile-rule.mjs";
pub const DEFAULT_SDK_REL: &str = "sdk/src/index.ts";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAssets {
    pub rules: Vec<PathBuf>,
    pub wit: PathBuf,
    pub toolchain: PathBuf,
    pub sdk: PathBuf,
    pub cache_dir: PathBuf,
}

/// Pure function selecting the scrutineer home directory from an explicit env override
/// or ordered candidate directories.
pub fn select_home_dir(
    env_home: Option<PathBuf>,
    candidates: &[PathBuf],
    has_wit: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    if let Some(dir) = env_home
        && !dir.as_os_str().is_empty()
    {
        return Some(dir);
    }
    candidates.iter().find(|dir| has_wit(dir)).cloned()
}

/// Pure function resolving asset paths using explicit CLI overrides or falling back
/// to paths under `home`.
pub fn resolve_assets(
    home: &Path,
    rules_override: &[PathBuf],
    wit_override: Option<PathBuf>,
    toolchain_override: Option<PathBuf>,
    sdk_override: Option<PathBuf>,
    cache_dir_override: Option<PathBuf>,
) -> ResolvedAssets {
    let rules = if rules_override.is_empty() {
        vec![home.join(DEFAULT_RULES_REL)]
    } else {
        rules_override.to_vec()
    };

    ResolvedAssets {
        rules,
        wit: wit_override.unwrap_or_else(|| home.join(DEFAULT_WIT_REL)),
        toolchain: toolchain_override.unwrap_or_else(|| home.join(DEFAULT_TOOLCHAIN_REL)),
        sdk: sdk_override.unwrap_or_else(|| home.join(DEFAULT_SDK_REL)),
        cache_dir: cache_dir_override.unwrap_or_else(|| home.join(DEFAULT_CACHE_DIR)),
    }
}

/// Compile-time workspace root fallback so an installed binary (e.g. `~/.cargo/bin/scrutineer`)
/// can locate assets without requiring `SCRUTINEER_HOME` to be set.
fn compile_time_workspace_root() -> Option<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(Path::to_path_buf)
}

/// IO wrapper: detects the scrutineer home directory from `SCRUTINEER_HOME`, CWD,
/// executable ancestors, or the compile-time workspace root.
pub fn detect_scrutineer_home() -> PathBuf {
    let env_home = env::var_os(SCRUTINEER_HOME_ENV).map(PathBuf::from);
    let mut candidates = Vec::new();

    if let Ok(cwd) = env::current_dir() {
        candidates.push(cwd);
    }
    if let Ok(exe) = env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        candidates.push(exe_dir.to_path_buf());
        if let Some(parent) = exe_dir.parent() {
            candidates.push(parent.to_path_buf());
            if let Some(grandparent) = parent.parent() {
                candidates.push(grandparent.to_path_buf());
            }
        }
    }
    if let Some(root) = compile_time_workspace_root() {
        candidates.push(root);
    }

    select_home_dir(env_home, &candidates, |dir| {
        dir.join(DEFAULT_WIT_REL).is_file()
    })
    .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_home_takes_precedence_over_candidates() {
        let env_dir = PathBuf::from("/opt/scrutineer");
        let candidates = vec![PathBuf::from("/workspace/other")];
        let selected = select_home_dir(Some(env_dir.clone()), &candidates, |_| true);
        assert_eq!(selected, Some(env_dir));
    }

    #[test]
    fn falls_back_to_first_candidate_with_wit() {
        let candidates = vec![
            PathBuf::from("/tmp/random-repo"),
            PathBuf::from("/home/user/scrutineer"),
        ];
        let selected = select_home_dir(None, &candidates, |dir| {
            dir == Path::new("/home/user/scrutineer")
        });
        assert_eq!(selected, Some(PathBuf::from("/home/user/scrutineer")));
    }

    #[test]
    fn resolve_assets_uses_home_defaults_and_respects_overrides() {
        let home = Path::new("/opt/scrutineer");
        let defaults = resolve_assets(home, &[], None, None, None, None);
        assert_eq!(defaults.rules, vec![PathBuf::from("/opt/scrutineer/rules")]);
        assert_eq!(
            defaults.wit,
            PathBuf::from("/opt/scrutineer/wit/scrutineer.wit")
        );
        assert_eq!(
            defaults.toolchain,
            PathBuf::from("/opt/scrutineer/toolchain/compile-rule.mjs")
        );
        assert_eq!(
            defaults.sdk,
            PathBuf::from("/opt/scrutineer/sdk/src/index.ts")
        );
        assert_eq!(
            defaults.cache_dir,
            PathBuf::from("/opt/scrutineer/.scrutineer/cache")
        );

        let overridden = resolve_assets(
            home,
            &[PathBuf::from("/custom/my-rule.ts")],
            Some(PathBuf::from("/custom/custom.wit")),
            None,
            Some(PathBuf::from("/custom/sdk.ts")),
            Some(PathBuf::from("/tmp/cache")),
        );
        assert_eq!(overridden.rules, vec![PathBuf::from("/custom/my-rule.ts")]);
        assert_eq!(overridden.wit, PathBuf::from("/custom/custom.wit"));
        assert_eq!(
            overridden.toolchain,
            PathBuf::from("/opt/scrutineer/toolchain/compile-rule.mjs")
        );
        assert_eq!(overridden.sdk, PathBuf::from("/custom/sdk.ts"));
        assert_eq!(overridden.cache_dir, PathBuf::from("/tmp/cache"));
    }
}
