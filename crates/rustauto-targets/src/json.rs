use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(i64),
    Float(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(BTreeMap<String, JsonValue>),
}

impl JsonValue {
    pub fn as_object(&self) -> Option<&BTreeMap<String, JsonValue>> {
        match self {
            JsonValue::Object(map) => Some(map),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            JsonValue::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            JsonValue::Number(n) => u64::try_from(*n).ok(),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            JsonValue::Number(n) => Some(*n as f64),
            JsonValue::Float(f) => Some(*f),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            JsonValue::Array(arr) => Some(arr.as_slice()),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            JsonValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            JsonValue::Null => "null",
            JsonValue::Bool(_) => "bool",
            JsonValue::Number(_) | JsonValue::Float(_) => "number",
            JsonValue::String(_) => "string",
            JsonValue::Array(_) => "array",
            JsonValue::Object(_) => "object",
        }
    }

    /// Serialize this JSON value into deterministic pretty-printed JSON with sorted object keys.
    pub fn to_json_pretty(&self) -> String {
        let mut out = String::new();
        write_pretty(self, 0, &mut out);
        out.push('\n');
        out
    }
}

fn write_pretty(value: &JsonValue, indent: usize, out: &mut String) {
    use std::fmt::Write as _;

    match value {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        JsonValue::Number(n) => {
            let _ = write!(out, "{n}");
        }
        JsonValue::Float(f) => {
            if f.is_finite() {
                let normalized = if *f == 0.0 { 0.0 } else { *f };
                let _ = write!(out, "{normalized}");
            } else {
                out.push_str("null");
            }
        }
        JsonValue::String(s) => push_escaped_json_string(out, s),
        JsonValue::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            let child_indent = indent + 2;
            for (idx, item) in items.iter().enumerate() {
                push_indent(out, child_indent);
                write_pretty(item, child_indent, out);
                if idx + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            push_indent(out, indent);
            out.push(']');
        }
        JsonValue::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            let child_indent = indent + 2;
            let len = map.len();
            for (idx, (k, v)) in map.iter().enumerate() {
                push_indent(out, child_indent);
                push_escaped_json_string(out, k);
                out.push_str(": ");
                write_pretty(v, child_indent, out);
                if idx + 1 < len {
                    out.push(',');
                }
                out.push('\n');
            }
            push_indent(out, indent);
            out.push('}');
        }
    }
}

fn push_indent(out: &mut String, spaces: usize) {
    for _ in 0..spaces {
        out.push(' ');
    }
}

pub const MAX_JSON_DEPTH: usize = 128;

pub fn parse_json(input: &str) -> Result<JsonValue, String> {
    let mut parser = Parser {
        input,
        bytes: input.as_bytes(),
        pos: 0,
        depth: 0,
    };
    let val = parser.parse_value()?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(format!("trailing characters at byte {}", parser.pos));
    }
    Ok(val)
}

fn push_escaped_json_string(out: &mut String, input: &str) {
    use std::fmt::Write as _;

    out.push('"');
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

pub fn escape_json_string(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 2);
    push_escaped_json_string(&mut out, input);
    out
}

