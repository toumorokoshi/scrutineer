use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use scrutineer_core::LanguageId;

const GIT_BINARY: &str = "git";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitFileStatus {
    Added,
    Modified,
    Deleted,
    Renamed { old_path: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitChangedFile {
    pub path: String,
    pub status: GitFileStatus,
}

#[derive(Debug, Clone)]
pub struct FileDiffInput {
    pub path: String,
    pub language: LanguageId,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// Pure parser for `git rev-range` (`base..head` or `base...head`).
pub fn parse_rev_range(range: &str) -> Result<(&str, &str)> {
    if let Some((base, head)) = range.split_once("...")
        && !base.is_empty()
        && !head.is_empty()
    {
        return Ok((base, head));
    }
    if let Some((base, head)) = range.split_once("..")
        && !base.is_empty()
        && !head.is_empty()
    {
        return Ok((base, head));
    }
    bail!("invalid git revision range '{range}': expected '<base>..<head>'");
}

/// Pure parser for `git diff --name-status` stdout.
pub fn parse_git_name_status(stdout: &str) -> Vec<GitChangedFile> {
    stdout
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            let parts: Vec<&str> = trimmed.split('\t').collect();
            let code = parts.first()?;
            match *code {
                "A" => Some(GitChangedFile {
                    path: (*parts.get(1)?).to_string(),
                    status: GitFileStatus::Added,
                }),
                "M" => Some(GitChangedFile {
                    path: (*parts.get(1)?).to_string(),
                    status: GitFileStatus::Modified,
                }),
                "D" => Some(GitChangedFile {
                    path: (*parts.get(1)?).to_string(),
                    status: GitFileStatus::Deleted,
                }),
                c if c.starts_with('R') => Some(GitChangedFile {
                    path: (*parts.get(2)?).to_string(),
                    status: GitFileStatus::Renamed {
                        old_path: (*parts.get(1)?).to_string(),
                    },
                }),
                _ => None,
            }
        })
        .collect()
}

fn git_show(repo_dir: &Path, rev: &str, path: &str) -> Result<String> {
    let spec = format!("{rev}:{path}");
    let output = Command::new(GIT_BINARY)
        .current_dir(repo_dir)
        .args(["show", &spec])
        .output()
        .with_context(|| format!("failed to run git show {spec}"))?;
    if !output.status.success() {
        bail!(
            "git show {spec} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    String::from_utf8(output.stdout).context("file is not valid UTF-8")
}

/// IO wrapper: loads changed files from a git revision range.
pub fn load_git_diff_inputs(repo_dir: &Path, rev_range: &str) -> Result<Vec<FileDiffInput>> {
    let (base, head) = parse_rev_range(rev_range)?;
    let output = Command::new(GIT_BINARY)
        .current_dir(repo_dir)
        .args(["diff", "--name-status", base, head])
        .output()
        .context("failed to run git diff --name-status")?;
    if !output.status.success() {
        bail!(
            "git diff failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let changed = parse_git_name_status(&stdout);
    let mut inputs = Vec::new();

    for entry in changed {
        let Ok(language) = LanguageId::from_path(Path::new(&entry.path)) else {
            continue;
        };
        let (before, after) = match &entry.status {
            GitFileStatus::Added => (None, Some(git_show(repo_dir, head, &entry.path)?)),
            GitFileStatus::Deleted => (Some(git_show(repo_dir, base, &entry.path)?), None),
            GitFileStatus::Modified => (
                Some(git_show(repo_dir, base, &entry.path)?),
                Some(git_show(repo_dir, head, &entry.path)?),
            ),
            GitFileStatus::Renamed { old_path } => (
                Some(git_show(repo_dir, base, old_path)?),
                Some(git_show(repo_dir, head, &entry.path)?),
            ),
        };
        inputs.push(FileDiffInput {
            path: entry.path,
            language,
            before,
            after,
        });
    }

    Ok(inputs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rev_range_double_and_triple_dot() {
        assert_eq!(parse_rev_range("main..HEAD").unwrap(), ("main", "HEAD"));
        assert_eq!(parse_rev_range("a...b").unwrap(), ("a", "b"));
        assert!(parse_rev_range("HEAD").is_err());
    }

    #[test]
    fn parses_git_name_status_lines() {
        let sample = "M\tsrc/lib.rs\nA\tsrc/new.ts\nD\tsrc/old.py\nR100\tsrc/a.rs\tsrc/b.rs\n";
        let parsed = parse_git_name_status(sample);
        assert_eq!(
            parsed,
            vec![
                GitChangedFile {
                    path: "src/lib.rs".into(),
                    status: GitFileStatus::Modified,
                },
                GitChangedFile {
                    path: "src/new.ts".into(),
                    status: GitFileStatus::Added,
                },
                GitChangedFile {
                    path: "src/old.py".into(),
                    status: GitFileStatus::Deleted,
                },
                GitChangedFile {
                    path: "src/b.rs".into(),
                    status: GitFileStatus::Renamed {
                        old_path: "src/a.rs".into(),
                    },
                },
            ]
        );
    }
}
