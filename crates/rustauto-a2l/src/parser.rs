//! Span-preserving ASAP2 (`.a2l`) tokenizer and block scanner.
//!
//! Parses `MEASUREMENT`, `CHARACTERISTIC`, `AXIS_PTS`, and `RECORD_LAYOUT` blocks
//! while recording exact byte spans for editable tokens (`ECU_ADDRESS`, positional
//! address, `DATATYPE`, `MATRIX_DIM`, `BIT_MASK`). All comments (`/* ... */`, `// ...`),
//! whitespace, `IF_DATA` XCP/CCP transport blocks, `COMPU_METHOD`, and `RECORD_LAYOUT`
//! definitions remain completely untouched during surgical rewriting.

use std::collections::BTreeMap;

/// Exact byte range in the original `.a2l` source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    #[must_use]
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }
}

/// Kind of calibratable/measurable ASAP2 object block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum A2lBlockKind {
    Measurement,
    Characteristic,
    AxisPts,
    RecordLayout,
}

impl A2lBlockKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Measurement => "MEASUREMENT",
            Self::Characteristic => "CHARACTERISTIC",
            Self::AxisPts => "AXIS_PTS",
            Self::RecordLayout => "RECORD_LAYOUT",
        }
    }
}

/// `SYMBOL_LINK "<name>" <offset>` metadata attached to an A2L block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolLink {
    pub symbol: String,
    pub offset: i64,
}

/// Parsed `ECU_ADDRESS` or positional address field with its source span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddressField {
    pub value: u32,
    pub span: Span,
}

/// Parsed `DATATYPE` token with its source span (e.g. `UWORD`, `FLOAT32_IEEE`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataTypeField {
    pub raw: String,
    pub span: Span,
}

/// Parsed `MATRIX_DIM` dimensions with value span and full directive span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatrixDimField {
    pub dims: Vec<u32>,
    pub span: Span,
    pub directive_span: Span,
}

/// Parsed `BIT_MASK` value with value span and full directive span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BitMaskField {
    pub value: u64,
    pub span: Span,
    pub directive_span: Span,
}

/// Parsed positional `MaxAxisPoints` field on an `AXIS_PTS` block with its source span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaxAxisPointsField {
    pub value: u32,
    pub span: Span,
}

/// Parsed `/include "<path>"` directive with its source line number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncludeDirective {
    pub path: String,
    pub line: usize,
}

/// Parsed `MEASUREMENT`, `CHARACTERISTIC`, or `AXIS_PTS` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2lBlock {
    pub kind: A2lBlockKind,
    pub name: String,
    pub line: usize,
    pub block_end_offset: usize,
    pub address: Option<AddressField>,
    pub datatype: Option<DataTypeField>,
    pub deposit_layout: Option<String>,
    pub deposit_layout_span: Option<Span>,
    pub symbol_link: Option<SymbolLink>,
    pub matrix_dim: Option<MatrixDimField>,
    pub bit_mask: Option<BitMaskField>,
    pub max_axis_points: Option<MaxAxisPointsField>,
}

/// Read-only metadata extracted from `/begin RECORD_LAYOUT ... /end RECORD_LAYOUT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordLayoutInfo {
    pub name: String,
    pub line: usize,
    pub fnc_values_datatype: Option<String>,
    pub fnc_values_dt_token_idx: Option<usize>,
    pub axis_pts_x_datatype: Option<String>,
    pub axis_pts_x_dt_token_idx: Option<usize>,
    pub body_tokens: Vec<String>,
}

/// Parsed representation of an ASAP2 (`.a2l`) file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedA2l {
    pub blocks: Vec<A2lBlock>,
    pub record_layouts: BTreeMap<String, RecordLayoutInfo>,
    pub duplicate_record_layouts: Vec<RecordLayoutInfo>,
    pub includes: Vec<IncludeDirective>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TokenKind {
    Word,
    String(String),
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokenKind,
    raw: String,
    span: Span,
    line: usize,
}

