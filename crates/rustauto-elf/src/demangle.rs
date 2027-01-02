//! Zero-dependency symbol demangler for Rust v0 (`_R...`), Rust legacy (`_ZN...E`),
//! and common C++ Itanium (`_Z...`) mangled symbols, plus Rust crate-name extraction.
//!
//! Designed for offline ELF32 automotive firmware analysis without external crate
//! dependencies. All parsers enforce strict recursion-depth and output-length bounds
//! so malformed or adversarial symbol names never panic or cause exponential blowup.

use std::borrow::Cow;
use std::fmt::Write as _;

const MAX_RECURSION_DEPTH: usize = 64;
const MAX_OUTPUT_LEN: usize = 4096;
const MAX_PARSE_STEPS: usize = 4096;

/// Detected mangling scheme for a symbol name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolMangling {
    RustV0,
    RustLegacy,
    ItaniumCpp,
    Unknown,
}

/// Demangle a raw ELF symbol name if it uses Rust v0, Rust legacy, or common C++
/// Itanium mangling. Returns `None` for unmangled C/assembly names or malformed input.
#[must_use]
pub fn demangle_symbol(raw: &str) -> Option<String> {
    if raw.is_empty() {
        return None;
    }

    let (base, suffix) = split_symbol_suffix(raw);

    if let Some(rest) = base.strip_prefix("_R").or_else(|| base.strip_prefix("__R"))
        && let Some(demangled) = demangle_rust_v0(rest)
    {
        return Some(append_non_llvm_suffix(demangled, suffix));
    }

    if let Some(rest) = base
        .strip_prefix("_ZN")
        .or_else(|| base.strip_prefix("__ZN"))
        && let Some(demangled) = demangle_rust_legacy(rest)
    {
        return Some(append_non_llvm_suffix(demangled, suffix));
    }

    if let Some(rest) = base.strip_prefix("_Z").or_else(|| base.strip_prefix("__Z"))
        && let Some(demangled) = demangle_itanium_cpp(rest)
    {
        return Some(append_non_llvm_suffix(demangled, suffix));
    }

    None
}

/// Return the demangled symbol name when possible, otherwise borrow `raw` unchanged.
#[must_use]
pub fn demangle_or_raw(raw: &str) -> Cow<'_, str> {
    match demangle_symbol(raw) {
        Some(demangled) => Cow::Owned(demangled),
        None => Cow::Borrowed(raw),
    }
}

/// Demangle a symbol that may carry a disambiguation suffix such as `@0x80001000`
/// or `@sec2` (used by `rustauto-stack-analyzer`).
#[must_use]
pub fn demangle_with_suffix(raw: &str) -> Cow<'_, str> {
    if let Some((base, disambig)) = raw.split_once('@')
        && let Some(demangled) = demangle_symbol(base)
    {
        return Cow::Owned(format!("{demangled}@{disambig}"));
    }
    demangle_or_raw(raw)
}

/// Extract the leading Rust crate name from a Rust v0 or Rust legacy mangled symbol.
///
/// Returns `None` for C, assembly, C++ Itanium, or malformed symbols.
#[must_use]
pub fn extract_crate_name(raw: &str) -> Option<String> {
    if raw.is_empty() {
        return None;
    }

    let (base, _) = split_symbol_suffix(raw);

    if let Some(rest) = base.strip_prefix("_R").or_else(|| base.strip_prefix("__R")) {
        return extract_rust_v0_crate(rest);
    }

    if let Some(rest) = base
        .strip_prefix("_ZN")
        .or_else(|| base.strip_prefix("__ZN"))
    {
        return extract_rust_legacy_crate(rest);
    }

    None
}

/// Detect the mangling scheme of a raw symbol name.
#[must_use]
pub fn detect_mangling(raw: &str) -> SymbolMangling {
    let (base, _) = split_symbol_suffix(raw);
    if let Some(rest) = base.strip_prefix("_R").or_else(|| base.strip_prefix("__R"))
        && demangle_rust_v0(rest).is_some()
    {
        return SymbolMangling::RustV0;
    }
    if let Some(rest) = base
        .strip_prefix("_ZN")
        .or_else(|| base.strip_prefix("__ZN"))
        && parse_rust_legacy_segments(rest).is_some()
    {
        return SymbolMangling::RustLegacy;
    }
    if let Some(rest) = base.strip_prefix("_Z").or_else(|| base.strip_prefix("__Z"))
        && demangle_itanium_cpp(rest).is_some()
    {
        return SymbolMangling::ItaniumCpp;
    }
    SymbolMangling::Unknown
}

fn split_symbol_suffix(raw: &str) -> (&str, Option<&str>) {
    if let Some(idx) = raw.find(".llvm.") {
        return (&raw[..idx], Some(&raw[idx..]));
    }
    let bytes = raw.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'.' {
            let prev_dot = i > 0 && bytes[i - 1] == b'.';
            let next_dot = bytes.get(i + 1) == Some(&b'.');
            if !prev_dot && !next_dot {
                return (&raw[..i], Some(&raw[i..]));
            }
        }
    }
    (raw, None)
}

fn append_non_llvm_suffix(mut demangled: String, suffix: Option<&str>) -> String {
    if let Some(sfx) = suffix
        && !sfx.starts_with(".llvm.")
    {
        demangled.push_str(sfx);
    }
    demangled
}

// ============================================================================
// Rust v0 Demangler (RFC 2603)
// ============================================================================

struct V0Parser<'a> {
    input: &'a str,
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
    steps: usize,
}

