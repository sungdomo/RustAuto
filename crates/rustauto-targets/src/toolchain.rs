use crate::cli::discover_repo_root;
use std::env;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// Highest-precedence environment variable for specifying the RustAuto toolchain root.
pub const ENV_TOOLCHAIN_DIR: &str = "RUSTAUTO_TOOLCHAIN_DIR";

/// Secondary environment variable alias for specifying the RustAuto toolchain prefix.
pub const ENV_PREFIX: &str = "RUSTAUTO_PREFIX";

/// Tertiary environment variable alias for specifying the RustAuto toolchain root.
pub const ENV_TOOLCHAIN: &str = "RUSTAUTO_TOOLCHAIN";

/// Ordered environment variables consulted during RustAuto toolchain discovery.
pub const TOOLCHAIN_ENV_VARS: &[&str] = &[ENV_TOOLCHAIN_DIR, ENV_PREFIX, ENV_TOOLCHAIN];

/// The discovery source that produced a [`ResolvedToolchain`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolchainSource {
    CliFlag,
    EnvVar(&'static str),
    CurrentExe,
    HomeCurrent,
    HomeDefault,
    RepoBuildToolchain,
}

impl ToolchainSource {
    pub fn label(self) -> String {
        match self {
            Self::CliFlag => "CLI flag (--toolchain-dir / --prefix)".to_string(),
            Self::EnvVar(var) => format!("environment variable {var}"),
            Self::CurrentExe => "current executable parent prefix".to_string(),
            Self::HomeCurrent => "~/.local/rustauto/current".to_string(),
            Self::HomeDefault => "~/.local/rustauto".to_string(),
            Self::RepoBuildToolchain => "<repo_root>/build/toolchain".to_string(),
        }
    }
}

/// Result of resolving a RustAuto toolchain root directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedToolchain {
    pub root: PathBuf,
    pub source: ToolchainSource,
}

/// Inputs for deterministic, testable toolchain discovery.
#[derive(Debug, Default, Clone, Copy)]
pub struct ToolchainDiscoveryContext<'a> {
    pub explicit: Option<&'a Path>,
    pub current_exe: Option<&'a Path>,
    pub current_dir: Option<&'a Path>,
    pub home_dir: Option<&'a Path>,
}

/// Actionable error returned when no valid RustAuto toolchain root can be discovered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolchainDiscoveryError {
    pub reason: String,
    pub checked: Vec<String>,
}

impl fmt::Display for ToolchainDiscoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.reason)?;
        if !self.checked.is_empty() {
            write!(f, "; checked: {}", self.checked.join(", "))?;
        }
        write!(
            f,
            ". Pass --toolchain-dir <dir> (or --prefix <dir>) or set {ENV_TOOLCHAIN_DIR}, {ENV_PREFIX}, or {ENV_TOOLCHAIN}."
        )
    }
}

impl std::error::Error for ToolchainDiscoveryError {}

/// Default structural predicate checking whether `path` looks like a staged RustAuto
/// toolchain root (contains a `bin/` directory).
pub fn is_toolchain_root(path: &Path) -> bool {
    path.join("bin").is_dir()
}

/// Discover the RustAuto toolchain root from the current process environment using
/// [`is_toolchain_root`] as the validation predicate.
pub fn discover_toolchain_root(
    explicit: Option<&Path>,
) -> Result<ResolvedToolchain, ToolchainDiscoveryError> {
    discover_toolchain_root_with_predicate(explicit, |path, _| is_toolchain_root(path))
}

/// Discover the RustAuto toolchain root from the current process environment using a
/// caller-supplied validation predicate.
pub fn discover_toolchain_root_with_predicate<P>(
    explicit: Option<&Path>,
    is_valid: P,
) -> Result<ResolvedToolchain, ToolchainDiscoveryError>
where
    P: Fn(&Path, ToolchainSource) -> bool,
{
    let current_exe = env::current_exe().ok();
    let current_dir = env::current_dir().ok();
    let home_dir = env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let ctx = ToolchainDiscoveryContext {
        explicit,
        current_exe: current_exe.as_deref(),
        current_dir: current_dir.as_deref(),
        home_dir: home_dir.as_deref(),
    };
    discover_toolchain_root_with_env(&ctx, |key| env::var(key).ok(), is_valid)
}

