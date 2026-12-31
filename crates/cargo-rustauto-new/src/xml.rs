//! Zero-dependency, read-only XML DOM parser for vendor IDE project files
//! (`.project`, `.cproject`, `.mtpj`).

const MAX_XML_DEPTH: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XmlNode {
    Element(XmlElement),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlElement {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<XmlNode>,
}

impl XmlElement {
    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    pub fn children_elements(&self) -> impl Iterator<Item = &XmlElement> {
        self.children.iter().filter_map(|node| match node {
            XmlNode::Element(el) => Some(el),
            XmlNode::Text(_) => None,
        })
    }

    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a XmlElement> {
        self.children_elements().filter(move |el| el.name == name)
    }

    pub fn first_child(&self, name: &str) -> Option<&XmlElement> {
        self.children_elements().find(|el| el.name == name)
    }

    pub fn text_content(&self) -> String {
        let mut out = String::new();
        for node in &self.children {
            match node {
                XmlNode::Text(t) => out.push_str(t),
                XmlNode::Element(el) => out.push_str(&el.text_content()),
            }
        }
        out
    }

    pub fn descendants_named<'a>(&'a self, name: &str) -> Vec<&'a XmlElement> {
        let mut out = Vec::new();
        self.collect_descendants(name, &mut out);
        out
    }

    fn collect_descendants<'a>(&'a self, name: &str, out: &mut Vec<&'a XmlElement>) {
        for child in self.children_elements() {
            if child.name == name {
                out.push(child);
            }
            child.collect_descendants(name, out);
        }
    }
}

pub fn parse_xml(input: &str) -> Result<XmlElement, String> {
    let trimmed = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut parser = XmlParser::new(trimmed);
    parser.parse_document()
}

