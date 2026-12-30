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

/// Environment variable specifying the managed RustAuto home root (`${RUSTAUTO_HOME:-~/.local/rustauto}`).
pub const ENV_RUSTAUTO_HOME: &str = "RUSTAUTO_HOME";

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
            Self::HomeCurrent => "${RUSTAUTO_HOME:-~/.local/rustauto}/current".to_string(),
            Self::HomeDefault => "${RUSTAUTO_HOME:-~/.local/rustauto}".to_string(),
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
            ". Pass --toolchain-dir <dir> (or --prefix <dir>) or set {ENV_TOOLCHAIN_DIR}, {ENV_PREFIX}, {ENV_TOOLCHAIN}, or {ENV_RUSTAUTO_HOME}."
        )
    }
}

impl std::error::Error for ToolchainDiscoveryError {}

/// Default structural predicate checking whether `path` looks like a staged RustAuto
/// toolchain root.
///
/// Requires `bin/rustc` alongside genuine RustAuto toolchain markers that cannot be satisfied
/// by generic binary prefixes such as `~/.cargo` (which contains a rustup `bin/rustc` shim) or
/// `/usr/local` (which may contain system `bin/clang`):
/// - `lib/rustlib/` together with `bin/clang` or `bin/llvm-cov`, or
/// - `share/rustauto/`.
pub fn is_toolchain_root(path: &Path) -> bool {
    let bin = path.join("bin");
    if !bin.is_dir() || !bin.join("rustc").is_file() {
        return false;
    }
    let has_llvm_tool = bin.join("clang").is_file() || bin.join("llvm-cov").is_file();
    let has_rustlib = path.join("lib").join("rustlib").is_dir();
    let has_share_rustauto = path.join("share").join("rustauto").is_dir();

    (has_rustlib && has_llvm_tool) || has_share_rustauto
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
/// 6. `${RUSTAUTO_HOME}/current`, then `${RUSTAUTO_HOME}` when `RUSTAUTO_HOME` is set and
///    non-empty (without falling back to `~/.local/rustauto`); otherwise
///    `~/.local/rustauto/current`, then `~/.local/rustauto`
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
            if is_valid(prefix, source) {
                return Ok(ResolvedToolchain {
                    root: prefix.to_path_buf(),
                    source,
                });
            }
            checked.push(format!(
                "current_exe parent ({}, skipped: missing RustAuto toolchain markers)",
                prefix.display()
            ));
        }
    }

    // 6. ${RUSTAUTO_HOME}/current then ${RUSTAUTO_HOME} when RUSTAUTO_HOME is set and non-empty
    //    (suppressing ~/.local/rustauto fallback); otherwise ~/.local/rustauto/current then
    //    ~/.local/rustauto.
    let rustauto_home = get_env(ENV_RUSTAUTO_HOME)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let (managed_home, from_rustauto_home) = if let Some(rh) = rustauto_home {
        (Some(rh), true)
    } else {
        let env_home = get_env("HOME")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        (
            ctx.home_dir
                .or(env_home.as_deref())
                .map(|home_dir| home_dir.join(".local").join("rustauto")),
            false,
        )
    };
    if let Some(home_root) = managed_home {
        let home_current = home_root.join("current");
        if from_rustauto_home {
            checked.push(format!("{ENV_RUSTAUTO_HOME}={}", home_current.display()));
        } else {
            checked.push(home_current.display().to_string());
        }
        if is_valid(&home_current, ToolchainSource::HomeCurrent) {
            return Ok(ResolvedToolchain {
                root: home_current,
                source: ToolchainSource::HomeCurrent,
            });
        }

        if from_rustauto_home {
            checked.push(format!("{ENV_RUSTAUTO_HOME}={}", home_root.display()));
        } else {
            checked.push(home_root.display().to_string());
        }
        if is_valid(&home_root, ToolchainSource::HomeDefault) {
            return Ok(ResolvedToolchain {
                root: home_root,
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
    use crate::temp_fs::PrivateTempDir;

    fn make_tc_root(dir: &Path) -> PathBuf {
        let bin = dir.join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(dir.join("lib/rustlib")).unwrap();
        fs::create_dir_all(dir.join("share/rustauto")).unwrap();
        fs::write(bin.join("rustc"), "").unwrap();
        fs::write(bin.join("clang"), "").unwrap();
        dir.to_path_buf()
    }

    #[test]
    fn enforces_strict_precedence_order() {
        let base =
            PrivateTempDir::new_with_suffix("rustauto_toolchain_test", "precedence").unwrap();
        let explicit = make_tc_root(&base.path().join("explicit"));
        let env_dir = make_tc_root(&base.path().join("env_dir"));
        let env_prefix = make_tc_root(&base.path().join("env_prefix"));
        let env_tc = make_tc_root(&base.path().join("env_tc"));
        let exe_prefix = make_tc_root(&base.path().join("exe_prefix"));
        let exe_path = exe_prefix.join("bin").join("rustauto-self-test");
        fs::write(&exe_path, "").unwrap();

        let home = base.path().join("home");
        let home_current = make_tc_root(&home.join(".local/rustauto/current"));
        let home_default = make_tc_root(&home.join(".local/rustauto"));

        let repo = base.path().join("repo");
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
        let non_bin_exe = base.path().join("target/debug/tool");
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
    }

    #[test]
    fn fails_closed_with_checked_locations_when_missing_or_invalid() {
        let base =
            PrivateTempDir::new_with_suffix("rustauto_toolchain_test", "fail_closed").unwrap();
        let home = base.path().join("empty_home");
        let outside = base.path().join("outside");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&outside).unwrap();

        // Missing everywhere lists checked locations and remediation.
        let ctx = ToolchainDiscoveryContext {
            explicit: None,
            current_exe: Some(&base.path().join("target/debug/cargo-rustauto-cov")),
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
        let valid_env = make_tc_root(&base.path().join("valid_env"));
        let bad_explicit = base.path().join("does_not_exist");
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
    }

    #[test]
    fn resolves_rustauto_home_current_and_root_without_home_fallback() {
        let base_guard = PrivateTempDir::new("rustauto_home").unwrap();
        let base = base_guard.path();
        let conflicting_home = base.join("home");
        let _home_current = make_tc_root(&conflicting_home.join(".local/rustauto/current"));
        let _home_default = make_tc_root(&conflicting_home.join(".local/rustauto"));

        let custom_home = base.join("custom_rustauto_home");
        let custom_current = make_tc_root(&custom_home.join("current"));
        let custom_root = make_tc_root(&custom_home);

        let repo = base.join("repo");
        fs::create_dir_all(repo.join("targets")).unwrap();
        fs::write(repo.join("Cargo.toml"), "[workspace]\n").unwrap();
        let repo_tc = make_tc_root(&repo.join("build/toolchain"));

        let outside = base.join("outside");
        fs::create_dir_all(&outside).unwrap();

        let ctx_with_repo = ToolchainDiscoveryContext {
            explicit: None,
            current_exe: None,
            current_dir: Some(&repo),
            home_dir: Some(&conflicting_home),
        };

        // 1. RUSTAUTO_HOME/current wins over RUSTAUTO_HOME root, HOME, and <repo>/build/toolchain.
        let resolved = discover_toolchain_root_with_env(
            &ctx_with_repo,
            |k| match k {
                ENV_RUSTAUTO_HOME => Some(format!("  {}  ", custom_home.display())),
                "HOME" => Some(conflicting_home.display().to_string()),
                _ => None,
            },
            |p, _| is_toolchain_root(p),
        )
        .unwrap();
        assert_eq!(resolved.root, custom_current);
        assert_eq!(resolved.source, ToolchainSource::HomeCurrent);

        // 2. Explicit toolchain env vars still take precedence over RUSTAUTO_HOME.
        let explicit_env = make_tc_root(&base.join("explicit_env"));
        let resolved = discover_toolchain_root_with_env(
            &ctx_with_repo,
            |k| match k {
                ENV_TOOLCHAIN => Some(explicit_env.display().to_string()),
                ENV_RUSTAUTO_HOME => Some(custom_home.display().to_string()),
                "HOME" => Some(conflicting_home.display().to_string()),
                _ => None,
            },
            |p, _| is_toolchain_root(p),
        )
        .unwrap();
        assert_eq!(resolved.root, explicit_env);
        assert_eq!(resolved.source, ToolchainSource::EnvVar(ENV_TOOLCHAIN));

        // 3. Removing RUSTAUTO_HOME/current falls back to RUSTAUTO_HOME root (still not HOME).
        fs::remove_dir_all(&custom_current).unwrap();
        let resolved = discover_toolchain_root_with_env(
            &ctx_with_repo,
            |k| match k {
                ENV_RUSTAUTO_HOME => Some(custom_home.display().to_string()),
                "HOME" => Some(conflicting_home.display().to_string()),
                _ => None,
            },
            |p, _| is_toolchain_root(p),
        )
        .unwrap();
        assert_eq!(resolved.root, custom_root);
        assert_eq!(resolved.source, ToolchainSource::HomeDefault);

        // 4. When RUSTAUTO_HOME is set to a missing/empty dir, do NOT fall back to ~/.local/rustauto.
        let empty_custom_home = base.join("empty_custom_home");
        fs::create_dir_all(&empty_custom_home).unwrap();
        let ctx_outside = ToolchainDiscoveryContext {
            explicit: None,
            current_exe: None,
            current_dir: Some(&outside),
            home_dir: Some(&conflicting_home),
        };
        let err = discover_toolchain_root_with_env(
            &ctx_outside,
            |k| match k {
                ENV_RUSTAUTO_HOME => Some(empty_custom_home.display().to_string()),
                "HOME" => Some(conflicting_home.display().to_string()),
                _ => None,
            },
            |p, _| is_toolchain_root(p),
        )
        .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains(ENV_RUSTAUTO_HOME), "{msg}");
        assert!(
            msg.contains(&empty_custom_home.join("current").display().to_string()),
            "{msg}"
        );
        assert!(
            !err.checked.iter().any(|c| c.contains(".local/rustauto")),
            "must not check ~/.local/rustauto when RUSTAUTO_HOME is set: {:?}",
            err.checked
        );

        // 5. With repo present and empty RUSTAUTO_HOME dir, falls through to repo build/toolchain (not HOME).
        let resolved = discover_toolchain_root_with_env(
            &ctx_with_repo,
            |k| match k {
                ENV_RUSTAUTO_HOME => Some(empty_custom_home.display().to_string()),
                "HOME" => Some(conflicting_home.display().to_string()),
                _ => None,
            },
            |p, _| is_toolchain_root(p),
        )
        .unwrap();
        assert_eq!(resolved.root, repo_tc);
        assert_eq!(resolved.source, ToolchainSource::RepoBuildToolchain);

        // 6. Blank/whitespace RUSTAUTO_HOME is ignored and falls back to HOME/.local/rustauto/current.
        let resolved = discover_toolchain_root_with_env(
            &ctx_outside,
            |k| match k {
                ENV_RUSTAUTO_HOME => Some("   ".to_string()),
                "HOME" => Some(conflicting_home.display().to_string()),
                _ => None,
            },
            |p, _| is_toolchain_root(p),
        )
        .unwrap();
        assert_eq!(
            resolved.root,
            conflicting_home.join(".local/rustauto/current")
        );
        assert_eq!(resolved.source, ToolchainSource::HomeCurrent);
    }

    #[test]
    fn is_toolchain_root_requires_genuine_rustauto_markers() {
        let base_guard = PrivateTempDir::new("rustauto_toolchain_markers").unwrap();
        let base = base_guard.path();

        // Empty bin/ directory is rejected.
        let bin_only = base.join("bin_only");
        fs::create_dir_all(bin_only.join("bin")).unwrap();
        assert!(!is_toolchain_root(&bin_only));

        // Mock ~/.cargo with rustup rustc and cargo shims is rejected.
        let cargo_home = base.join("cargo_home");
        fs::create_dir_all(cargo_home.join("bin")).unwrap();
        fs::write(cargo_home.join("bin/rustc"), "").unwrap();
        fs::write(cargo_home.join("bin/cargo"), "").unwrap();
        assert!(!is_toolchain_root(&cargo_home));

        // Mock /usr/local with system clang and llvm-cov (no rustc/rustlib) is rejected.
        let usr_local = base.join("usr_local");
        fs::create_dir_all(usr_local.join("bin")).unwrap();
        fs::write(usr_local.join("bin/clang"), "").unwrap();
        fs::write(usr_local.join("bin/llvm-cov"), "").unwrap();
        assert!(!is_toolchain_root(&usr_local));

        // Standard rustup-like prefix (bin/rustc + lib/rustlib without clang/llvm-cov/share/rustauto) is rejected.
        let rustup_only = base.join("rustup_only");
        fs::create_dir_all(rustup_only.join("bin")).unwrap();
        fs::create_dir_all(rustup_only.join("lib/rustlib")).unwrap();
        fs::write(rustup_only.join("bin/rustc"), "").unwrap();
        assert!(!is_toolchain_root(&rustup_only));

        // Valid staged toolchain with bin/rustc + lib/rustlib + bin/clang is accepted.
        let tc_clang = base.join("tc_clang");
        fs::create_dir_all(tc_clang.join("bin")).unwrap();
        fs::create_dir_all(tc_clang.join("lib/rustlib")).unwrap();
        fs::write(tc_clang.join("bin/rustc"), "").unwrap();
        fs::write(tc_clang.join("bin/clang"), "").unwrap();
        assert!(is_toolchain_root(&tc_clang));

        // Valid staged toolchain with bin/rustc + lib/rustlib + bin/llvm-cov is accepted.
        let tc_cov = base.join("tc_cov");
        fs::create_dir_all(tc_cov.join("bin")).unwrap();
        fs::create_dir_all(tc_cov.join("lib/rustlib")).unwrap();
        fs::write(tc_cov.join("bin/rustc"), "").unwrap();
        fs::write(tc_cov.join("bin/llvm-cov"), "").unwrap();
        assert!(is_toolchain_root(&tc_cov));

        // Valid staged toolchain with bin/rustc + share/rustauto is accepted.
        let tc_share = base.join("tc_share");
        fs::create_dir_all(tc_share.join("bin")).unwrap();
        fs::create_dir_all(tc_share.join("share/rustauto")).unwrap();
        fs::write(tc_share.join("bin/rustc"), "").unwrap();
        assert!(is_toolchain_root(&tc_share));
    }

    #[test]
    fn skips_standalone_cargo_and_usr_local_prefixes_and_records_skip_context() {
        let base_guard = PrivateTempDir::new("rustauto_standalone_exe").unwrap();
        let base = base_guard.path();

        // Mock ~/.cargo/bin containing standalone CLI alongside rustup rustc/cargo shims.
        let cargo_prefix = base.join("cargo");
        fs::create_dir_all(cargo_prefix.join("bin")).unwrap();
        fs::write(cargo_prefix.join("bin/rustc"), "").unwrap();
        fs::write(cargo_prefix.join("bin/cargo"), "").unwrap();
        let cargo_exe = cargo_prefix.join("bin/cargo-rustauto-cov");
        fs::write(&cargo_exe, "").unwrap();

        // Mock /usr/local/bin containing standalone CLI alongside system clang.
        let usr_local = base.join("usr_local");
        fs::create_dir_all(usr_local.join("bin")).unwrap();
        fs::write(usr_local.join("bin/clang"), "").unwrap();
        let usr_local_exe = usr_local.join("bin/rustauto-self-test");
        fs::write(&usr_local_exe, "").unwrap();

        let outside = base.join("outside");
        fs::create_dir_all(&outside).unwrap();

        let home = base.join("home");
        let home_current = make_tc_root(&home.join(".local/rustauto/current"));

        let custom_home = base.join("custom_rustauto_home");
        let custom_current = make_tc_root(&custom_home.join("current"));

        // 1. Standalone binary in ~/.cargo/bin skips ~/.cargo and resolves ${RUSTAUTO_HOME}/current.
        let ctx_cargo = ToolchainDiscoveryContext {
            explicit: None,
            current_exe: Some(&cargo_exe),
            current_dir: Some(&outside),
            home_dir: Some(&home),
        };
        let resolved = discover_toolchain_root_with_env(
            &ctx_cargo,
            |k| (k == ENV_RUSTAUTO_HOME).then(|| custom_home.display().to_string()),
            |p, _| is_toolchain_root(p),
        )
        .unwrap();
        assert_eq!(resolved.root, custom_current);
        assert_eq!(resolved.source, ToolchainSource::HomeCurrent);

        // 2. Standalone binary in /usr/local/bin skips /usr/local and resolves ~/.local/rustauto/current.
        let ctx_usr_local = ToolchainDiscoveryContext {
            explicit: None,
            current_exe: Some(&usr_local_exe),
            current_dir: Some(&outside),
            home_dir: Some(&home),
        };
        let resolved =
            discover_toolchain_root_with_env(&ctx_usr_local, |_| None, |p, _| is_toolchain_root(p))
                .unwrap();
        assert_eq!(resolved.root, home_current);
        assert_eq!(resolved.source, ToolchainSource::HomeCurrent);

        // 3. When no managed toolchain exists, rejected CurrentExe is recorded in checked with skip context.
        let empty_home = base.join("empty_home");
        fs::create_dir_all(&empty_home).unwrap();
        let ctx_missing = ToolchainDiscoveryContext {
            explicit: None,
            current_exe: Some(&cargo_exe),
            current_dir: Some(&outside),
            home_dir: Some(&empty_home),
        };
        let err =
            discover_toolchain_root_with_env(&ctx_missing, |_| None, |p, _| is_toolchain_root(p))
                .unwrap_err();
        let canonical_cargo = fs::canonicalize(&cargo_prefix).unwrap();
        assert!(
            err.checked.iter().any(|entry| {
                entry.contains(&canonical_cargo.display().to_string())
                    && entry.contains("skipped: missing RustAuto toolchain markers")
            }),
            "expected rejected CurrentExe skip context in checked: {:?}",
            err.checked
        );
    }
}