/// Parse an `.a2l` document into span-annotated blocks, `RECORD_LAYOUT` metadata, and `/include` directives.
pub fn parse_a2l(source: &str) -> Result<ParsedA2l, String> {
    let tokens = tokenize(source)?;
    let mut blocks = Vec::new();
    let mut record_layouts = BTreeMap::new();
    let mut duplicate_record_layouts = Vec::new();
    let mut includes = Vec::new();

    let mut i = 0usize;
    while i < tokens.len() {
        if tokens[i].kind == TokenKind::Word && tokens[i].raw == "/include" {
            let inc_line = tokens[i].line;
            let Some(path_tok) = tokens.get(i + 1) else {
                return Err(format!(
                    "line {inc_line}: missing file path after '/include'"
                ));
            };
            let path = match &path_tok.kind {
                TokenKind::String(s) => s.clone(),
                TokenKind::Word => path_tok.raw.clone(),
            };
            if path.trim().is_empty() {
                return Err(format!("line {inc_line}: empty file path in '/include'"));
            }
            includes.push(IncludeDirective {
                path,
                line: inc_line,
            });
            i += 2;
            continue;
        }
        if tokens[i].kind == TokenKind::Word && tokens[i].raw == "/begin" {
            let Some(kind_tok) = tokens.get(i + 1) else {
                return Err(format!(
                    "line {}: unexpected end of file after '/begin'",
                    tokens[i].line
                ));
            };
            let block_tag = kind_tok.raw.as_str();
            let block_line = tokens[i].line;
            match block_tag {
                "MEASUREMENT" => {
                    let (block, next_i) = parse_measurement(&tokens, i + 2, block_line)?;
                    blocks.push(block);
                    i = next_i;
                    continue;
                }
                "CHARACTERISTIC" => {
                    let (block, next_i) = parse_characteristic(&tokens, i + 2, block_line)?;
                    blocks.push(block);
                    i = next_i;
                    continue;
                }
                "AXIS_PTS" => {
                    let (block, next_i) = parse_axis_pts(&tokens, i + 2, block_line)?;
                    blocks.push(block);
                    i = next_i;
                    continue;
                }
                "RECORD_LAYOUT" => {
                    let (layout, next_i) = parse_record_layout(&tokens, i + 2, block_line)?;
                    if record_layouts.contains_key(&layout.name) {
                        duplicate_record_layouts.push(layout);
                    } else {
                        record_layouts.insert(layout.name.clone(), layout);
                    }
                    i = next_i;
                    continue;
                }
                _ => {
                    // Other blocks (PROJECT, MODULE, IF_DATA, COMPU_METHOD, etc.)
                    // are traversed so nested MODULE -> MEASUREMENT blocks are visited,
                    // while IF_DATA blocks are skipped verbatim.
                    if block_tag == "IF_DATA" {
                        i = skip_block(&tokens, i + 2, "IF_DATA", block_line)?;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }

    Ok(ParsedA2l {
        blocks,
        record_layouts,
        duplicate_record_layouts,
        includes,
    })
}

fn tokenize(source: &str) -> Result<Vec<Token>, String> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut tokens = Vec::new();

    while i < len {
        let b = bytes[i];
        // Whitespace
        if b.is_ascii_whitespace() {
            if b == b'\n' {
                line += 1;
            }
            i += 1;
            continue;
        }
        // Line comment: // ...
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // Block comment: /* ... */
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start_line = line;
            i += 2;
            let mut closed = false;
            while i + 1 < len {
                if bytes[i] == b'\n' {
                    line += 1;
                }
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return Err(format!(
                    "line {start_line}: unterminated block comment '/*'"
                ));
            }
            continue;
        }
        // Quoted string: "..."
        if b == b'"' {
            let start = i;
            let start_line = line;
            i += 1;
            let mut unescaped = String::new();
            let mut closed = false;
            while i < len {
                let c = bytes[i];
                if c == b'\n' {
                    line += 1;
                }
                if c == b'\\' && i + 1 < len {
                    let next_ch = source[i + 1..].chars().next().unwrap_or('\0');
                    match next_ch {
                        '"' => unescaped.push('"'),
                        '\\' => unescaped.push('\\'),
                        'n' => unescaped.push('\n'),
                        'r' => unescaped.push('\r'),
                        't' => unescaped.push('\t'),
                        '\n' => {
                            line += 1;
                            unescaped.push('\\');
                            unescaped.push('\n');
                        }
                        other => {
                            unescaped.push('\\');
                            unescaped.push(other);
                        }
                    }
                    i += 1 + next_ch.len_utf8();
                    continue;
                }
                if c == b'"' {
                    // ASAP2 also allows "" inside strings as an escaped quote
                    if i + 1 < len && bytes[i + 1] == b'"' {
                        unescaped.push('"');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    closed = true;
                    break;
                }
                // Preserve valid UTF-8 characters inside strings
                let ch = source[i..].chars().next().unwrap_or('\0');
                unescaped.push(ch);
                i += ch.len_utf8();
            }
            if !closed {
                return Err(format!("line {start_line}: unterminated string literal"));
            }
            tokens.push(Token {
                kind: TokenKind::String(unescaped),
                raw: source[start..i].to_string(),
                span: Span::new(start, i),
                line: start_line,
            });
            continue;
        }

        // Word / keyword / number / directive (/begin, /end, /include)
        let start = i;
        let start_line = line;
        while i < len && !bytes[i].is_ascii_whitespace() {
            if bytes[i] == b'"' {
                break;
            }
            if bytes[i] == b'/' && i + 1 < len && (bytes[i + 1] == b'/' || bytes[i + 1] == b'*') {
                break;
            }
            let ch = source[i..].chars().next().unwrap_or('\0');
            i += ch.len_utf8();
        }
        tokens.push(Token {
            kind: TokenKind::Word,
            raw: source[start..i].to_string(),
            span: Span::new(start, i),
            line: start_line,
        });
    }

    Ok(tokens)
}

fn skip_block(
    tokens: &[Token],
    mut i: usize,
    tag: &str,
    start_line: usize,
) -> Result<usize, String> {
    let mut depth = 1usize;
    while i < tokens.len() {
        if tokens[i].kind == TokenKind::Word {
            if tokens[i].raw == "/begin" {
                depth += 1;
                i += 2;
                continue;
            }
            if tokens[i].raw == "/end" {
                depth -= 1;
                if depth == 0 {
                    return Ok((i + 2).min(tokens.len()));
                }
                i += 2;
                continue;
            }
        }
        i += 1;
    }
    Err(format!(
        "line {start_line}: missing '/end {tag}' for '/begin {tag}'"
    ))
}

struct OptionalFields {
    address: Option<AddressField>,
    symbol_link: Option<SymbolLink>,
    matrix_dim: Option<MatrixDimField>,
    bit_mask: Option<BitMaskField>,
}

fn parse_measurement(
    tokens: &[Token],
    start_idx: usize,
    block_line: usize,
) -> Result<(A2lBlock, usize), String> {
    // /begin MEASUREMENT Name "LongId" Datatype Conversion Resolution Accuracy Lower Upper
    if start_idx + 8 > tokens.len() {
        return Err(format!(
            "line {block_line}: truncated MEASUREMENT header (expected 8 positional fields)"
        ));
    }
    let name = tokens[start_idx].raw.clone();
    let dt_tok = &tokens[start_idx + 2];
    let datatype = Some(DataTypeField {
        raw: dt_tok.raw.clone(),
        span: dt_tok.span,
    });

    let mut fields = OptionalFields {
        address: None,
        symbol_link: None,
        matrix_dim: None,
        bit_mask: None,
    };

    let mut i = start_idx + 8;
    let block_end_offset =
        parse_block_optional_fields(tokens, &mut i, "MEASUREMENT", block_line, &mut fields)?;

    Ok((
        A2lBlock {
            kind: A2lBlockKind::Measurement,
            name,
            line: block_line,
            block_end_offset,
            address: fields.address,
            datatype,
            deposit_layout: None,
            deposit_layout_span: None,
            symbol_link: fields.symbol_link,
            matrix_dim: fields.matrix_dim,
            bit_mask: fields.bit_mask,
            max_axis_points: None,
        },
        i,
    ))
}

fn parse_characteristic(
    tokens: &[Token],
    start_idx: usize,
    block_line: usize,
) -> Result<(A2lBlock, usize), String> {
    // /begin CHARACTERISTIC Name "LongId" Type Address Deposit MaxDiff Conversion Lower Upper
    if start_idx + 9 > tokens.len() {
        return Err(format!(
            "line {block_line}: truncated CHARACTERISTIC header (expected 9 positional fields)"
        ));
    }
    let name = tokens[start_idx].raw.clone();
    let addr_tok = &tokens[start_idx + 3];
    let addr_val = parse_u32_literal(&addr_tok.raw).map_err(|e| {
        format!(
            "line {}: invalid CHARACTERISTIC '{}' address '{}': {e}",
            addr_tok.line, name, addr_tok.raw
        )
    })?;
    let deposit_tok = &tokens[start_idx + 4];
    let deposit_layout = Some(deposit_tok.raw.clone());
    let deposit_layout_span = Some(deposit_tok.span);

    let mut fields = OptionalFields {
        address: Some(AddressField {
            value: addr_val,
            span: addr_tok.span,
        }),
        symbol_link: None,
        matrix_dim: None,
        bit_mask: None,
    };

    let mut i = start_idx + 9;
    let block_end_offset =
        parse_block_optional_fields(tokens, &mut i, "CHARACTERISTIC", block_line, &mut fields)?;

    Ok((
        A2lBlock {
            kind: A2lBlockKind::Characteristic,
            name,
            line: block_line,
            block_end_offset,
            address: fields.address,
            datatype: None,
            deposit_layout,
            deposit_layout_span,
            symbol_link: fields.symbol_link,
            matrix_dim: fields.matrix_dim,
            bit_mask: fields.bit_mask,
            max_axis_points: None,
        },
        i,
    ))
}

fn parse_axis_pts(
    tokens: &[Token],
    start_idx: usize,
    block_line: usize,
) -> Result<(A2lBlock, usize), String> {
    // /begin AXIS_PTS Name "LongId" Address InputQuantity Deposit MaxDiff Conversion MaxAxisPoints Lower Upper
    if start_idx + 10 > tokens.len() {
        return Err(format!(
            "line {block_line}: truncated AXIS_PTS header (expected 10 positional fields)"
        ));
    }
    let name = tokens[start_idx].raw.clone();
    let addr_tok = &tokens[start_idx + 2];
    let addr_val = parse_u32_literal(&addr_tok.raw).map_err(|e| {
        format!(
            "line {}: invalid AXIS_PTS '{}' address '{}': {e}",
            addr_tok.line, name, addr_tok.raw
        )
    })?;
    let deposit_tok = &tokens[start_idx + 4];
    let deposit_layout = Some(deposit_tok.raw.clone());
    let deposit_layout_span = Some(deposit_tok.span);
    let max_pts_tok = &tokens[start_idx + 7];
    let max_pts_val = parse_u32_literal(&max_pts_tok.raw).map_err(|e| {
        format!(
            "line {}: invalid AXIS_PTS '{}' MaxAxisPoints '{}': {e}",
            max_pts_tok.line, name, max_pts_tok.raw
        )
    })?;
    let max_axis_points = Some(MaxAxisPointsField {
        value: max_pts_val,
        span: max_pts_tok.span,
    });

    let mut fields = OptionalFields {
        address: Some(AddressField {
            value: addr_val,
            span: addr_tok.span,
        }),
        symbol_link: None,
        matrix_dim: None,
        bit_mask: None,
    };

    let mut i = start_idx + 10;
    let block_end_offset =
        parse_block_optional_fields(tokens, &mut i, "AXIS_PTS", block_line, &mut fields)?;

    Ok((
        A2lBlock {
            kind: A2lBlockKind::AxisPts,
            name,
            line: block_line,
            block_end_offset,
            address: fields.address,
            datatype: None,
            deposit_layout,
            deposit_layout_span,
            symbol_link: fields.symbol_link,
            matrix_dim: fields.matrix_dim,
            bit_mask: fields.bit_mask,
            max_axis_points,
        },
        i,
    ))
}

fn parse_block_optional_fields(
    tokens: &[Token],
    i: &mut usize,
    block_tag: &str,
    block_line: usize,
    fields: &mut OptionalFields,
) -> Result<usize, String> {
    let address = &mut fields.address;
    let symbol_link = &mut fields.symbol_link;
    let matrix_dim = &mut fields.matrix_dim;
    let bit_mask = &mut fields.bit_mask;
    while *i < tokens.len() {
        let tok = &tokens[*i];
        if tok.kind == TokenKind::Word {
            if tok.raw == "/end" {
                let end_offset = tok.span.start;
                *i = (*i + 2).min(tokens.len());
                return Ok(end_offset);
            }
            if tok.raw == "/include" {
                return Err(format!(
                    "line {}: '/include' directive inside {block_tag} block is not supported",
                    tok.line
                ));
            }
            if tok.raw == "/begin" {
                let nested_tag = tokens.get(*i + 1).map_or("<unknown>", |t| t.raw.as_str());
                *i = skip_block(tokens, *i + 2, nested_tag, tok.line)?;
                continue;
            }
            match tok.raw.as_str() {
                "ECU_ADDRESS" => {
                    let val_tok = tokens.get(*i + 1).ok_or_else(|| {
                        format!("line {}: missing value after ECU_ADDRESS", tok.line)
                    })?;
                    let val = parse_u32_literal(&val_tok.raw).map_err(|e| {
                        format!(
                            "line {}: invalid ECU_ADDRESS '{}': {e}",
                            val_tok.line, val_tok.raw
                        )
                    })?;
                    *address = Some(AddressField {
                        value: val,
                        span: val_tok.span,
                    });
                    *i += 2;
                    continue;
                }
                "SYMBOL_LINK" => {
                    let sym_tok = tokens.get(*i + 1).ok_or_else(|| {
                        format!("line {}: missing symbol name after SYMBOL_LINK", tok.line)
                    })?;
                    let sym_name = match &sym_tok.kind {
                        TokenKind::String(s) => s.clone(),
                        TokenKind::Word => sym_tok.raw.clone(),
                    };
                    let off_tok = tokens.get(*i + 2).ok_or_else(|| {
                        format!("line {}: missing offset after SYMBOL_LINK", tok.line)
                    })?;
                    let offset = parse_i64_literal(&off_tok.raw).map_err(|e| {
                        format!(
                            "line {}: invalid SYMBOL_LINK offset '{}': {e}",
                            off_tok.line, off_tok.raw
                        )
                    })?;
                    *symbol_link = Some(SymbolLink {
                        symbol: sym_name,
                        offset,
                    });
                    *i += 3;
                    continue;
                }
                "BIT_MASK" => {
                    let val_tok = tokens.get(*i + 1).ok_or_else(|| {
                        format!("line {}: missing value after BIT_MASK", tok.line)
                    })?;
                    let val = parse_u64_literal(&val_tok.raw).map_err(|e| {
                        format!(
                            "line {}: invalid BIT_MASK '{}': {e}",
                            val_tok.line, val_tok.raw
                        )
                    })?;
                    *bit_mask = Some(BitMaskField {
                        value: val,
                        span: val_tok.span,
                        directive_span: Span::new(tok.span.start, val_tok.span.end),
                    });
                    *i += 2;
                    continue;
                }
                "MATRIX_DIM" => {
                    let mut dims = Vec::new();
                    let mut j = *i + 1;
                    let first_start = tokens
                        .get(j)
                        .ok_or_else(|| {
                            format!("line {}: missing dimensions after MATRIX_DIM", tok.line)
                        })?
                        .span
                        .start;
                    let mut last_end = first_start;
                    while j < tokens.len() && dims.len() < 3 {
                        if tokens[j].kind == TokenKind::Word
                            && let Ok(dim) = parse_u32_literal(&tokens[j].raw)
                        {
                            dims.push(dim);
                            last_end = tokens[j].span.end;
                            j += 1;
                        } else {
                            break;
                        }
                    }
                    if dims.is_empty() {
                        return Err(format!(
                            "line {}: expected at least one integer dimension after MATRIX_DIM",
                            tok.line
                        ));
                    }
                    *matrix_dim = Some(MatrixDimField {
                        dims,
                        span: Span::new(first_start, last_end),
                        directive_span: Span::new(tok.span.start, last_end),
                    });
                    *i = j;
                    continue;
                }
                _ => {}
            }
        }
        *i += 1;
    }

    Err(format!(
        "line {block_line}: missing '/end {block_tag}' for '/begin {block_tag}'"
    ))
}

fn parse_record_layout(
    tokens: &[Token],
    start_idx: usize,
    block_line: usize,
) -> Result<(RecordLayoutInfo, usize), String> {
    if start_idx >= tokens.len() {
        return Err(format!("line {block_line}: truncated RECORD_LAYOUT header"));
    }
    let name = tokens[start_idx].raw.clone();
    let mut fnc_values_datatype = None;
    let mut fnc_values_dt_token_idx = None;
    let mut axis_pts_x_datatype = None;
    let mut axis_pts_x_dt_token_idx = None;
    let mut body_tokens = Vec::new();
    let mut nested_depth = 0usize;

    let mut i = start_idx + 1;
    while i < tokens.len() {
        if tokens[i].kind == TokenKind::Word {
            if tokens[i].raw == "/include" {
                return Err(format!(
                    "line {}: '/include' directive inside RECORD_LAYOUT block is not supported",
                    tokens[i].line
                ));
            }
            if tokens[i].raw == "/end" {
                if nested_depth == 0 {
                    return Ok((
                        RecordLayoutInfo {
                            name,
                            line: block_line,
                            fnc_values_datatype,
                            fnc_values_dt_token_idx,
                            axis_pts_x_datatype,
                            axis_pts_x_dt_token_idx,
                            body_tokens,
                        },
                        (i + 2).min(tokens.len()),
                    ));
                }
                nested_depth -= 1;
                body_tokens.push(tokens[i].raw.clone());
                if let Some(tag_tok) = tokens.get(i + 1) {
                    body_tokens.push(tag_tok.raw.clone());
                }
                i = (i + 2).min(tokens.len());
                continue;
            }
            if tokens[i].raw == "/begin" {
                nested_depth += 1;
                body_tokens.push(tokens[i].raw.clone());
                if let Some(tag_tok) = tokens.get(i + 1) {
                    body_tokens.push(tag_tok.raw.clone());
                }
                i = (i + 2).min(tokens.len());
                continue;
            }
            if nested_depth == 0
                && tokens[i].raw == "FNC_VALUES"
                && fnc_values_datatype.is_none()
                && let Some(dt) = tokens.get(i + 2)
            {
                fnc_values_datatype = Some(dt.raw.clone());
                fnc_values_dt_token_idx = Some(body_tokens.len() + 2);
            }
            if nested_depth == 0
                && tokens[i].raw == "AXIS_PTS_X"
                && axis_pts_x_datatype.is_none()
                && let Some(dt) = tokens.get(i + 2)
            {
                axis_pts_x_datatype = Some(dt.raw.clone());
                axis_pts_x_dt_token_idx = Some(body_tokens.len() + 2);
            }
        }
        body_tokens.push(tokens[i].raw.clone());
        i += 1;
    }

    Err(format!(
        "line {block_line}: missing '/end RECORD_LAYOUT' for '{name}'"
    ))
}

fn parse_u32_literal(raw: &str) -> Result<u32, String> {
    let trimmed = raw.trim();
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16).map_err(|_| format!("not a valid hex u32: '{raw}'"))
    } else {
        trimmed
            .parse::<u32>()
            .map_err(|_| format!("not a valid decimal u32: '{raw}'"))
    }
}

fn parse_u64_literal(raw: &str) -> Result<u64, String> {
    let trimmed = raw.trim();
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u64::from_str_radix(hex, 16).map_err(|_| format!("not a valid hex u64: '{raw}'"))
    } else {
        trimmed
            .parse::<u64>()
            .map_err(|_| format!("not a valid decimal u64: '{raw}'"))
    }
}

