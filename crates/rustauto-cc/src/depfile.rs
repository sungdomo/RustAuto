use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;

use crate::Error;

/// Parse a Make-format dependency file (`.d`) emitted by Clang (`-MD -MF`) or `bindgen`
/// (`--depfile`) and return a deduplicated, sorted list of prerequisite paths.
///
/// Handles:
/// - Backslash line continuations (`\` followed by `\n` or `\r\n`)
/// - Escaped spaces (`\ `) and Make escapes (`\#`, `\:`, `\\`, `$$`)
/// - Multiple rules and empty/phony rules (e.g. `header.h:`)
pub fn parse_depfile(contents: &str) -> Vec<String> {
    let logical_lines = join_continuations(contents);
    let mut deps = BTreeSet::new();

    for line in logical_lines {
        let Some(rhs) = split_rule_prerequisites(&line) else {
            continue;
        };
        for token in tokenize_prerequisites(rhs) {
            if !token.is_empty() {
                deps.insert(token);
            }
        }
    }

    deps.into_iter().collect()
}

/// Read and parse a Make-format dependency file from disk.
///
/// Returns an empty list if the file does not exist (`ErrorKind::NotFound`),
/// allowing mock compilers/bindgen wrappers that do not emit `.d` files to succeed.
pub fn read_depfile(path: &Path) -> Result<Vec<String>, Error> {
    match fs::read_to_string(path) {
        Ok(contents) => Ok(parse_depfile(&contents)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(source) => Err(Error::Io {
            context: format!("reading depfile '{}'", path.display()),
            source,
        }),
    }
}

/// Join backslash-newline (`\` + `\n` or `\r\n`) line continuations into logical lines.
fn join_continuations(contents: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let bytes = contents.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'\\' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                current.push(' ');
                i += 2;
                continue;
            }
            if i + 2 < bytes.len() && bytes[i + 1] == b'\r' && bytes[i + 2] == b'\n' {
                current.push(' ');
                i += 3;
                continue;
            }
        }
        if bytes[i] == b'\n' {
            lines.push(std::mem::take(&mut current));
            i += 1;
            continue;
        }
        if bytes[i] == b'\r' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                lines.push(std::mem::take(&mut current));
                i += 2;
                continue;
            }
            lines.push(std::mem::take(&mut current));
            i += 1;
            continue;
        }
        // Advance one full UTF-8 char.
        let ch = contents[i..].chars().next().unwrap();
        current.push(ch);
        i += ch.len_utf8();
    }

    if !current.is_empty() {
        lines.push(current);
    }

    lines
}

/// Split a logical Make rule line into the prerequisites slice after the unescaped `:`
/// separator (followed by whitespace or end-of-line).
fn split_rule_prerequisites(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }

    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == b':' {
            let next_is_sep =
                i + 1 == bytes.len() || matches!(bytes[i + 1], b' ' | b'\t' | b'\r' | b'\n');
            if next_is_sep {
                return Some(&line[i + 1..]);
            }
        }
        i += 1;
    }
    None
}

/// Tokenize the prerequisites portion of a Make depfile rule, handling escaped spaces
/// and Make escape sequences.
fn tokenize_prerequisites(rhs: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut chars = rhs.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            ' ' | '\t' | '\r' | '\n' => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            '\\' => match chars.peek().copied() {
                Some(' ' | '\t' | '#' | ':' | '\\') => {
                    current.push(chars.next().unwrap());
                }
                Some(_) => {
                    current.push('\\');
                }
                None => {
                    current.push('\\');
                }
            },
            '$' => {
                if chars.peek() == Some(&'$') {
                    chars.next();
                    current.push('$');
                } else {
                    current.push('$');
                }
            }
            _ => current.push(ch),
        }
    }

    if !current.is_empty() {
        tokens.push(current);
    }

    tokens
}