/// Resolve a RustAuto toolchain root in strict precedence order:
///
/// 1. Explicit CLI flag (`ctx.explicit`)
/// 2. `RUSTAUTO_TOOLCHAIN_DIR`
/// 3. `RUSTAUTO_PREFIX`
/// 4. `RUSTAUTO_TOOLCHAIN`
/// 5. `current_exe()` parent prefix (`<prefix>/bin/<exe>`)
/// 6. `~/.local/rustauto/current`, then `~/.local/rustauto`
/// 7. `<repo_root>/build/toolchain` via [`discover_repo_root`]
///
/// Explicit CLI flags and configured environment variables fail closed if they do not
/// satisfy `is_valid`, rather than silently falling through to lower-precedence sources.
pub fn discover_toolchain_root_with_env<F, P>(
    ctx: &ToolchainDiscoveryContext<'_>,
    get_env: F,
    is_valid: P,
) -> Result<ResolvedToolchain, ToolchainDiscoveryError>
where
    F: Fn(&str) -> Option<String>,
    P: Fn(&Path, ToolchainSource) -> bool,
{
    let mut checked = Vec::new();

    // 1. Explicit CLI flag.
    if let Some(explicit) = ctx.explicit {
        let source = ToolchainSource::CliFlag;
        checked.push(format!("--toolchain-dir/--prefix={}", explicit.display()));
        if is_valid(explicit, source) {
            return Ok(ResolvedToolchain {
                root: explicit.to_path_buf(),
                source,
            });
        }
        return Err(ToolchainDiscoveryError {
            reason: format!(
                "configured RustAuto toolchain root '{}' from {} is not a valid toolchain directory",
                explicit.display(),
                source.label()
            ),
            checked,
        });
    }

    // 2-4. Environment variables in strict precedence order.
    for &var in TOOLCHAIN_ENV_VARS {
        if let Some(raw) = get_env(var) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                let candidate = PathBuf::from(trimmed);
                let source = ToolchainSource::EnvVar(var);
                checked.push(format!("{var}={}", candidate.display()));
                if is_valid(&candidate, source) {
                    return Ok(ResolvedToolchain {
                        root: candidate,
                        source,
                    });
                }
                return Err(ToolchainDiscoveryError {
                    reason: format!(
                        "{var}='{}' is not a valid RustAuto toolchain directory",
                        candidate.display()
                    ),
                    checked,
                });
            }
        }
    }

    // 5. current_exe() parent prefix (<prefix>/bin/<exe>).
    if let Some(exe) = ctx.current_exe {
        let canonical = fs::canonicalize(exe).unwrap_or_else(|_| exe.to_path_buf());
        if let Some(bin_dir) = canonical.parent()
            && bin_dir.file_name().and_then(|n| n.to_str()) == Some("bin")
            && let Some(prefix) = bin_dir.parent()
        {
            let source = ToolchainSource::CurrentExe;
            checked.push(format!("current_exe parent ({})", prefix.display()));
            if is_valid(prefix, source) {
                return Ok(ResolvedToolchain {
                    root: prefix.to_path_buf(),
                    source,
                });
            }
        }
    }

    // 6. ~/.local/rustauto/current, then ~/.local/rustauto.
    let env_home = get_env("HOME")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let home = ctx.home_dir.or(env_home.as_deref());
    if let Some(home_dir) = home {
        let home_current = home_dir.join(".local").join("rustauto").join("current");
        checked.push(home_current.display().to_string());
        if is_valid(&home_current, ToolchainSource::HomeCurrent) {
            return Ok(ResolvedToolchain {
                root: home_current,
                source: ToolchainSource::HomeCurrent,
            });
        }

        let home_default = home_dir.join(".local").join("rustauto");
        checked.push(home_default.display().to_string());
        if is_valid(&home_default, ToolchainSource::HomeDefault) {
            return Ok(ResolvedToolchain {
                root: home_default,
                source: ToolchainSource::HomeDefault,
            });
        }
    }

    // 7. <repo_root>/build/toolchain via discover_repo_root().
    if let Some(cwd) = ctx.current_dir
        && let Ok(repo_root) = discover_repo_root(cwd)
    {
        let repo_tc = repo_root.join("build").join("toolchain");
        checked.push(repo_tc.display().to_string());
        if is_valid(&repo_tc, ToolchainSource::RepoBuildToolchain) {
            return Ok(ResolvedToolchain {
                root: repo_tc,
                source: ToolchainSource::RepoBuildToolchain,
            });
        }
    }

    Err(ToolchainDiscoveryError {
        reason: "could not locate a RustAuto toolchain root".to_string(),
        checked,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_SEQ: AtomicUsize = AtomicUsize::new(0);

    fn unique_temp_dir(label: &str) -> PathBuf {
        let id = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!(
            "rustauto_toolchain_test_{}_{}_{}",
            std::process::id(),
            id,
            label
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_tc_root(dir: &Path) -> PathBuf {
        fs::create_dir_all(dir.join("bin")).unwrap();
        dir.to_path_buf()
    }

    #[test]
    fn enforces_strict_precedence_order() {
        let base = unique_temp_dir("precedence");
        let explicit = make_tc_root(&base.join("explicit"));
        let env_dir = make_tc_root(&base.join("env_dir"));
        let env_prefix = make_tc_root(&base.join("env_prefix"));
        let env_tc = make_tc_root(&base.join("env_tc"));
        let exe_prefix = make_tc_root(&base.join("exe_prefix"));
        let exe_path = exe_prefix.join("bin").join("rustauto-self-test");
        fs::write(&exe_path, "").unwrap();

        let home = base.join("home");
        let home_current = make_tc_root(&home.join(".local/rustauto/current"));
        let home_default = make_tc_root(&home.join(".local/rustauto"));

        let repo = base.join("repo");
        fs::create_dir_all(repo.join("targets")).unwrap();
        fs::write(repo.join("Cargo.toml"), "[workspace]\n").unwrap();
        let nested_cwd = repo.join("crates/demo");
        fs::create_dir_all(&nested_cwd).unwrap();
        let repo_tc = make_tc_root(&repo.join("build/toolchain"));

        // 1. Explicit CLI flag beats everything.
        let ctx = ToolchainDiscoveryContext {
            explicit: Some(&explicit),
            current_exe: Some(&exe_path),
            current_dir: Some(&nested_cwd),
            home_dir: Some(&home),
        };
        let resolved = discover_toolchain_root_with_env(
            &ctx,
            |k| match k {
                ENV_TOOLCHAIN_DIR => Some(env_dir.display().to_string()),
                ENV_PREFIX => Some(env_prefix.display().to_string()),
                ENV_TOOLCHAIN => Some(env_tc.display().to_string()),
                _ => None,
            },
            |p, _| is_toolchain_root(p),
        )
        .unwrap();
        assert_eq!(resolved.root, explicit);
        assert_eq!(resolved.source, ToolchainSource::CliFlag);

        // 2. RUSTAUTO_TOOLCHAIN_DIR beats RUSTAUTO_PREFIX and RUSTAUTO_TOOLCHAIN.
        let ctx_no_explicit = ToolchainDiscoveryContext {
            explicit: None,
            current_exe: Some(&exe_path),
            current_dir: Some(&nested_cwd),
            home_dir: Some(&home),
        };
        let resolved = discover_toolchain_root_with_env(
            &ctx_no_explicit,
            |k| match k {
                ENV_TOOLCHAIN_DIR => Some(format!("  {}  ", env_dir.display())),
                ENV_PREFIX => Some(env_prefix.display().to_string()),
                ENV_TOOLCHAIN => Some(env_tc.display().to_string()),
                _ => None,
            },
            |p, _| is_toolchain_root(p),
        )
        .unwrap();
        assert_eq!(resolved.root, env_dir);
        assert_eq!(resolved.source, ToolchainSource::EnvVar(ENV_TOOLCHAIN_DIR));

        // 3. RUSTAUTO_PREFIX beats RUSTAUTO_TOOLCHAIN when RUSTAUTO_TOOLCHAIN_DIR is unset/blank.
        let resolved = discover_toolchain_root_with_env(
            &ctx_no_explicit,
            |k| match k {
                ENV_TOOLCHAIN_DIR => Some("   ".to_string()),
                ENV_PREFIX => Some(env_prefix.display().to_string()),
                ENV_TOOLCHAIN => Some(env_tc.display().to_string()),
                _ => None,
            },
            |p, _| is_toolchain_root(p),
        )
        .unwrap();
        assert_eq!(resolved.root, env_prefix);
        assert_eq!(resolved.source, ToolchainSource::EnvVar(ENV_PREFIX));

        // 4. RUSTAUTO_TOOLCHAIN beats current_exe().
        let resolved = discover_toolchain_root_with_env(
            &ctx_no_explicit,
            |k| match k {
                ENV_TOOLCHAIN => Some(env_tc.display().to_string()),
                _ => None,
            },
            |p, _| is_toolchain_root(p),
        )
        .unwrap();
        assert_eq!(resolved.root, env_tc);
        assert_eq!(resolved.source, ToolchainSource::EnvVar(ENV_TOOLCHAIN));

        // 5. current_exe() parent beats ~/.local/rustauto/current.
        let resolved = discover_toolchain_root_with_env(
            &ctx_no_explicit,
            |_| None,
            |p, _| is_toolchain_root(p),
        )
        .unwrap();
        assert_eq!(resolved.root, fs::canonicalize(&exe_prefix).unwrap());
        assert_eq!(resolved.source, ToolchainSource::CurrentExe);

        // 6a. ~/.local/rustauto/current beats ~/.local/rustauto.
        let non_bin_exe = base.join("target/debug/tool");
        let ctx_home = ToolchainDiscoveryContext {
            explicit: None,
            current_exe: Some(&non_bin_exe),
            current_dir: Some(&nested_cwd),
            home_dir: Some(&home),
        };
        let resolved =
            discover_toolchain_root_with_env(&ctx_home, |_| None, |p, _| is_toolchain_root(p))
                .unwrap();
        assert_eq!(resolved.root, home_current);
        assert_eq!(resolved.source, ToolchainSource::HomeCurrent);

        // 6b. ~/.local/rustauto beats <repo_root>/build/toolchain when current is absent.
        fs::remove_dir_all(&home_current).unwrap();
        let resolved =
            discover_toolchain_root_with_env(&ctx_home, |_| None, |p, _| is_toolchain_root(p))
                .unwrap();
        assert_eq!(resolved.root, home_default);
        assert_eq!(resolved.source, ToolchainSource::HomeDefault);

        // 7. <repo_root>/build/toolchain is discovered via discover_repo_root().
        fs::remove_dir_all(&home_default).unwrap();
        let resolved =
            discover_toolchain_root_with_env(&ctx_home, |_| None, |p, _| is_toolchain_root(p))
                .unwrap();
        assert_eq!(resolved.root, repo_tc);
        assert_eq!(resolved.source, ToolchainSource::RepoBuildToolchain);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn fails_closed_with_checked_locations_when_missing_or_invalid() {
        let base = unique_temp_dir("fail_closed");
        let home = base.join("empty_home");
        let outside = base.join("outside");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&outside).unwrap();

        // Missing everywhere lists checked locations and remediation.
        let ctx = ToolchainDiscoveryContext {
            explicit: None,
            current_exe: Some(&base.join("target/debug/cargo-rustauto-cov")),
            current_dir: Some(&outside),
            home_dir: Some(&home),
        };
        let err = discover_toolchain_root_with_env(&ctx, |_| None, |p, _| is_toolchain_root(p))
            .unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("could not locate a RustAuto toolchain root"),
            "{msg}"
        );
        assert!(msg.contains(".local/rustauto/current"), "{msg}");
        assert!(msg.contains("--toolchain-dir"), "{msg}");
        assert!(msg.contains(ENV_TOOLCHAIN_DIR), "{msg}");
        assert!(msg.contains(ENV_PREFIX), "{msg}");
        assert!(msg.contains(ENV_TOOLCHAIN), "{msg}");

        // Invalid explicit path fails closed even when valid env var exists.
        let valid_env = make_tc_root(&base.join("valid_env"));
        let bad_explicit = base.join("does_not_exist");
        let ctx_bad = ToolchainDiscoveryContext {
            explicit: Some(&bad_explicit),
            current_exe: None,
            current_dir: Some(&outside),
            home_dir: Some(&home),
        };
        let err = discover_toolchain_root_with_env(
            &ctx_bad,
            |k| (k == ENV_TOOLCHAIN_DIR).then(|| valid_env.display().to_string()),
            |p, _| is_toolchain_root(p),
        )
        .unwrap_err();
        assert!(
            err.to_string()
                .contains(&bad_explicit.display().to_string())
        );

        // Invalid RUSTAUTO_TOOLCHAIN_DIR fails closed even when RUSTAUTO_PREFIX is valid.
        let ctx_env = ToolchainDiscoveryContext {
            explicit: None,
            current_exe: None,
            current_dir: Some(&outside),
            home_dir: Some(&home),
        };
        let err = discover_toolchain_root_with_env(
            &ctx_env,
            |k| match k {
                ENV_TOOLCHAIN_DIR => Some(bad_explicit.display().to_string()),
                ENV_PREFIX => Some(valid_env.display().to_string()),
                _ => None,
            },
            |p, _| is_toolchain_root(p),
        )
        .unwrap_err();
        assert!(err.to_string().contains(ENV_TOOLCHAIN_DIR));

        let _ = fs::remove_dir_all(&base);
    }
}
