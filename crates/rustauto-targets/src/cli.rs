use std::path::{Path, PathBuf};

/// Standard exit code for successful execution (including `--help` and `--version`).
pub const EXIT_OK: i32 = 0;

/// Standard exit code for runtime, I/O, or validation failures.
pub const EXIT_ERROR: i32 = 1;

/// Standard exit code for invalid command-line arguments.
pub const EXIT_USAGE: i32 = 2;

/// A single normalized command-line token produced by [`ArgParser`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgToken<'a> {
    /// A short or long option token (e.g. `-h`, `--root`), with an optional inline value
    /// when supplied in `--flag=value` form.
    Flag {
        name: &'a str,
        inline_value: Option<&'a str>,
    },
    /// A positional argument (including any token appearing after `--`).
    Positional(&'a str),
}

/// Zero-dependency command-line argument parser supporting `--flag=value` normalization
/// and `--` end-of-options handling.
#[derive(Debug, Clone)]
pub struct ArgParser<'a> {
    args: &'a [String],
    index: usize,
    positional_only: bool,
}

impl<'a> ArgParser<'a> {
    /// Create a new parser over raw command-line arguments (excluding argv[0]).
    pub fn new(args: &'a [String]) -> Self {
        Self {
            args,
            index: 0,
            positional_only: false,
        }
    }

    /// Return the next normalized token, or `None` when all arguments have been consumed.
    pub fn next_token(&mut self) -> Option<ArgToken<'a>> {
        let raw = self.args.get(self.index)?.as_str();
        self.index += 1;

        if self.positional_only {
            return Some(ArgToken::Positional(raw));
        }

        if raw == "--" {
            self.positional_only = true;
            return self.next_token();
        }

        if raw.starts_with("--") {
            if let Some((name, val)) = raw.split_once('=') {
                return Some(ArgToken::Flag {
                    name,
                    inline_value: Some(val),
                });
            }
            return Some(ArgToken::Flag {
                name: raw,
                inline_value: None,
            });
        }

        if raw.starts_with('-') && raw.len() > 1 {
            return Some(ArgToken::Flag {
                name: raw,
                inline_value: None,
            });
        }

        Some(ArgToken::Positional(raw))
    }

    /// Return the next raw argument without advancing the parser cursor.
    pub fn peek(&self) -> Option<&'a str> {
        self.args.get(self.index).map(String::as_str)
    }

    /// Consume and return all remaining raw arguments verbatim.
    pub fn take_rest(&mut self) -> &'a [String] {
        let rest = &self.args[self.index..];
        self.index = self.args.len();
        rest
    }

    /// Consume the value for an option flag, using its inline `=value` if present or the
    /// next raw argument otherwise.
    pub fn take_value(
        &mut self,
        flag: &str,
        inline_value: Option<&'a str>,
        expected: Option<&str>,
    ) -> Result<&'a str, String> {
        if let Some(val) = inline_value {
            return Ok(val);
        }
        if let Some(val) = self.args.get(self.index) {
            self.index += 1;
            return Ok(val.as_str());
        }
        match expected {
            Some(exp) => Err(format!("missing value for {flag} (expected {exp})")),
            None => Err(format!("missing value for {flag}")),
        }
    }

    /// Reject an unexpected inline `=value` on a boolean or valueless flag.
    pub fn reject_value(flag: &str, inline_value: Option<&str>) -> Result<(), String> {
        if inline_value.is_some() {
            return Err(format!("flag '{flag}' does not take a value"));
        }
        Ok(())
    }

    /// Return whether `flag` is a standard help flag (`-h` or `--help`).
    pub fn is_help_flag(flag: &str) -> bool {
        matches!(flag, "-h" | "--help")
    }

    /// Return whether `flag` is a standard version flag (`-V` or `--version`).
    pub fn is_version_flag(flag: &str) -> bool {
        matches!(flag, "-V" | "--version")
    }

    /// Return whether `flag` is a standard toolchain root alias (`--toolchain-dir` or `--prefix`).
    pub fn is_toolchain_dir_flag(flag: &str) -> bool {
        matches!(flag, "--toolchain-dir" | "--prefix")
    }

    /// Consume the directory path for a `--toolchain-dir` or `--prefix` option flag.
    pub fn take_toolchain_dir(
        &mut self,
        flag: &str,
        inline_value: Option<&'a str>,
    ) -> Result<PathBuf, String> {
        let val = self.take_value(flag, inline_value, Some("<dir>"))?;
        if val.trim().is_empty() {
            return Err(format!("empty value for {flag} (expected <dir>)"));
        }
        Ok(PathBuf::from(val))
    }
}