struct XmlParser<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> XmlParser<'a> {
    fn new(src: &'a str) -> Self {
        Self { src, pos: 0 }
    }

    fn remaining(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn peek_byte(&self) -> Option<u8> {
        self.src.as_bytes().get(self.pos).copied()
    }

    fn starts_with(&self, pat: &str) -> bool {
        self.remaining().starts_with(pat)
    }

    fn advance(&mut self, n: usize) {
        self.pos += n;
    }

    fn line_col(&self) -> (usize, usize) {
        let prefix = &self.src[..self.pos];
        let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
        let col = prefix
            .rfind('\n')
            .map(|idx| self.pos - idx)
            .unwrap_or(self.pos + 1);
        (line, col)
    }

    fn err(&self, msg: impl AsRef<str>) -> String {
        let (line, col) = self.line_col();
        format!(
            "XML parse error at line {line}, column {col}: {}",
            msg.as_ref()
        )
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek_byte() {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn skip_misc(&mut self) -> Result<(), String> {
        loop {
            self.skip_ws();
            if self.starts_with("<!--") {
                self.skip_comment()?;
            } else if self.starts_with("<?") {
                self.skip_processing_instruction()?;
            } else if self.starts_with("<!DOCTYPE") || self.starts_with("<!doctype") {
                self.skip_doctype()?;
            } else {
                break;
            }
        }
        Ok(())
    }

    fn skip_comment(&mut self) -> Result<(), String> {
        self.advance(4); // "<!--"
        let Some(end) = self.remaining().find("-->") else {
            return Err(self.err("unterminated XML comment"));
        };
        self.advance(end + 3);
        Ok(())
    }

    fn skip_processing_instruction(&mut self) -> Result<(), String> {
        self.advance(2); // "<?"
        let Some(end) = self.remaining().find("?>") else {
            return Err(self.err("unterminated processing instruction"));
        };
        self.advance(end + 2);
        Ok(())
    }

    fn skip_doctype(&mut self) -> Result<(), String> {
        self.advance(2); // "<!"
        let mut bracket_depth: usize = 0;
        let mut quote: Option<u8> = None;
        while let Some(b) = self.peek_byte() {
            self.pos += 1;
            if let Some(q) = quote {
                if b == q {
                    quote = None;
                }
                continue;
            }
            match b {
                b'"' | b'\'' => quote = Some(b),
                b'[' => bracket_depth += 1,
                b']' => bracket_depth = bracket_depth.saturating_sub(1),
                b'>' if bracket_depth == 0 => return Ok(()),
                _ => {}
            }
        }
        Err(self.err("unterminated DOCTYPE declaration"))
    }

    fn parse_document(&mut self) -> Result<XmlElement, String> {
        self.skip_misc()?;
        if !self.starts_with("<") || self.starts_with("</") {
            return Err(self.err("expected root XML element"));
        }
        let root = self.parse_element(0)?;
        self.skip_misc()?;
        if self.pos < self.src.len() {
            return Err(self.err("unexpected trailing content after root XML element"));
        }
        Ok(root)
    }

    fn parse_name(&mut self) -> Result<String, String> {
        let start = self.pos;
        while let Some(b) = self.peek_byte() {
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':') {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(self.err("expected XML identifier"));
        }
        Ok(self.src[start..self.pos].to_string())
    }

    fn parse_attr_value(&mut self) -> Result<String, String> {
        let Some(quote) = self.peek_byte().filter(|&b| b == b'"' || b == b'\'') else {
            return Err(self.err("expected quoted attribute value"));
        };
        self.pos += 1;
        let start = self.pos;
        while let Some(b) = self.peek_byte() {
            if b == quote {
                let raw = &self.src[start..self.pos];
                self.pos += 1;
                return decode_entities(raw);
            }
            self.pos += 1;
        }
        Err(self.err("unterminated attribute value"))
    }

    fn parse_element(&mut self, depth: usize) -> Result<XmlElement, String> {
        if depth > MAX_XML_DEPTH {
            return Err(self.err("maximum XML nesting depth exceeded"));
        }
        if !self.starts_with("<") {
            return Err(self.err("expected '<' to start XML element"));
        }
        self.advance(1);
        let name = self.parse_name()?;
        let mut attrs = Vec::new();

        loop {
            self.skip_ws();
            if self.starts_with("/>") {
                self.advance(2);
                return Ok(XmlElement {
                    name,
                    attrs,
                    children: Vec::new(),
                });
            }
            if self.starts_with(">") {
                self.advance(1);
                break;
            }
            if self.pos >= self.src.len() {
                return Err(self.err(format!("unterminated start tag <{name}>")));
            }
            let attr_name = self.parse_name()?;
            self.skip_ws();
            if !self.starts_with("=") {
                return Err(self.err(format!("expected '=' after attribute '{attr_name}'")));
            }
            self.advance(1);
            self.skip_ws();
            let attr_val = self.parse_attr_value()?;
            attrs.push((attr_name, attr_val));
        }

        let mut children = Vec::new();
        loop {
            if self.pos >= self.src.len() {
                return Err(self.err(format!("unclosed XML element <{name}>")));
            }
            if self.starts_with("</") {
                self.advance(2);
                let close_name = self.parse_name()?;
                self.skip_ws();
                if !self.starts_with(">") {
                    return Err(self.err(format!("expected '>' in closing tag </{close_name}>")));
                }
                self.advance(1);
                if close_name != name {
                    return Err(self.err(format!(
                        "mismatched closing tag </{close_name}> for <{name}>"
                    )));
                }
                return Ok(XmlElement {
                    name,
                    attrs,
                    children,
                });
            }
            if self.starts_with("<!--") {
                self.skip_comment()?;
            } else if self.starts_with("<![CDATA[") {
                self.advance(9);
                let Some(end) = self.remaining().find("]]>") else {
                    return Err(self.err("unterminated CDATA section"));
                };
                let data = self.remaining()[..end].to_string();
                self.advance(end + 3);
                children.push(XmlNode::Text(data));
            } else if self.starts_with("<?") {
                self.skip_processing_instruction()?;
            } else if self.starts_with("<") {
                let child = self.parse_element(depth + 1)?;
                children.push(XmlNode::Element(child));
            } else {
                let start = self.pos;
                let next_lt = self
                    .remaining()
                    .find('<')
                    .unwrap_or(self.src.len() - self.pos);
                self.advance(next_lt);
                let raw = &self.src[start..self.pos];
                if !raw.is_empty() {
                    let decoded = decode_entities(raw)?;
                    children.push(XmlNode::Text(decoded));
                }
            }
        }
    }
}

fn decode_entities(raw: &str) -> Result<String, String> {
    if !raw.contains('&') {
        return Ok(raw.to_string());
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after_amp = &rest[amp + 1..];
        let Some(semi) = after_amp.find(';') else {
            out.push('&');
            rest = after_amp;
            continue;
        };
        let entity = &after_amp[..semi];
        match entity {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            num if num.starts_with("#x") || num.starts_with("#X") => {
                let hex = &num[2..];
                let code = u32::from_str_radix(hex, 16)
                    .map_err(|_| format!("invalid XML hex character reference '&{num};'"))?;
                let ch = char::from_u32(code)
                    .ok_or_else(|| format!("invalid Unicode scalar value in '&{num};'"))?;
                out.push(ch);
            }
            num if num.starts_with('#') => {
                let dec = &num[1..];
                let code = dec
                    .parse::<u32>()
                    .map_err(|_| format!("invalid XML decimal character reference '&{num};'"))?;
                let ch = char::from_u32(code)
                    .ok_or_else(|| format!("invalid Unicode scalar value in '&{num};'"))?;
                out.push(ch);
            }
            other => {
                out.push('&');
                out.push_str(other);
                out.push(';');
            }
        }
        rest = &after_amp[semi + 1..];
    }
    out.push_str(rest);
    Ok(out)
}