struct Parser<'a> {
    input: &'a str,
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn expect_byte(&mut self, expected: u8) -> Result<(), String> {
        self.skip_ws();
        match self.bytes.get(self.pos) {
            Some(&b) if b == expected => {
                self.pos += 1;
                Ok(())
            }
            Some(&b) => Err(format!(
                "expected '{}' at byte {}, found byte 0x{:02x}",
                expected as char, self.pos, b
            )),
            None => Err(format!("unexpected EOF looking for '{}'", expected as char)),
        }
    }

    fn parse_value(&mut self) -> Result<JsonValue, String> {
        match self.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => self.parse_string().map(JsonValue::String),
            Some(b't') => self.parse_literal(b"true", JsonValue::Bool(true)),
            Some(b'f') => self.parse_literal(b"false", JsonValue::Bool(false)),
            Some(b'n') => self.parse_literal(b"null", JsonValue::Null),
            Some(b'-') | Some(b'0'..=b'9') => self.parse_number(),
            Some(c) => Err(format!("unexpected byte 0x{:02x} at byte {}", c, self.pos)),
            None => Err("unexpected EOF while parsing JSON value".to_string()),
        }
    }

    fn parse_literal(&mut self, lit: &[u8], val: JsonValue) -> Result<JsonValue, String> {
        self.skip_ws();
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err(format!("invalid literal at byte {}", self.pos))
        }
    }

    fn parse_number(&mut self) -> Result<JsonValue, String> {
        self.skip_ws();
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        let int_start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos == int_start {
            return Err(format!("invalid number at byte {start}"));
        }
        let mut is_float = false;
        if self.bytes.get(self.pos) == Some(&b'.') {
            is_float = true;
            self.pos += 1;
            let frac_start = self.pos;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            if self.pos == frac_start {
                return Err(format!("invalid fractional number at byte {start}"));
            }
        }
        if matches!(self.bytes.get(self.pos), Some(b'e' | b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.bytes.get(self.pos), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return Err(format!("invalid exponent in number at byte {start}"));
            }
        }
        let s = &self.input[start..self.pos];
        if is_float {
            let f = s
                .parse::<f64>()
                .map_err(|e| format!("invalid float '{s}': {e}"))?;
            if !f.is_finite() {
                return Err(format!("non-finite float '{s}'"));
            }
            Ok(JsonValue::Float(f))
        } else {
            let n = s
                .parse::<i64>()
                .map_err(|e| format!("invalid integer '{s}': {e}"))?;
            Ok(JsonValue::Number(n))
        }
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err(format!("truncated \\uXXXX escape at byte {}", self.pos));
        }
        let hex_slice = &self.input[self.pos..self.pos + 4];
        if !hex_slice.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!(
                "invalid hex digits in \\u{} at byte {}",
                hex_slice, self.pos
            ));
        }
        let code_unit = u16::from_str_radix(hex_slice, 16)
            .map_err(|e| format!("invalid \\uXXXX escape at byte {}: {e}", self.pos))?;
        self.pos += 4;
        Ok(code_unit)
    }

    fn parse_unicode_escape(&mut self) -> Result<char, String> {
        let first = self.parse_hex4()?;
        if (0xD800..=0xDBFF).contains(&first) {
            if self.pos + 2 > self.bytes.len()
                || self.bytes[self.pos] != b'\\'
                || self.bytes[self.pos + 1] != b'u'
            {
                return Err(format!(
                    "unpaired high surrogate \\u{:04X} at byte {}",
                    first, self.pos
                ));
            }
            self.pos += 2;
            let second = self.parse_hex4()?;
            if !(0xDC00..=0xDFFF).contains(&second) {
                return Err(format!(
                    "expected low surrogate after \\u{:04X}, found \\u{:04X} at byte {}",
                    first, second, self.pos
                ));
            }
            let combined = 0x10000 + (((first as u32 - 0xD800) << 10) | (second as u32 - 0xDC00));
            char::from_u32(combined).ok_or_else(|| {
                format!(
                    "invalid unicode scalar U+{:04X} from surrogate pair",
                    combined
                )
            })
        } else if (0xDC00..=0xDFFF).contains(&first) {
            Err(format!(
                "unpaired low surrogate \\u{:04X} at byte {}",
                first, self.pos
            ))
        } else {
            char::from_u32(first as u32)
                .ok_or_else(|| format!("invalid unicode scalar U+{:04X}", first))
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect_byte(b'"')?;
        let mut out = String::new();
        let mut segment_start = self.pos;

        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            match b {
                b'"' => {
                    out.push_str(&self.input[segment_start..self.pos]);
                    self.pos += 1;
                    return Ok(out);
                }
                b'\\' => {
                    out.push_str(&self.input[segment_start..self.pos]);
                    self.pos += 1;
                    let esc = *self
                        .bytes
                        .get(self.pos)
                        .ok_or_else(|| "unterminated escape in string".to_string())?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let ch = self.parse_unicode_escape()?;
                            out.push(ch);
                        }
                        _ => {
                            return Err(format!(
                                "unsupported escape '\\{}' at byte {}",
                                esc as char,
                                self.pos - 1
                            ));
                        }
                    }
                    segment_start = self.pos;
                }
                0x00..=0x1F => {
                    return Err(format!(
                        "unescaped control character 0x{:02x} in string at byte {}",
                        b, self.pos
                    ));
                }
                _ => {
                    self.pos += 1;
                }
            }
        }
        Err("unterminated JSON string".to_string())
    }

    fn with_depth<F>(&mut self, f: F) -> Result<JsonValue, String>
    where
        F: FnOnce(&mut Self) -> Result<JsonValue, String>,
    {
        self.skip_ws();
        if self.depth >= MAX_JSON_DEPTH {
            return Err(format!(
                "JSON nesting depth limit ({MAX_JSON_DEPTH}) exceeded at byte {}",
                self.pos
            ));
        }
        self.depth += 1;
        let res = f(self);
        self.depth -= 1;
        res
    }

    fn parse_array(&mut self) -> Result<JsonValue, String> {
        self.with_depth(|p| {
            p.expect_byte(b'[')?;
            let mut items = Vec::new();
            if p.peek() == Some(b']') {
                p.pos += 1;
                return Ok(JsonValue::Array(items));
            }
            loop {
                items.push(p.parse_value()?);
                match p.peek() {
                    Some(b',') => p.pos += 1,
                    Some(b']') => {
                        p.pos += 1;
                        return Ok(JsonValue::Array(items));
                    }
                    _ => return Err(format!("expected ',' or ']' at byte {}", p.pos)),
                }
            }
        })
    }

    fn parse_object(&mut self) -> Result<JsonValue, String> {
        self.with_depth(|p| {
            p.expect_byte(b'{')?;
            let mut map = BTreeMap::new();
            if p.peek() == Some(b'}') {
                p.pos += 1;
                return Ok(JsonValue::Object(map));
            }
            loop {
                let key = p.parse_string()?;
                p.expect_byte(b':')?;
                let val = p.parse_value()?;
                map.insert(key, val);
                match p.peek() {
                    Some(b',') => p.pos += 1,
                    Some(b'}') => {
                        p.pos += 1;
                        return Ok(JsonValue::Object(map));
                    }
                    _ => return Err(format!("expected ',' or '}}' at byte {}", p.pos)),
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nested_arrays(depth: usize) -> String {
        format!("{}{}", "[".repeat(depth), "]".repeat(depth))
    }

    fn nested_objects(depth: usize) -> String {
        let mut s = String::new();
        for _ in 0..depth {
            s.push_str("{\"a\":");
        }
        s.push('1');
        for _ in 0..depth {
            s.push('}');
        }
        s
    }

    fn nested_mixed(depth: usize) -> String {
        let mut s = String::new();
        let mut closers = Vec::with_capacity(depth);
        for i in 0..depth {
            if i % 2 == 0 {
                s.push('[');
                closers.push(']');
            } else {
                s.push_str("{\"a\":");
                closers.push('}');
            }
        }
        s.push('1');
        for c in closers.into_iter().rev() {
            s.push(c);
        }
        s
    }

    #[test]
    fn allows_arrays_at_boundary_depth_and_rejects_beyond() {
        assert!(parse_json(&nested_arrays(MAX_JSON_DEPTH)).is_ok());

        let err = parse_json(&nested_arrays(MAX_JSON_DEPTH + 1)).unwrap_err();
        assert!(
            err.contains(&MAX_JSON_DEPTH.to_string()) && err.contains("byte 128"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn allows_objects_at_boundary_depth_and_rejects_beyond() {
        assert!(parse_json(&nested_objects(MAX_JSON_DEPTH)).is_ok());

        let err = parse_json(&nested_objects(MAX_JSON_DEPTH + 1)).unwrap_err();
        assert!(
            err.contains(&MAX_JSON_DEPTH.to_string()) && err.contains("byte"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn enforces_depth_across_mixed_arrays_and_objects() {
        assert!(parse_json(&nested_mixed(MAX_JSON_DEPTH)).is_ok());

        let err = parse_json(&nested_mixed(MAX_JSON_DEPTH + 1)).unwrap_err();
        assert!(
            err.contains(&MAX_JSON_DEPTH.to_string()) && err.contains("byte"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn allows_many_sibling_containers_at_shallow_depth() {
        let siblings = vec!["{}"; MAX_JSON_DEPTH + 64].join(",");
        let json = format!("[{siblings}]");
        assert!(parse_json(&json).is_ok());
    }

    #[test]
    fn rejects_50000_deep_nested_json_without_stack_overflow() {
        let deep_arr = nested_arrays(50_000);
        let err = parse_json(&deep_arr).unwrap_err();
        assert!(
            err.contains(&MAX_JSON_DEPTH.to_string()),
            "unexpected error: {err}"
        );

        let deep_obj = nested_objects(50_000);
        let err = parse_json(&deep_obj).unwrap_err();
        assert!(
            err.contains(&MAX_JSON_DEPTH.to_string()),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn round_trips_multibyte_utf8_strings() {
        let original = "Renesas e² studio · AURIX™ · 한국어 · 日本語 · 🚗";
        let encoded = format!("{{\"note\": {}}}", escape_json_string(original));
        let parsed = parse_json(&encoded).expect("UTF-8 JSON must parse");
        let note = parsed
            .as_object()
            .and_then(|o| o.get("note"))
            .and_then(JsonValue::as_str)
            .expect("note string must exist");
        assert_eq!(note, original);
    }

    #[test]
    fn parses_standard_escapes_and_unicode_surrogate_pairs() {
        let raw = r#"{"escapes": "a\bb\fc\nd\re\tf\"\\\/", "bmp": "\u0041\u00e9\u20AC", "astral": "\uD83D\uDE97"}"#;
        let parsed = parse_json(raw).expect("escaped JSON must parse");
        let obj = parsed.as_object().unwrap();
        assert_eq!(
            obj.get("escapes").and_then(JsonValue::as_str),
            Some("a\u{0008}b\u{000C}c\nd\re\tf\"\\/")
        );
        assert_eq!(obj.get("bmp").and_then(JsonValue::as_str), Some("Aé€"));
        assert_eq!(obj.get("astral").and_then(JsonValue::as_str), Some("🚗"));
    }

    #[test]
    fn rejects_invalid_surrogates_and_control_chars() {
        assert!(parse_json(r#""\uD83D""#).is_err());
        assert!(parse_json(r#""\uD83D\u0041""#).is_err());
        assert!(parse_json(r#""\uDE97""#).is_err());
        assert!(parse_json(r#""\u123G""#).is_err());
        assert!(parse_json("\"\n\"").is_err());
    }

    #[test]
    fn parse_multibyte_utf8_strings() {
        let input = r#"{"clé": "café", "日本語": "テスト🚗"}"#;
        let parsed = parse_json(input).unwrap();
        let obj = parsed.as_object().unwrap();
        assert_eq!(obj.get("clé").and_then(JsonValue::as_str), Some("café"));
        assert_eq!(
            obj.get("日本語").and_then(JsonValue::as_str),
            Some("テスト🚗")
        );
    }

    #[test]
    fn as_u64_handles_signed_and_unsigned_values() {
        assert_eq!(JsonValue::Number(0).as_u64(), Some(0));
        assert_eq!(JsonValue::Number(42).as_u64(), Some(42));
        assert_eq!(JsonValue::Number(i64::MAX).as_u64(), Some(i64::MAX as u64));
        assert_eq!(JsonValue::Number(-1).as_u64(), None);
        assert_eq!(JsonValue::Number(i64::MIN).as_u64(), None);
        assert_eq!(JsonValue::Null.as_u64(), None);
        assert_eq!(JsonValue::Bool(true).as_u64(), None);
        assert_eq!(JsonValue::String("42".to_string()).as_u64(), None);
    }

    #[test]
    fn reject_trailing_bytes() {
        assert!(parse_json(r#"{"a": 1} extra"#).is_err());
        assert!(parse_json("123 456").is_err());
    }

    #[test]
    fn parses_floating_point_and_scientific_numbers() {
        let parsed = parse_json(
            r#"{"pct": 66.66666666666666, "whole": 100.0, "exp": 1.5e-2, "neg": -0.25, "int": 42, "arr": [1, 2.5]}"#,
        )
        .unwrap();
        let obj = parsed.as_object().unwrap();
        assert!((obj.get("pct").unwrap().as_f64().unwrap() - 66.66666666666666).abs() < 1e-12);
        assert_eq!(obj.get("whole").unwrap().as_f64(), Some(100.0));
        assert!((obj.get("exp").unwrap().as_f64().unwrap() - 0.015).abs() < 1e-12);
        assert_eq!(obj.get("neg").unwrap().as_f64(), Some(-0.25));
        assert_eq!(obj.get("int").unwrap().as_i64(), Some(42));
        assert_eq!(obj.get("int").unwrap().as_f64(), Some(42.0));
        assert_eq!(obj.get("arr").unwrap().as_array().unwrap().len(), 2);

        assert!(parse_json("1.").is_err());
        assert!(parse_json("1e").is_err());
        assert!(parse_json("1e+").is_err());
    }
}