/// Format a standard `<tool> <version>` line.
pub fn version_line(tool_name: &str, version: &str) -> String {
    format!("{tool_name} {version}")
}

/// Write help text to `stdout`, ensuring a trailing newline.
pub fn print_help(help_text: &str) {
    if help_text.ends_with('\n') {
        print!("{help_text}");
    } else {
        println!("{help_text}");
    }
}

/// Write version text to `stdout`.
pub fn print_version(tool_name: &str, version: &str) {
    println!("{}", version_line(tool_name, version));
}

/// Write an actionable argument error and usage hint to `stderr`.
pub fn print_arg_error(tool_name: &str, msg: &str, usage_line: &str) {
    eprintln!("{tool_name}: error: {msg}");
    eprintln!("Usage: {usage_line}");
    eprintln!("Try '{tool_name} --help' for more information.");
}

/// Locate the RustAuto repository root at runtime by walking up from `start_dir`
/// until a directory containing both `Cargo.toml` and `targets/` is found.
pub fn discover_repo_root(start_dir: &Path) -> Result<PathBuf, String> {
    for candidate in start_dir.ancestors() {
        if candidate.join("Cargo.toml").is_file() && candidate.join("targets").is_dir() {
            return Ok(candidate.to_path_buf());
        }
    }
    Err(format!(
        "could not locate RustAuto repository root from '{}' (expected a directory containing Cargo.toml and targets/; pass --root <path>)",
        start_dir.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn svec(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    fn unique_temp_dir(prefix: &str) -> PathBuf {
        let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "rustauto_cli_test_{}_{}_{}",
            std::process::id(),
            id,
            prefix
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn normalizes_equals_flags_and_separate_values() {
        let args = svec(&[
            "--root=/tmp/repo",
            "--max-stack",
            "1024",
            "--empty=",
            "-h",
            "-V",
            "pos1",
            "-",
        ]);
        let mut p = ArgParser::new(&args);

        assert_eq!(
            p.next_token(),
            Some(ArgToken::Flag {
                name: "--root",
                inline_value: Some("/tmp/repo"),
            })
        );
        assert_eq!(
            p.take_value("--root", Some("/tmp/repo"), None),
            Ok("/tmp/repo")
        );

        assert_eq!(
            p.next_token(),
            Some(ArgToken::Flag {
                name: "--max-stack",
                inline_value: None,
            })
        );
        assert_eq!(
            p.take_value("--max-stack", None, Some("<bytes>")),
            Ok("1024")
        );

        assert_eq!(
            p.next_token(),
            Some(ArgToken::Flag {
                name: "--empty",
                inline_value: Some(""),
            })
        );
        assert_eq!(p.take_value("--empty", Some(""), None), Ok(""));

        assert_eq!(
            p.next_token(),
            Some(ArgToken::Flag {
                name: "-h",
                inline_value: None,
            })
        );
        assert_eq!(
            p.next_token(),
            Some(ArgToken::Flag {
                name: "-V",
                inline_value: None,
            })
        );
        assert_eq!(p.next_token(), Some(ArgToken::Positional("pos1")));
        assert_eq!(p.next_token(), Some(ArgToken::Positional("-")));
        assert_eq!(p.next_token(), None);
    }

    #[test]
    fn double_dash_switches_to_positional_only() {
        let args = svec(&["--no-strict", "--", "-weird.elf", "--help", "--"]);
        let mut p = ArgParser::new(&args);

        assert_eq!(
            p.next_token(),
            Some(ArgToken::Flag {
                name: "--no-strict",
                inline_value: None,
            })
        );
        assert_eq!(p.next_token(), Some(ArgToken::Positional("-weird.elf")));
        assert_eq!(p.next_token(), Some(ArgToken::Positional("--help")));
        assert_eq!(p.next_token(), Some(ArgToken::Positional("--")));
        assert_eq!(p.next_token(), None);
    }

    #[test]
    fn missing_value_and_reject_value_errors() {
        let args = svec(&["--root"]);
        let mut p = ArgParser::new(&args);
        let _ = p.next_token();
        assert_eq!(
            p.take_value("--root", None, Some("<path>")),
            Err("missing value for --root (expected <path>)".to_string())
        );
        assert_eq!(
            p.take_value("--root", None, None),
            Err("missing value for --root".to_string())
        );
        assert_eq!(
            ArgParser::reject_value("--strict", Some("true")),
            Err("flag '--strict' does not take a value".to_string())
        );
        assert_eq!(ArgParser::reject_value("--strict", None), Ok(()));
    }

    #[test]
    fn discover_repo_root_walks_up_and_errors_outside_repo() {
        let base = unique_temp_dir("repo_root");
        let nested = base.join("crates").join("rustauto-targets").join("src");
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir_all(base.join("targets")).unwrap();
        fs::write(base.join("Cargo.toml"), "[workspace]\n").unwrap();
        // Nested Cargo.toml without targets/ should not falsely match.
        fs::write(
            base.join("crates")
                .join("rustauto-targets")
                .join("Cargo.toml"),
            "[package]\n",
        )
        .unwrap();

        let found = discover_repo_root(&nested).unwrap();
        assert_eq!(found, base);

        let outside = unique_temp_dir("outside_repo");
        let err = discover_repo_root(&outside).unwrap_err();
        assert!(
            err.contains("could not locate RustAuto repository root"),
            "err={err}"
        );

        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn toolchain_dir_flag_helper_accepts_both_aliases() {
        assert!(ArgParser::is_toolchain_dir_flag("--toolchain-dir"));
        assert!(ArgParser::is_toolchain_dir_flag("--prefix"));
        assert!(!ArgParser::is_toolchain_dir_flag("--root"));

        let args = svec(&[
            "--toolchain-dir",
            "/opt/tc1",
            "--prefix=/opt/tc2",
            "--toolchain-dir=/opt/tc3",
            "--prefix",
            "/opt/tc4",
        ]);
        let mut p = ArgParser::new(&args);

        let mut parsed = Vec::new();
        while let Some(tok) = p.next_token() {
            match tok {
                ArgToken::Flag { name, inline_value } if ArgParser::is_toolchain_dir_flag(name) => {
                    parsed.push(p.take_toolchain_dir(name, inline_value).unwrap());
                }
                other => panic!("unexpected token: {other:?}"),
            }
        }
        assert_eq!(
            parsed,
            vec![
                PathBuf::from("/opt/tc1"),
                PathBuf::from("/opt/tc2"),
                PathBuf::from("/opt/tc3"),
                PathBuf::from("/opt/tc4"),
            ]
        );

        let missing = svec(&["--prefix"]);
        let mut pm = ArgParser::new(&missing);
        let _ = pm.next_token();
        assert_eq!(
            pm.take_toolchain_dir("--prefix", None),
            Err("missing value for --prefix (expected <dir>)".to_string())
        );

        let empty = svec(&["--toolchain-dir="]);
        let mut pe = ArgParser::new(&empty);
        let _ = pe.next_token();
        assert_eq!(
            pe.take_toolchain_dir("--toolchain-dir", Some("")),
            Err("empty value for --toolchain-dir (expected <dir>)".to_string())
        );
    }

    #[test]
    fn peek_and_take_rest_work_before_and_after_double_dash() {
        let args = svec(&["--flag", "value", "--", "-tool", "--help"]);
        let mut p = ArgParser::new(&args);

        assert_eq!(p.peek(), Some("--flag"));
        assert_eq!(
            p.next_token(),
            Some(ArgToken::Flag {
                name: "--flag",
                inline_value: None,
            })
        );
        assert_eq!(p.peek(), Some("value"));
        assert_eq!(p.take_value("--flag", None, None), Ok("value"));
        assert_eq!(p.peek(), Some("--"));

        let mut before_dd = p.clone();
        assert_eq!(before_dd.take_rest(), &svec(&["--", "-tool", "--help"])[..]);
        assert_eq!(before_dd.peek(), None);
        assert_eq!(before_dd.next_token(), None);
        assert!(before_dd.take_rest().is_empty());

        assert_eq!(p.next_token(), Some(ArgToken::Positional("-tool")));
        assert_eq!(p.peek(), Some("--help"));
        assert_eq!(p.take_rest(), &svec(&["--help"])[..]);
        assert_eq!(p.peek(), None);
        assert_eq!(p.next_token(), None);
    }
}