fn parse_i64_literal(raw: &str) -> Result<i64, String> {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('-') {
        let mag = parse_u64_literal(rest)?;
        i64::try_from(mag)
            .map(|v| -v)
            .map_err(|_| format!("signed integer overflow: '{raw}'"))
    } else if let Some(rest) = trimmed.strip_prefix('+') {
        let mag = parse_u64_literal(rest)?;
        i64::try_from(mag).map_err(|_| format!("signed integer overflow: '{raw}'"))
    } else {
        let mag = parse_u64_literal(trimmed)?;
        i64::try_from(mag).map_err(|_| format!("signed integer overflow: '{raw}'"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_utf8_and_newline_backslash_escapes_without_panicking() {
        let src = r#"/begin PROJECT P "line1\
µ_unit"
  /begin MODULE M "ok\é"
    /begin MEASUREMENT Temp "deg\°C"
      ULONG NO_COMPU_METHOD 1 0 0 100
      ECU_ADDRESS 0x70000000
      SYMBOL_LINK "g_temp" 0
    /end MEASUREMENT
  /end MODULE
/end PROJECT
"#;
        let parsed = parse_a2l(src).expect("UTF-8 backslash escapes must parse cleanly");
        assert_eq!(parsed.blocks.len(), 1);
        assert_eq!(parsed.blocks[0].name, "Temp");
        assert_eq!(parsed.blocks[0].line, 4);
    }

    #[test]
    fn parses_include_directives_and_directive_spans() {
        let src = r#"/begin PROJECT P ""
  /begin MODULE M ""
    /include "sub/cal_a.a2l"
    /include cal_b.a2l
    /begin CHARACTERISTIC Gain ""
      VALUE 0x00000000 RL_F32 0 CM 0 10
      MATRIX_DIM 4 2
      BIT_MASK 0xF
    /end CHARACTERISTIC
  /end MODULE
/end PROJECT
"#;
        let parsed = parse_a2l(src).unwrap();
        assert_eq!(parsed.includes.len(), 2);
        assert_eq!(parsed.includes[0].path, "sub/cal_a.a2l");
        assert_eq!(parsed.includes[0].line, 3);
        assert_eq!(parsed.includes[1].path, "cal_b.a2l");
        assert_eq!(parsed.includes[1].line, 4);

        let blk = &parsed.blocks[0];
        let dep_span = blk.deposit_layout_span.unwrap();
        assert_eq!(&src[dep_span.start..dep_span.end], "RL_F32");
        let md = blk.matrix_dim.as_ref().unwrap();
        assert_eq!(
            &src[md.directive_span.start..md.directive_span.end],
            "MATRIX_DIM 4 2"
        );
        let bm = blk.bit_mask.unwrap();
        assert_eq!(
            &src[bm.directive_span.start..bm.directive_span.end],
            "BIT_MASK 0xF"
        );

        assert!(parse_a2l("/include").is_err());
        assert!(parse_a2l("/include \"\"").is_err());
    }

    #[test]
    fn captures_record_layout_tokens_and_rejects_include_inside_blocks() {
        let src = r#"/begin PROJECT P ""
  /begin MODULE M ""
    /begin RECORD_LAYOUT RL_CURVE
      NO_AXIS_PTS_X 1 UWORD
      AXIS_PTS_X 2 UWORD INDEX_INCR DIRECT
      FNC_VALUES 3 FLOAT32_IEEE COLUMN_DIR DIRECT
      ALIGNMENT_WORD 2
    /end RECORD_LAYOUT
  /end MODULE
/end PROJECT
"#;
        let parsed = parse_a2l(src).unwrap();
        let rl = parsed.record_layouts.get("RL_CURVE").unwrap();
        assert_eq!(rl.line, 3);
        assert_eq!(rl.axis_pts_x_datatype.as_deref(), Some("UWORD"));
        assert_eq!(rl.fnc_values_datatype.as_deref(), Some("FLOAT32_IEEE"));
        assert_eq!(rl.body_tokens[rl.axis_pts_x_dt_token_idx.unwrap()], "UWORD");
        assert_eq!(
            rl.body_tokens[rl.fnc_values_dt_token_idx.unwrap()],
            "FLOAT32_IEEE"
        );
        assert!(rl.body_tokens.contains(&"ALIGNMENT_WORD".to_string()));

        let bad_meas = r#"/begin MEASUREMENT Bad ""
  UWORD NO_COMPU_METHOD 1 0 0 10
  /include "nested.a2l"
/end MEASUREMENT
"#;
        let err = parse_a2l(bad_meas).unwrap_err();
        assert!(err.contains("line 3:"), "err: {err}");
        assert!(err.contains("/include"), "err: {err}");

        let bad_rl = r#"/begin RECORD_LAYOUT Bad
  /include "nested.a2l"
/end RECORD_LAYOUT
"#;
        assert!(parse_a2l(bad_rl).is_err());
    }
}
