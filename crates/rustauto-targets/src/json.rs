use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(i64),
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
            JsonValue::Number(_) => "number",
            JsonValue::String(_) => "string",
            JsonValue::Array(_) => "array",
            JsonValue::Object(_) => "object",
        }
    }
}

pub fn parse_json(input: &str) -> Result<JsonValue, String> {
    let mut parser = Parser {
        input,
        bytes: input.as_bytes(),
        pos: 0,
    };
    let val = parser.parse_value()?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(format!("trailing characters at byte {}", parser.pos));
    }
    Ok(val)
}

pub fn escape_json_string(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 2);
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
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

struct Parser<'a> {
    input: &'a str,
    bytes: &'a [u8],
    pos: usize,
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
            Some(c) => Err(format!(
                "unexpected byte 0x{:02x} at byte {}",
                c, self.pos
            )),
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
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        let s = &self.input[start..self.pos];
        let n = s
            .parse::<i64>()
            .map_err(|e| format!("invalid integer '{s}': {e}"))?;
        Ok(JsonValue::Number(n))
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err(format!(
                "truncated \\uXXXX escape at byte {}",
                self.pos
            ));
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
            let combined =
                0x10000 + (((first as u32 - 0xD800) << 10) | (second as u32 - 0xDC00));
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
            char::from_u32(first as u32).ok_or_else(|| {
                format!("invalid unicode scalar U+{:04X}", first)
            })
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

    fn parse_array(&mut self) -> Result<JsonValue, String> {
        self.expect_byte(b'[')?;
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            items.push(self.parse_value()?);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonValue::Array(items));
                }
                _ => return Err(format!("expected ',' or ']' at byte {}", self.pos)),
            }
        }
    }

    fn parse_object(&mut self) -> Result<JsonValue, String> {
        self.expect_byte(b'{')?;
        let mut map = BTreeMap::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(map));
        }
        loop {
            let key = self.parse_string()?;
            self.expect_byte(b':')?;
            let val = self.parse_value()?;
            map.insert(key, val);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonValue::Object(map));
                }
                _ => return Err(format!("expected ',' or '}}' at byte {}", self.pos)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(
            obj.get("bmp").and_then(JsonValue::as_str),
            Some("Aé€")
        );
        assert_eq!(
            obj.get("astral").and_then(JsonValue::as_str),
            Some("🚗")
        );
    }

    #[test]
    fn rejects_invalid_surrogates_and_control_chars() {
        assert!(parse_json(r#""\uD83D""#).is_err());
        assert!(parse_json(r#""\uD83D\u0041""#).is_err());
        assert!(parse_json(r#""\uDE97""#).is_err());
        assert!(parse_json(r#""\u123G""#).is_err());
        assert!(parse_json("\"\n\"").is_err());
    }
}
