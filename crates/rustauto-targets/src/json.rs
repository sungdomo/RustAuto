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
}

pub const MAX_JSON_DEPTH: usize = 128;

pub fn parse_json(input: &str) -> Result<JsonValue, String> {
    let mut parser = Parser {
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

struct Parser<'a> {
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
                "expected '{}' at byte {}, found '{}'",
                expected as char, self.pos, b as char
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
                "unexpected character '{}' at byte {}",
                c as char, self.pos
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
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|e| format!("invalid UTF-8 in number: {e}"))?;
        let n = s
            .parse::<i64>()
            .map_err(|e| format!("invalid integer '{s}': {e}"))?;
        Ok(JsonValue::Number(n))
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect_byte(b'"')?;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = *self
                        .bytes
                        .get(self.pos)
                        .ok_or_else(|| "unterminated escape in string".to_string())?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        _ => return Err(format!("unsupported escape '\\{}'", esc as char)),
                    }
                }
                c => out.push(c as char),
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
}