impl<'a> V0Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input,
            bytes: input.as_bytes(),
            pos: 0,
            depth: 0,
            steps: 0,
        }
    }

    fn bump_step(&mut self) -> Option<()> {
        self.steps += 1;
        if self.steps > MAX_PARSE_STEPS {
            return None;
        }
        Some(())
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn next_byte(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn eat(&mut self, expected: u8) -> bool {
        if self.peek() == Some(expected) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn parse_decimal(&mut self) -> Option<usize> {
        let start = self.pos;
        let first = self.peek()?;
        if !first.is_ascii_digit() {
            return None;
        }
        self.pos += 1;
        if first == b'0' {
            return Some(0);
        }
        let mut val = usize::from(first - b'0');
        while let Some(b) = self.peek() {
            if !b.is_ascii_digit() {
                break;
            }
            self.pos += 1;
            val = val.checked_mul(10)?.checked_add(usize::from(b - b'0'))?;
        }
        if self.pos == start { None } else { Some(val) }
    }

    fn parse_base62(&mut self) -> Option<u64> {
        if self.eat(b'_') {
            return Some(0);
        }
        let mut val = 0u64;
        let mut digits = 0usize;
        while let Some(b) = self.next_byte() {
            if b == b'_' {
                return if digits > 0 { val.checked_add(1) } else { None };
            }
            let d = match b {
                b'0'..=b'9' => u64::from(b - b'0'),
                b'a'..=b'z' => u64::from(b - b'a') + 10,
                b'A'..=b'Z' => u64::from(b - b'A') + 36,
                _ => return None,
            };
            val = val.checked_mul(62)?.checked_add(d)?;
            digits += 1;
        }
        None
    }

    fn parse_opt_disambiguator(&mut self) -> Option<u64> {
        if self.eat(b's') {
            self.parse_base62()
        } else {
            Some(0)
        }
    }

    fn parse_ident(&mut self) -> Option<(u64, String)> {
        self.bump_step()?;
        let disambig = self.parse_opt_disambiguator()?;
        let is_punycode = self.eat(b'u');
        let len = self.parse_decimal()?;
        if len > MAX_OUTPUT_LEN {
            return None;
        }
        // Optional `_` separator if the identifier starts with a digit or `_`.
        let _ = self.eat(b'_');
        let end = self.pos.checked_add(len)?;
        let raw_ident = self.input.get(self.pos..end)?;
        self.pos = end;
        let decoded = if is_punycode {
            decode_punycode_rust(raw_ident)?
        } else {
            raw_ident.to_string()
        };
        Some((disambig, decoded))
    }

    fn with_backref<T>(&mut self, f: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        self.bump_step()?;
        if self.depth >= MAX_RECURSION_DEPTH {
            return None;
        }
        let backref_pos = usize::try_from(self.parse_base62()?).ok()?;
        if backref_pos >= self.pos
            || backref_pos >= self.bytes.len()
            || !self.input.is_char_boundary(backref_pos)
        {
            return None;
        }
        let saved_pos = self.pos;
        self.pos = backref_pos;
        self.depth += 1;
        let res = f(self);
        self.depth -= 1;
        self.pos = saved_pos;
        res
    }

    fn check_out_len(out: &str) -> Option<()> {
        if out.len() <= MAX_OUTPUT_LEN {
            Some(())
        } else {
            None
        }
    }

    fn parse_path(&mut self, out: &mut String, in_value: bool) -> Option<()> {
        self.bump_step()?;
        if self.depth >= MAX_RECURSION_DEPTH {
            return None;
        }
        self.depth += 1;
        let res = self.parse_path_inner(out, in_value);
        self.depth -= 1;
        Self::check_out_len(out)?;
        res
    }

    fn parse_path_inner(&mut self, out: &mut String, in_value: bool) -> Option<()> {
        let tag = self.next_byte()?;
        match tag {
            b'C' => {
                let (_, name) = self.parse_ident()?;
                out.push_str(&name);
                Some(())
            }
            b'M' => {
                // Inherent impl: <impl-path> <type>
                self.skip_impl_path()?;
                out.push('<');
                self.parse_type(out)?;
                out.push('>');
                Some(())
            }
            b'X' => {
                // Trait impl: <impl-path> <type> <trait-path>
                self.skip_impl_path()?;
                out.push('<');
                self.parse_type(out)?;
                out.push_str(" as ");
                self.parse_path(out, false)?;
                out.push('>');
                Some(())
            }
            b'Y' => {
                // Trait definition: <type> <trait-path>
                out.push('<');
                self.parse_type(out)?;
                out.push_str(" as ");
                self.parse_path(out, false)?;
                out.push('>');
                Some(())
            }
            b'N' => {
                let ns = self.next_byte()?;
                if !ns.is_ascii_alphabetic() {
                    return None;
                }
                self.parse_path(out, in_value)?;
                let (disambig, ident) = self.parse_ident()?;
                match ns {
                    b'C' => {
                        out.push_str("::{closure");
                        if !ident.is_empty() {
                            out.push(':');
                            out.push_str(&ident);
                        }
                        let _ = write!(out, "#{disambig}}}");
                    }
                    b'S' => {
                        out.push_str("::{shim:");
                        out.push_str(&ident);
                        let _ = write!(out, "#{disambig}}}");
                    }
                    ns if ns.is_ascii_uppercase() => {
                        let _ = write!(out, "::{{{}", ns as char);
                        if !ident.is_empty() {
                            out.push(':');
                            out.push_str(&ident);
                        }
                        let _ = write!(out, "#{disambig}}}");
                    }
                    _ => {
                        if !ident.is_empty() {
                            out.push_str("::");
                            out.push_str(&ident);
                        }
                    }
                }
                Some(())
            }
            b'I' => {
                self.parse_path(out, in_value)?;
                if in_value {
                    out.push_str("::<");
                } else {
                    out.push('<');
                }
                let mut first = true;
                while !self.eat(b'E') {
                    self.bump_step()?;
                    if !first {
                        out.push_str(", ");
                    }
                    first = false;
                    self.parse_generic_arg(out)?;
                    Self::check_out_len(out)?;
                }
                out.push('>');
                Some(())
            }
            b'B' => self.with_backref(|p| p.parse_path(out, in_value)),
            _ => None,
        }
    }

    fn skip_impl_path(&mut self) -> Option<()> {
        let _ = self.parse_opt_disambiguator()?;
        let mut scratch = String::new();
        self.parse_path(&mut scratch, false)
    }

    fn parse_generic_arg(&mut self, out: &mut String) -> Option<()> {
        match self.peek()? {
            b'L' => {
                self.pos += 1;
                let idx = self.parse_base62()?;
                if idx == 0 {
                    out.push_str("'_");
                } else {
                    let _ = write!(out, "'a{idx}");
                }
                Some(())
            }
            b'K' => {
                self.pos += 1;
                self.parse_const(out)
            }
            _ => self.parse_type(out),
        }
    }

    fn parse_const(&mut self, out: &mut String) -> Option<()> {
        self.bump_step()?;
        if self.depth >= MAX_RECURSION_DEPTH {
            return None;
        }
        self.depth += 1;
        let res = self.parse_const_inner(out);
        self.depth -= 1;
        Self::check_out_len(out)?;
        res
    }

    fn parse_const_inner(&mut self, out: &mut String) -> Option<()> {
        match self.peek()? {
            b'p' => {
                self.pos += 1;
                out.push('_');
                Some(())
            }
            b'B' => {
                self.pos += 1;
                self.with_backref(|p| p.parse_const(out))
            }
            _ => {
                let mut ty_buf = String::new();
                self.parse_type(&mut ty_buf)?;
                let neg = self.eat(b'n');
                let start = self.pos;
                while let Some(b) = self.peek() {
                    if b == b'_' {
                        break;
                    }
                    if !b.is_ascii_hexdigit() {
                        return None;
                    }
                    self.pos += 1;
                }
                let hex = self.input.get(start..self.pos)?;
                if !self.eat(b'_') || hex.is_empty() || hex.len() > MAX_OUTPUT_LEN {
                    return None;
                }
                if ty_buf == "bool" {
                    match hex {
                        "0" => out.push_str("false"),
                        "1" => out.push_str("true"),
                        _ => {
                            out.push_str("0x");
                            out.push_str(hex);
                        }
                    }
                } else if let Ok(val) = u128::from_str_radix(hex, 16) {
                    if neg {
                        out.push('-');
                    }
                    let _ = write!(out, "{val}");
                } else {
                    if neg {
                        out.push('-');
                    }
                    out.push_str("0x");
                    out.push_str(hex);
                }
                Some(())
            }
        }
    }

    fn parse_type(&mut self, out: &mut String) -> Option<()> {
        self.bump_step()?;
        if self.depth >= MAX_RECURSION_DEPTH {
            return None;
        }
        self.depth += 1;
        let res = self.parse_type_inner(out);
        self.depth -= 1;
        Self::check_out_len(out)?;
        res
    }

    fn parse_type_inner(&mut self, out: &mut String) -> Option<()> {
        let tag = self.peek()?;
        if let Some(basic) = match tag {
            b'a' => Some("i8"),
            b'b' => Some("bool"),
            b'c' => Some("char"),
            b'd' => Some("f64"),
            b'e' => Some("str"),
            b'f' => Some("f32"),
            b'h' => Some("u8"),
            b'i' => Some("isize"),
            b'j' => Some("usize"),
            b'l' => Some("i32"),
            b'm' => Some("u32"),
            b'n' => Some("i128"),
            b'o' => Some("u128"),
            b'p' => Some("_"),
            b's' => Some("i16"),
            b't' => Some("u16"),
            b'u' => Some("()"),
            b'v' => Some("..."),
            b'x' => Some("i64"),
            b'y' => Some("u64"),
            b'z' => Some("!"),
            _ => None,
        } {
            self.pos += 1;
            out.push_str(basic);
            return Some(());
        }

        match tag {
            b'A' => {
                self.pos += 1;
                out.push('[');
                self.parse_type(out)?;
                out.push_str("; ");
                self.parse_const(out)?;
                out.push(']');
                Some(())
            }
            b'S' => {
                self.pos += 1;
                out.push('[');
                self.parse_type(out)?;
                out.push(']');
                Some(())
            }
            b'T' => {
                self.pos += 1;
                out.push('(');
                let mut count = 0usize;
                while !self.eat(b'E') {
                    self.bump_step()?;
                    if count > 0 {
                        out.push_str(", ");
                    }
                    self.parse_type(out)?;
                    count += 1;
                    Self::check_out_len(out)?;
                }
                if count == 1 {
                    out.push(',');
                }
                out.push(')');
                Some(())
            }
            b'R' | b'Q' => {
                self.pos += 1;
                out.push('&');
                if self.eat(b'L') {
                    let lt = self.parse_base62()?;
                    if lt != 0 {
                        let _ = write!(out, "'a{lt} ");
                    }
                }
                if tag == b'Q' {
                    out.push_str("mut ");
                }
                self.parse_type(out)
            }
            b'P' => {
                self.pos += 1;
                out.push_str("*const ");
                self.parse_type(out)
            }
            b'O' => {
                self.pos += 1;
                out.push_str("*mut ");
                self.parse_type(out)
            }
            b'F' => {
                self.pos += 1;
                self.parse_fn_sig(out)
            }
            b'D' => {
                self.pos += 1;
                out.push_str("dyn ");
                if self.eat(b'G') {
                    let _ = self.parse_base62()?;
                }
                let mut first = true;
                while !self.eat(b'E') {
                    self.bump_step()?;
                    if !first {
                        out.push_str(" + ");
                    }
                    first = false;
                    self.parse_path(out, false)?;
                    Self::check_out_len(out)?;
                    while self.eat(b'p') {
                        self.bump_step()?;
                        let (_, assoc) = self.parse_ident()?;
                        out.push_str(", ");
                        out.push_str(&assoc);
                        out.push_str(" = ");
                        self.parse_type(out)?;
                        Self::check_out_len(out)?;
                    }
                }
                if self.eat(b'L') {
                    let lt = self.parse_base62()?;
                    if lt != 0 {
                        let _ = write!(out, " + 'a{lt}");
                    }
                }
                Some(())
            }
            b'B' => {
                self.pos += 1;
                self.with_backref(|p| p.parse_type(out))
            }
            _ => self.parse_path(out, false),
        }
    }

    fn parse_fn_sig(&mut self, out: &mut String) -> Option<()> {
        if self.eat(b'G') {
            let _ = self.parse_base62()?;
        }
        if self.eat(b'U') {
            out.push_str("unsafe ");
        }
        if self.eat(b'K') {
            if self.eat(b'C') {
                out.push_str("extern \"C\" ");
            } else {
                let (_, abi) = self.parse_ident()?;
                let _ = write!(out, "extern \"{abi}\" ");
            }
        }
        out.push_str("fn(");
        let mut first = true;
        while !self.eat(b'E') {
            self.bump_step()?;
            if !first {
                out.push_str(", ");
            }
            first = false;
            self.parse_type(out)?;
            Self::check_out_len(out)?;
        }
        out.push(')');
        let mut ret = String::new();
        self.parse_type(&mut ret)?;
        if ret != "()" {
            out.push_str(" -> ");
            out.push_str(&ret);
        }
        Self::check_out_len(out)?;
        Some(())
    }

    fn extract_crate_from_path(&mut self) -> Option<String> {
        self.bump_step()?;
        if self.depth >= MAX_RECURSION_DEPTH {
            return None;
        }
        self.depth += 1;
        let res = self.extract_crate_from_path_inner();
        self.depth -= 1;
        res
    }

    fn extract_crate_from_path_inner(&mut self) -> Option<String> {
        let tag = self.next_byte()?;
        match tag {
            b'C' => {
                let (_, name) = self.parse_ident()?;
                if name.is_empty() { None } else { Some(name) }
            }
            b'M' | b'X' => {
                let _ = self.parse_opt_disambiguator()?;
                self.extract_crate_from_path()
            }
            b'Y' => {
                let mut scratch = String::new();
                self.parse_type(&mut scratch)?;
                self.extract_crate_from_path()
            }
            b'N' => {
                let ns = self.next_byte()?;
                if !ns.is_ascii_alphabetic() {
                    return None;
                }
                self.extract_crate_from_path()
            }
            b'I' => self.extract_crate_from_path(),
            b'B' => self.with_backref(|p| p.extract_crate_from_path()),
            _ => None,
        }
    }
}

fn demangle_rust_v0(rest: &str) -> Option<String> {
    // Reject unknown future versions (e.g., `_R1...`).
    if rest.as_bytes().first().is_none_or(u8::is_ascii_digit) {
        return None;
    }
    let mut parser = V0Parser::new(rest);
    let mut out = String::new();
    parser.parse_path(&mut out, true)?;
    // Optional instantiating crate path at end.
    if parser.pos < parser.bytes.len() {
        let mut inst = String::new();
        parser.parse_path(&mut inst, false)?;
    }
    if parser.pos != parser.bytes.len() || out.is_empty() {
        return None;
    }
    Some(out)
}

fn extract_rust_v0_crate(rest: &str) -> Option<String> {
    if rest.as_bytes().first().is_none_or(u8::is_ascii_digit) {
        return None;
    }
    // Validate the full symbol first so malformed `_R...` inputs return None.
    demangle_rust_v0(rest)?;
    let mut parser = V0Parser::new(rest);
    parser.extract_crate_from_path()
}

/// Minimal RFC 3492 Punycode decoder for Rust v0 `u`-prefixed identifiers
/// (where `_` is used as the delimiter instead of `-`).
fn decode_punycode_rust(input: &str) -> Option<String> {
    const BASE: u32 = 36;
    const TMIN: u32 = 1;
    const TMAX: u32 = 26;
    const SKEW: u32 = 38;
    const DAMP: u32 = 700;
    const INITIAL_BIAS: u32 = 72;
    const INITIAL_N: u32 = 128;

    let (basic, encoded) = match input.rfind('_') {
        Some(idx) => (&input[..idx], &input[idx + 1..]),
        None => ("", input),
    };

    if !basic.is_ascii() {
        return None;
    }
    let mut output: Vec<char> = basic.chars().collect();
    let mut n = INITIAL_N;
    let mut i = 0u32;
    let mut bias = INITIAL_BIAS;

    let mut enc_bytes = encoded.as_bytes().iter().copied().peekable();
    while enc_bytes.peek().is_some() {
        let old_i = i;
        let mut w = 1u32;
        let mut k = BASE;
        loop {
            let b = enc_bytes.next()?;
            let digit = match b {
                b'a'..=b'z' => u32::from(b - b'a'),
                b'0'..=b'9' => u32::from(b - b'0') + 26,
                _ => return None,
            };
            i = i.checked_add(digit.checked_mul(w)?)?;
            let t = if k <= bias {
                TMIN
            } else if k >= bias + TMAX {
                TMAX
            } else {
                k - bias
            };
            if digit < t {
                break;
            }
            w = w.checked_mul(BASE - t)?;
            k = k.checked_add(BASE)?;
        }

        let out_len_plus_1 = u32::try_from(output.len() + 1).ok()?;
        bias = {
            let mut delta = if old_i == 0 {
                (i - old_i) / DAMP
            } else {
                (i - old_i) / 2
            };
            delta += delta / out_len_plus_1;
            let mut k_adapt = 0u32;
            while delta > ((BASE - TMIN) * TMAX) / 2 {
                delta /= BASE - TMIN;
                k_adapt += BASE;
            }
            k_adapt + (((BASE - TMIN + 1) * delta) / (delta + SKEW))
        };

        n = n.checked_add(i / out_len_plus_1)?;
        i %= out_len_plus_1;
        let ch = char::from_u32(n)?;
        let insert_idx = usize::try_from(i).ok()?;
        if insert_idx > output.len() || output.len() >= MAX_OUTPUT_LEN {
            return None;
        }
        output.insert(insert_idx, ch);
        i = i.checked_add(1)?;
    }

    Some(output.into_iter().collect())
}

// ============================================================================
// Rust Legacy Demangler (_ZN...E)
// ============================================================================

fn is_rust_legacy_hash(seg: &str) -> bool {
    seg.len() == 17 && seg.starts_with('h') && seg.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}

fn has_rust_legacy_escapes(seg: &str) -> bool {
    seg.contains("..")
        || seg.contains("$LT$")
        || seg.contains("$GT$")
        || seg.contains("$SP$")
        || seg.contains("$BP$")
        || seg.contains("$RF$")
        || seg.contains("$LP$")
        || seg.contains("$RP$")
        || seg.contains("$C$")
        || seg.contains("$u")
}

fn parse_rust_legacy_segments(rest: &str) -> Option<(Vec<&str>, bool)> {
    let bytes = rest.as_bytes();
    let mut pos = 0usize;
    let mut segments = Vec::new();
    while pos < bytes.len() && bytes[pos] != b'E' {
        if !bytes[pos].is_ascii_digit() {
            return None;
        }
        let mut len = 0usize;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            len = len
                .checked_mul(10)?
                .checked_add(usize::from(bytes[pos] - b'0'))?;
            pos += 1;
        }
        if len == 0 {
            return None;
        }
        let end = pos.checked_add(len)?;
        let seg = rest.get(pos..end)?;
        segments.push(seg);
        pos = end;
    }
    if pos + 1 != bytes.len() || bytes.get(pos) != Some(&b'E') || segments.is_empty() {
        return None;
    }

    let has_hash = segments.len() >= 2 && is_rust_legacy_hash(segments[segments.len() - 1]);
    let has_escapes = segments.iter().any(|s| has_rust_legacy_escapes(s));
    if !has_hash && !has_escapes {
        return None;
    }
    Some((segments, has_hash))
}

fn unescape_rust_legacy_segment(seg: &str) -> String {
    let s = seg.strip_prefix("_$").map_or(seg, |_| &seg[1..]);
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'.' && bytes.get(i + 1) == Some(&b'.') {
            out.push_str("::");
            i += 2;
        } else if bytes[i] == b'$' {
            if let Some(rel_end) = s[i + 1..].find('$') {
                let token = &s[i + 1..i + 1 + rel_end];
                let replaced = match token {
                    "SP" => Some('@'),
                    "BP" => Some('*'),
                    "RF" => Some('&'),
                    "LT" => Some('<'),
                    "GT" => Some('>'),
                    "LP" => Some('('),
                    "RP" => Some(')'),
                    "C" => Some(','),
                    other => other
                        .strip_prefix('u')
                        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                        .and_then(char::from_u32),
                };
                if let Some(ch) = replaced {
                    out.push(ch);
                    i += rel_end + 2;
                    continue;
                }
            }
            out.push('$');
            i += 1;
        } else {
            let Some(ch) = s.get(i..).and_then(|tail| tail.chars().next()) else {
                break;
            };
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn demangle_rust_legacy(rest: &str) -> Option<String> {
    let (mut segments, has_hash) = parse_rust_legacy_segments(rest)?;
    if has_hash {
        segments.pop();
    }
    if segments.is_empty() {
        return None;
    }
    let mut out = String::new();
    for (idx, seg) in segments.iter().enumerate() {
        if idx > 0 {
            out.push_str("::");
        }
        out.push_str(&unescape_rust_legacy_segment(seg));
        if out.len() > MAX_OUTPUT_LEN {
            return None;
        }
    }
    Some(out)
}

fn extract_rust_legacy_crate(rest: &str) -> Option<String> {
    let (segments, _) = parse_rust_legacy_segments(rest)?;
    let first = unescape_rust_legacy_segment(segments.first()?);
    extract_crate_from_unescaped_segment(&first)
}

fn extract_crate_from_unescaped_segment(seg: &str) -> Option<String> {
    let trimmed = seg.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(inner) = trimmed.strip_prefix('<') {
        // e.g. "<my_crate::Type as core::fmt::Debug>" or "<&mut my_crate::Foo as ...>"
        let ty_part = inner.split(" as ").next().unwrap_or(inner);
        let cleaned = ty_part
            .trim_start_matches(['&', '*', '(', '['])
            .trim_start_matches("mut ")
            .trim_start_matches("const ")
            .trim_start_matches("dyn ")
            .trim();
        let candidate = cleaned.split("::").next().unwrap_or(cleaned).trim();
        let ident = candidate
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .next()
            .unwrap_or("");
        if is_valid_crate_ident(ident) {
            return Some(ident.to_string());
        }
        // Fallback: check the trait part after " as ".
        if let Some(trait_part) = inner.split(" as ").nth(1) {
            let t_cand = trait_part.trim().split("::").next().unwrap_or("");
            let t_ident = t_cand
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .next()
                .unwrap_or("");
            if is_valid_crate_ident(t_ident) {
                return Some(t_ident.to_string());
            }
        }
        return None;
    }
    let ident = trimmed.split("::").next().unwrap_or(trimmed);
    if is_valid_crate_ident(ident) {
        Some(ident.to_string())
    } else {
        None
    }
}

fn is_valid_crate_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

// ============================================================================
// Common C++ Itanium ABI Demangler (_Z...)
// ============================================================================

struct ItaniumParser<'a> {
    input: &'a str,
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
    steps: usize,
    subs: Vec<String>,
}

impl<'a> ItaniumParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input,
            bytes: input.as_bytes(),
            pos: 0,
            depth: 0,
            steps: 0,
            subs: Vec::new(),
        }
    }

    fn bump_step(&mut self) -> Option<()> {
        self.steps += 1;
        if self.steps > MAX_PARSE_STEPS {
            return None;
        }
        Some(())
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn peek2(&self) -> Option<(u8, u8)> {
        Some((*self.bytes.get(self.pos)?, *self.bytes.get(self.pos + 1)?))
    }

    fn eat(&mut self, expected: u8) -> bool {
        if self.peek() == Some(expected) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn push_sub(&mut self, s: String) -> Option<()> {
        if s.len() > MAX_OUTPUT_LEN {
            return None;
        }
        if self.subs.len() < 256 {
            self.subs.push(s);
        }
        Some(())
    }

    fn parse_source_name(&mut self) -> Option<String> {
        self.bump_step()?;
        let mut len = 0usize;
        let start = self.pos;
        while let Some(b) = self.peek() {
            if !b.is_ascii_digit() {
                break;
            }
            len = len.checked_mul(10)?.checked_add(usize::from(b - b'0'))?;
            self.pos += 1;
        }
        if self.pos == start || len == 0 || len > MAX_OUTPUT_LEN {
            return None;
        }
        let end = self.pos.checked_add(len)?;
        let name = self.input.get(self.pos..end)?.to_string();
        self.pos = end;
        Some(name)
    }

    fn parse_operator_name(&mut self) -> Option<&'static str> {
        let (a, b) = self.peek2()?;
        let op = match [a, b] {
            [b'n', b'w'] => "operator new",
            [b'n', b'a'] => "operator new[]",
            [b'd', b'l'] => "operator delete",
            [b'd', b'a'] => "operator delete[]",
            [b'p', b's'] => "operator+",
            [b'n', b'g'] => "operator-",
            [b'a', b'd'] => "operator&",
            [b'd', b'e'] => "operator*",
            [b'c', b'o'] => "operator~",
            [b'p', b'l'] => "operator+",
            [b'm', b'i'] => "operator-",
            [b'm', b'l'] => "operator*",
            [b'd', b'v'] => "operator/",
            [b'r', b'm'] => "operator%",
            [b'a', b'n'] => "operator&",
            [b'o', b'r'] => "operator|",
            [b'e', b'o'] => "operator^",
            [b'a', b'S'] => "operator=",
            [b'p', b'L'] => "operator+=",
            [b'm', b'I'] => "operator-=",
            [b'm', b'L'] => "operator*=",
            [b'd', b'V'] => "operator/=",
            [b'r', b'M'] => "operator%=",
            [b'a', b'N'] => "operator&=",
            [b'o', b'R'] => "operator|=",
            [b'e', b'O'] => "operator^=",
            [b'l', b's'] => "operator<<",
            [b'r', b's'] => "operator>>",
            [b'l', b'S'] => "operator<<=",
            [b'r', b'S'] => "operator>>=",
            [b'e', b'q'] => "operator==",
            [b'n', b'e'] => "operator!=",
            [b'l', b't'] => "operator<",
            [b'g', b't'] => "operator>",
            [b'l', b'e'] => "operator<=",
            [b'g', b'e'] => "operator>=",
            [b'n', b't'] => "operator!",
            [b'a', b'a'] => "operator&&",
            [b'o', b'o'] => "operator||",
            [b'p', b'p'] => "operator++",
            [b'm', b'm'] => "operator--",
            [b'c', b'm'] => "operator,",
            [b'p', b'm'] => "operator->*",
            [b'p', b't'] => "operator->",
            [b'c', b'l'] => "operator()",
            [b'i', b'x'] => "operator[]",
            [b'q', b'u'] => "operator?",
            _ => return None,
        };
        self.pos += 2;
        Some(op)
    }

    fn parse_substitution(&mut self) -> Option<String> {
        self.bump_step()?;
        if !self.eat(b'S') {
            return None;
        }
        match self.peek()? {
            b't' => {
                self.pos += 1;
                Some("std".to_string())
            }
            b'a' => {
                self.pos += 1;
                Some("std::allocator".to_string())
            }
            b'b' => {
                self.pos += 1;
                Some("std::basic_string".to_string())
            }
            b's' => {
                self.pos += 1;
                Some("std::string".to_string())
            }
            b'i' => {
                self.pos += 1;
                Some("std::istream".to_string())
            }
            b'o' => {
                self.pos += 1;
                Some("std::ostream".to_string())
            }
            b'd' => {
                self.pos += 1;
                Some("std::iostream".to_string())
            }
            b'_' => {
                self.pos += 1;
                self.subs.first().cloned()
            }
            b'0'..=b'9' | b'A'..=b'Z' => {
                let mut idx = 0usize;
                while let Some(b) = self.peek() {
                    if b == b'_' {
                        self.pos += 1;
                        return self.subs.get(idx + 1).cloned();
                    }
                    let d = match b {
                        b'0'..=b'9' => usize::from(b - b'0'),
                        b'A'..=b'Z' => usize::from(b - b'A') + 10,
                        _ => return None,
                    };
                    idx = idx.checked_mul(36)?.checked_add(d)?;
                    self.pos += 1;
                }
                None
            }
            _ => None,
        }
    }

    fn parse_template_args(&mut self) -> Option<String> {
        self.bump_step()?;
        if !self.eat(b'I') {
            return None;
        }
        if self.depth >= MAX_RECURSION_DEPTH {
            return None;
        }
        self.depth += 1;
        let res = self.parse_template_args_inner();
        self.depth -= 1;
        res
    }

    fn parse_template_args_inner(&mut self) -> Option<String> {
        let mut args = Vec::new();
        let mut total_len = 2usize; // '<' and '>'
        while !self.eat(b'E') {
            self.bump_step()?;
            let arg = if self.eat(b'L') {
                // Literal template argument: L<type><value>E
                let _ty = self.parse_type()?;
                let neg = self.eat(b'n');
                let start = self.pos;
                while let Some(b) = self.peek() {
                    if b == b'E' {
                        break;
                    }
                    self.pos += 1;
                }
                let val = self.input.get(start..self.pos)?;
                if !self.eat(b'E') || val.is_empty() || val.len() > MAX_OUTPUT_LEN {
                    return None;
                }
                if neg {
                    format!("-{val}")
                } else {
                    val.to_string()
                }
            } else {
                self.parse_type()?
            };
            total_len = total_len.saturating_add(arg.len() + usize::from(!args.is_empty()) * 2);
            if total_len > MAX_OUTPUT_LEN || args.len() >= 64 {
                return None;
            }
            args.push(arg);
        }
        Some(format!("<{}>", args.join(", ")))
    }

    fn parse_nested_name(&mut self) -> Option<(String, bool, bool)> {
        self.bump_step()?;
        if !self.eat(b'N') {
            return None;
        }
        let mut is_const = false;
        let mut is_volatile = false;
        while let Some(b) = self.peek() {
            match b {
                b'K' => {
                    is_const = true;
                    self.pos += 1;
                }
                b'V' => {
                    is_volatile = true;
                    self.pos += 1;
                }
                b'r' | b'R' | b'O' => {
                    self.pos += 1;
                }
                _ => break,
            }
        }

        let mut parts: Vec<String> = Vec::new();
        let mut total_len = 0usize;
        let mut last_class_name = String::new();
        while !self.eat(b'E') {
            self.bump_step()?;
            if self.pos >= self.bytes.len() {
                return None;
            }
            if self.peek() == Some(b'S') {
                let sub = self.parse_substitution()?;
                total_len =
                    total_len.saturating_add(sub.len() + usize::from(!parts.is_empty()) * 2);
                if total_len > MAX_OUTPUT_LEN {
                    return None;
                }
                if let Some(last) = sub.rsplit("::").next() {
                    last_class_name = last.to_string();
                }
                parts.push(sub);
                continue;
            }
            if self.peek() == Some(b'I') {
                let targs = self.parse_template_args()?;
                total_len = total_len.saturating_add(targs.len());
                if total_len > MAX_OUTPUT_LEN {
                    return None;
                }
                let last = parts.last_mut()?;
                last.push_str(&targs);
                if self.peek() != Some(b'E') {
                    let joined = parts.join("::");
                    self.push_sub(joined)?;
                }
                continue;
            }
            let comp = if let Some((b'C', b'1' | b'2' | b'3')) = self.peek2() {
                self.pos += 2;
                if last_class_name.is_empty() {
                    return None;
                }
                last_class_name.clone()
            } else if let Some((b'D', b'0' | b'1' | b'2')) = self.peek2() {
                self.pos += 2;
                if last_class_name.is_empty() {
                    return None;
                }
                format!("~{last_class_name}")
            } else if self.peek().is_some_and(|b| b.is_ascii_digit()) {
                let name = self.parse_source_name()?;
                last_class_name.clone_from(&name);
                name
            } else {
                self.parse_operator_name()?.to_string()
            };

            total_len = total_len.saturating_add(comp.len() + usize::from(!parts.is_empty()) * 2);
            if total_len > MAX_OUTPUT_LEN {
                return None;
            }
            parts.push(comp);
            if self.peek() != Some(b'E') {
                self.push_sub(parts.join("::"))?;
            }
        }
        if parts.is_empty() {
            return None;
        }
        let joined = parts.join("::");
        if joined.len() > MAX_OUTPUT_LEN {
            return None;
        }
        Some((joined, is_const, is_volatile))
    }

    fn parse_name(&mut self) -> Option<(String, bool, bool)> {
        self.bump_step()?;
        if self.peek() == Some(b'N') {
            self.parse_nested_name()
        } else if self.peek2() == Some((b'S', b't')) {
            self.pos += 2;
            let mut name = if self.peek().is_some_and(|b| b.is_ascii_digit()) {
                format!("std::{}", self.parse_source_name()?)
            } else {
                format!("std::{}", self.parse_operator_name()?)
            };
            if self.peek() == Some(b'I') {
                self.push_sub(name.clone())?;
                name.push_str(&self.parse_template_args()?);
            }
            if name.len() > MAX_OUTPUT_LEN {
                return None;
            }
            Some((name, false, false))
        } else if self.peek().is_some_and(|b| b.is_ascii_digit()) {
            let mut name = self.parse_source_name()?;
            if self.peek() == Some(b'I') {
                self.push_sub(name.clone())?;
                name.push_str(&self.parse_template_args()?);
            }
            if name.len() > MAX_OUTPUT_LEN {
                return None;
            }
            Some((name, false, false))
        } else {
            self.parse_operator_name()
                .map(|op| (op.to_string(), false, false))
        }
    }

    fn parse_type(&mut self) -> Option<String> {
        self.bump_step()?;
        if self.depth >= MAX_RECURSION_DEPTH {
            return None;
        }
        self.depth += 1;
        let res = self.parse_type_inner();
        self.depth -= 1;
        res.filter(|s| s.len() <= MAX_OUTPUT_LEN)
    }

    fn parse_type_inner(&mut self) -> Option<String> {
        let b = self.peek()?;
        if let Some(builtin) = match b {
            b'v' => Some("void"),
            b'w' => Some("wchar_t"),
            b'b' => Some("bool"),
            b'c' => Some("char"),
            b'a' => Some("signed char"),
            b'h' => Some("unsigned char"),
            b's' => Some("short"),
            b't' => Some("unsigned short"),
            b'i' => Some("int"),
            b'j' => Some("unsigned int"),
            b'l' => Some("long"),
            b'm' => Some("unsigned long"),
            b'x' => Some("long long"),
            b'y' => Some("unsigned long long"),
            b'f' => Some("float"),
            b'd' => Some("double"),
            b'e' => Some("long double"),
            b'z' => Some("..."),
            _ => None,
        } {
            self.pos += 1;
            return Some(builtin.to_string());
        }

        match b {
            b'P' => {
                self.pos += 1;
                let inner = self.parse_type()?;
                let res = format!("{inner}*");
                self.push_sub(res.clone())?;
                Some(res)
            }
            b'R' => {
                self.pos += 1;
                let inner = self.parse_type()?;
                let res = format!("{inner}&");
                self.push_sub(res.clone())?;
                Some(res)
            }
            b'O' => {
                self.pos += 1;
                let inner = self.parse_type()?;
                let res = format!("{inner}&&");
                self.push_sub(res.clone())?;
                Some(res)
            }
            b'K' => {
                self.pos += 1;
                let inner = self.parse_type()?;
                let res = format!("{inner} const");
                self.push_sub(res.clone())?;
                Some(res)
            }
            b'V' => {
                self.pos += 1;
                let inner = self.parse_type()?;
                let res = format!("{inner} volatile");
                self.push_sub(res.clone())?;
                Some(res)
            }
            b'S' => {
                let mut res = self.parse_substitution()?;
                if self.peek() == Some(b'I') {
                    let targs = self.parse_template_args()?;
                    if res.len().saturating_add(targs.len()) > MAX_OUTPUT_LEN {
                        return None;
                    }
                    res.push_str(&targs);
                    self.push_sub(res.clone())?;
                }
                Some(res)
            }
            b'N' => {
                let (name, _, _) = self.parse_nested_name()?;
                self.push_sub(name.clone())?;
                Some(name)
            }
            b'0'..=b'9' => {
                let mut name = self.parse_source_name()?;
                self.push_sub(name.clone())?;
                if self.peek() == Some(b'I') {
                    let targs = self.parse_template_args()?;
                    if name.len().saturating_add(targs.len()) > MAX_OUTPUT_LEN {
                        return None;
                    }
                    name.push_str(&targs);
                    self.push_sub(name.clone())?;
                }
                Some(name)
            }
            _ => None,
        }
    }

    fn parse_encoding(&mut self) -> Option<String> {
        // Special names: vtable, typeinfo, typeinfo name, guard variable.
        if let Some((a, b)) = self.peek2() {
            match [a, b] {
                [b'T', b'V'] => {
                    self.pos += 2;
                    let ty = self.parse_type()?;
                    return if self.pos == self.bytes.len() {
                        Some(format!("vtable for {ty}"))
                    } else {
                        None
                    };
                }
                [b'T', b'I'] => {
                    self.pos += 2;
                    let ty = self.parse_type()?;
                    return if self.pos == self.bytes.len() {
                        Some(format!("typeinfo for {ty}"))
                    } else {
                        None
                    };
                }
                [b'T', b'S'] => {
                    self.pos += 2;
                    let ty = self.parse_type()?;
                    return if self.pos == self.bytes.len() {
                        Some(format!("typeinfo name for {ty}"))
                    } else {
                        None
                    };
                }
                [b'G', b'V'] => {
                    self.pos += 2;
                    let (name, _, _) = self.parse_name()?;
                    return if self.pos == self.bytes.len() {
                        Some(format!("guard variable for {name}"))
                    } else {
                        None
                    };
                }
                _ => {}
            }
        }

        let (name, is_const, is_volatile) = self.parse_name()?;
        if self.pos == self.bytes.len() {
            return Some(name);
        }

        let mut params = Vec::new();
        let mut params_len = 0usize;
        while self.pos < self.bytes.len() {
            self.bump_step()?;
            let ty = self.parse_type()?;
            params_len = params_len.saturating_add(ty.len() + 2);
            if params.len() >= 64 || name.len().saturating_add(params_len) > MAX_OUTPUT_LEN {
                return None;
            }
            params.push(ty);
        }

        let mut out = name;
        out.push('(');
        if !(params.len() == 1 && params[0] == "void") {
            out.push_str(&params.join(", "));
        }
        out.push(')');
        if is_const {
            out.push_str(" const");
        }
        if is_volatile {
            out.push_str(" volatile");
        }
        if out.len() > MAX_OUTPUT_LEN {
            return None;
        }
        Some(out)
    }
}

fn demangle_itanium_cpp(rest: &str) -> Option<String> {
    if rest.is_empty() {
        return None;
    }
    let mut parser = ItaniumParser::new(rest);
    parser.parse_encoding()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demangles_rust_v0_paths_generics_and_impls() {
        assert_eq!(
            demangle_symbol("_RNvCs1234_8my_crate3foo").as_deref(),
            Some("my_crate::foo")
        );
        assert_eq!(
            demangle_symbol("_RNvNtCs1234_7can_drv5frame4send").as_deref(),
            Some("can_drv::frame::send")
        );
        assert_eq!(
            demangle_symbol("_RINvNtCs1234_4core3ptr13drop_in_placeNtB4_5sliceE").as_deref(),
            Some("core::ptr::drop_in_place::<core::slice>")
        );
        assert_eq!(
            demangle_symbol("_RNvMs_Cs1234_7ecu_appNtB4_5Motor4step").as_deref(),
            Some("<ecu_app::Motor>::step")
        );
        assert_eq!(
            demangle_symbol("_RNvXs_Cs1234_7ecu_appNtB4_5MotorNtNtCs5678_4core3fmt5Debug3fmt")
                .as_deref(),
            Some("<ecu_app::Motor as core::fmt::Debug>::fmt")
        );
        // Strip `.llvm.<hash>` suffix cleanly.
        assert_eq!(
            demangle_symbol("_RNvCs1234_8my_crate3foo.llvm.1234567890abcdef").as_deref(),
            Some("my_crate::foo")
        );
    }

    #[test]
    fn demangles_rust_v0_closures_types_and_punycode() {
        assert_eq!(
            demangle_symbol("_RNCNvCs1234_7ecu_app4main0").as_deref(),
            Some("ecu_app::main::{closure#0}")
        );
        assert_eq!(
            demangle_symbol("_RINvCs1234_7ecu_app4calcmlReE").as_deref(),
            Some("ecu_app::calc::<u32, i32, &str>")
        );
        // Punycode identifier: "täst" -> "u7_tst_qla" (len 7: "tst_qla")
        assert_eq!(
            demangle_symbol("_RNvCs1234_7ecu_appu7_tst_qla").as_deref(),
            Some("ecu_app::täst")
        );
    }

    #[test]
    fn demangles_rust_legacy_with_hash_and_escapes() {
        assert_eq!(
            demangle_symbol("_ZN8my_crate6module4init17h0123456789abcdefE").as_deref(),
            Some("my_crate::module::init")
        );
        assert_eq!(
            demangle_symbol(
                "_ZN46_$LT$ecu_app..CanBus$u20$as$u20$core..Drop$GT$4drop17hfedcba9876543210E"
            )
            .as_deref(),
            Some("<ecu_app::CanBus as core::Drop>::drop")
        );
    }

    #[test]
    fn demangles_common_cpp_itanium_symbols() {
        assert_eq!(
            demangle_symbol("_Z3addii").as_deref(),
            Some("add(int, int)")
        );
        assert_eq!(
            demangle_symbol("_ZN3ecu5Motor4stepEf").as_deref(),
            Some("ecu::Motor::step(float)")
        );
        assert_eq!(
            demangle_symbol("_ZNK3ecu5Motor3rpmEv").as_deref(),
            Some("ecu::Motor::rpm() const")
        );
        assert_eq!(
            demangle_symbol("_ZN3ecu5MotorC1Ej").as_deref(),
            Some("ecu::Motor::Motor(unsigned int)")
        );
        assert_eq!(
            demangle_symbol("_ZN3ecu5MotorD1Ev").as_deref(),
            Some("ecu::Motor::~Motor()")
        );
        assert_eq!(
            demangle_symbol("_ZN3ecu5MotorplERKS0_").as_deref(),
            Some("ecu::Motor::operator+(ecu::Motor const&)")
        );
        assert_eq!(
            demangle_symbol("_ZTVN3ecu5MotorE").as_deref(),
            Some("vtable for ecu::Motor")
        );
    }

    #[test]
    fn extracts_crate_names_for_rust_and_returns_none_for_c_and_cpp() {
        assert_eq!(
            extract_crate_name("_RNvCs1234_8my_crate3foo").as_deref(),
            Some("my_crate")
        );
        assert_eq!(
            extract_crate_name("_RNvXs_Cs1234_7ecu_appNtB4_5MotorNtNtCs5678_4core3fmt5Debug3fmt")
                .as_deref(),
            Some("ecu_app")
        );
        assert_eq!(
            extract_crate_name("_ZN8my_crate6module4init17h0123456789abcdefE").as_deref(),
            Some("my_crate")
        );
        assert_eq!(
            extract_crate_name(
                "_ZN46_$LT$ecu_app..CanBus$u20$as$u20$core..Drop$GT$4drop17hfedcba9876543210E"
            )
            .as_deref(),
            Some("ecu_app")
        );
        // C and C++ symbols must not be misclassified as Rust crates.
        assert_eq!(extract_crate_name("main"), None);
        assert_eq!(extract_crate_name("_ZN3ecu5Motor4stepEf"), None);
        assert_eq!(extract_crate_name("_ZN3ecu5g_varE"), None);
    }

    #[test]
    fn rejects_malformed_and_adversarial_inputs_without_panicking() {
        let cases = [
            "",
            "_R",
            "_R1foo",
            "_RB_",
            "_RNvB_3foo",
            "_RNvCs1234_99999999999999999999foo",
            "_RNvCs1234_5abc",
            "_RNvCs1234_u5_zzzzz",
            "_ZN",
            "_ZN999999fooE",
            "_ZN0E",
            "_ZN3foo",
            "_Z",
            "_ZN3foo",
            "_ZNS999_E",
            "_Z3fooPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPi",
        ];
        for raw in cases {
            assert_eq!(
                demangle_symbol(raw),
                None,
                "malformed input '{raw}' should return None"
            );
            assert_eq!(
                extract_crate_name(raw),
                None,
                "malformed input '{raw}' should have no crate name"
            );
            assert_eq!(demangle_or_raw(raw), raw);
        }
    }

    #[test]
    fn demangles_disambiguated_suffix_symbols() {
        assert_eq!(
            demangle_with_suffix("_RNvCs1234_8my_crate3foo@0x80001000"),
            "my_crate::foo@0x80001000"
        );
        assert_eq!(demangle_with_suffix("plain_fn@sec1"), "plain_fn@sec1");
    }

    #[test]
    fn handles_non_ascii_utf8_boundaries_without_panicking() {
        // Multi-byte UTF-8 characters split mid-codepoint by length prefixes or backrefs.
        let cases = [
            // Rust v0 parse_ident splitting a 2-byte UTF-8 char ("é" = 0xC3 0xA9)
            "_RC1é",
            "_RNvCs1_1é",
            // Rust v0 with_backref jumping into the middle of a multi-byte char
            "_RINvC2é3fooB4_E",
            "_RINvC2é3fooB5_E",
            // Rust legacy segment splitting a multi-byte UTF-8 char
            "_ZN1é17h0123456789abcdefE",
            "_ZN2é17h0123456789abcdefE",
            // Itanium parse_source_name splitting a multi-byte UTF-8 char
            "_Z1év",
            "_ZN1é3fooEv",
            // Itanium literal template arg with non-ASCII
            "_Z3fooILiéEEv",
        ];
        for raw in cases {
            let _ = demangle_symbol(raw);
            let _ = extract_crate_name(raw);
        }
    }

    #[test]
    fn rejects_itanium_billion_laughs_and_rust_v0_exponential_backrefs() {
        // Itanium Billion Laughs: nested substitutions doubling in size each step.
        let mut itanium_bomb = String::from("_ZN1aS_");
        for i in 0..30u8 {
            let ch = if i < 10 {
                (b'0' + i) as char
            } else {
                (b'A' + (i - 10)) as char
            };
            itanium_bomb.push('S');
            itanium_bomb.push(ch);
            itanium_bomb.push('_');
        }
        itanium_bomb.push('E');
        assert_eq!(demangle_symbol(&itanium_bomb), None);

        // Itanium template substitution bomb: _Z1f1aIS_ES0_IS0_ES1_IS1_E...
        let mut template_bomb = String::from("_Z1f1aI1bES0_IS0_E");
        for i in 1..25u8 {
            let ch = if i < 10 {
                (b'0' + i) as char
            } else {
                (b'A' + (i - 10)) as char
            };
            let _ = write!(template_bomb, "S{ch}_IS{ch}_E");
        }
        assert_eq!(demangle_symbol(&template_bomb), None);

        // Rust v0 exponential backref DAG (2^30 fanout via nested tuples/impl paths).
        // Build a chain where each tuple/path references the previous one twice.
        let mut v0_dag = String::from("_RINvC1a1f");
        // Offset 0 is "INvC1a1f...", start chain of tuples referencing previous tuple twice.
        // At pos p_0 = 8: TiiE; then p_1: TB<p_0>B<p_0>E; ... 30 levels deep.
        let mut offsets = Vec::new();
        let base_prefix_len = v0_dag.len() - 2; // relative to after "_R"
        offsets.push(base_prefix_len);
        v0_dag.push_str("TiiE");
        for _ in 0..30 {
            let prev = *offsets.last().unwrap();
            let cur = v0_dag.len() - 2;
            offsets.push(cur);
            let enc = encode_base62(prev as u64);
            let _ = write!(v0_dag, "TB{enc}B{enc}E");
        }
        v0_dag.push('E');
        assert_eq!(demangle_symbol(&v0_dag), None);
    }

    fn encode_base62(n: u64) -> String {
        if n == 0 {
            return "_".to_string();
        }
        let mut v = n - 1;
        let mut digits = Vec::new();
        loop {
            let d = (v % 62) as u8;
            let ch = match d {
                0..=9 => (b'0' + d) as char,
                10..=35 => (b'a' + (d - 10)) as char,
                _ => (b'A' + (d - 36)) as char,
            };
            digits.push(ch);
            v /= 62;
            if v == 0 {
                break;
            }
        }
        digits.reverse();
        let mut s: String = digits.into_iter().collect();
        s.push('_');
        s
    }
}
