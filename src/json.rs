//! Minimal JSON parser/emitter.
//!
//! mirror keeps its dependency footprint at zero runtime crates (per
//! `hard_constraints.max_deps = 12` and the principle that a 600-LoC tool
//! should not pull in serde). This module supplies just enough JSON
//! capability for parsing Claude session JSONL records and emitting the
//! sampling manifest.
//!
//! Not a general-purpose JSON library: it accepts the subset of JSON that
//! appears in Claude Code session JSONLs (objects, arrays, strings,
//! numbers, booleans, null) and emits compact output suitable for digest
//! comparison.

#![allow(
    clippy::as_conversions,
    clippy::cast_lossless,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::derive_partial_eq_without_eq,
    clippy::doc_markdown,
    clippy::missing_const_for_fn,
    clippy::missing_errors_doc,
    clippy::module_name_repetitions,
    clippy::needless_lifetimes,
    clippy::similar_names,
    clippy::too_many_lines
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;

/// A JSON value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// JSON null.
    Null,
    /// JSON boolean.
    Bool(bool),
    /// JSON number, preserved as the literal source string so we never
    /// round-trip-corrupt large session IDs encoded as numbers.
    Number(String),
    /// JSON string (decoded).
    String(String),
    /// JSON array.
    Array(Vec<Value>),
    /// JSON object. Uses a BTreeMap so emission is canonical (key-sorted).
    Object(BTreeMap<String, Value>),
}

impl Value {
    /// Get a field of an object, or `None` if not an object or key missing.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Self> {
        match self {
            Self::Object(m) => m.get(key),
            _ => None,
        }
    }

    /// String view if this value is a JSON string.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Integer view if this value is a JSON number that parses as i64.
    #[must_use]
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Number(n) => n.parse::<i64>().ok(),
            _ => None,
        }
    }

    /// Boolean view if this is a JSON boolean.
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// Object view if this is a JSON object.
    #[must_use]
    pub fn as_object(&self) -> Option<&BTreeMap<String, Self>> {
        match self {
            Self::Object(m) => Some(m),
            _ => None,
        }
    }

    /// Emit canonical JSON (object keys sorted lexicographically, no
    /// whitespace). Stable for digest computation.
    #[must_use]
    pub fn to_canonical(&self) -> String {
        let mut out = String::new();
        emit(self, &mut out);
        out
    }
}

fn emit(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(n) => out.push_str(n),
        Value::String(s) => emit_string(s, out),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                emit(item, out);
            }
            out.push(']');
        }
        Value::Object(m) => {
            out.push('{');
            for (i, (k, val)) in m.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                emit_string(k, out);
                out.push(':');
                emit(val, out);
            }
            out.push('}');
        }
    }
}

fn emit_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Parse-time error.
#[derive(Debug)]
pub struct ParseError {
    /// Human-readable diagnostic.
    pub msg: String,
    /// 0-indexed byte offset where the error was detected.
    pub offset: usize,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "json parse error at offset {}: {}", self.offset, self.msg)
    }
}

impl std::error::Error for ParseError {}

/// Parse a single JSON value from a string. Trailing whitespace is allowed;
/// trailing non-whitespace content is an error.
///
/// # Errors
///
/// Returns `ParseError` when the input is not valid JSON or contains
/// trailing non-whitespace bytes.
pub fn parse(s: &str) -> Result<Value, ParseError> {
    let mut p = Parser {
        bytes: s.as_bytes(),
        pos: 0,
    };
    p.skip_ws();
    let v = p.parse_value()?;
    p.skip_ws();
    if p.pos < p.bytes.len() {
        return Err(p.err("trailing content after value"));
    }
    Ok(v)
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn err(&self, msg: &str) -> ParseError {
        ParseError {
            msg: msg.to_string(),
            offset: self.pos,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, b: u8) -> Result<(), ParseError> {
        if self.peek() == Some(b) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.err(&format!("expected '{}'", b as char)))
        }
    }

    fn parse_value(&mut self) -> Result<Value, ParseError> {
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => self.parse_string().map(Value::String),
            Some(b't' | b'f') => self.parse_bool(),
            Some(b'n') => self.parse_null(),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            Some(_) | None => Err(self.err("unexpected token")),
        }
    }

    fn parse_object(&mut self) -> Result<Value, ParseError> {
        self.expect(b'{')?;
        let mut m = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Value::Object(m));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            self.expect(b':')?;
            let val = self.parse_value()?;
            m.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Value::Object(m));
                }
                _ => return Err(self.err("expected ',' or '}' in object")),
            }
        }
    }

    fn parse_array(&mut self) -> Result<Value, ParseError> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Value::Array(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Value::Array(items));
                }
                _ => return Err(self.err("expected ',' or ']' in array")),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, ParseError> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            match self.bump() {
                None => return Err(self.err("unterminated string")),
                Some(b'"') => return Ok(out),
                Some(b'\\') => match self.bump() {
                    Some(b'"') => out.push('"'),
                    Some(b'\\') => out.push('\\'),
                    Some(b'/') => out.push('/'),
                    Some(b'n') => out.push('\n'),
                    Some(b'r') => out.push('\r'),
                    Some(b't') => out.push('\t'),
                    Some(b'b') => out.push('\u{08}'),
                    Some(b'f') => out.push('\u{0c}'),
                    Some(b'u') => {
                        let hex = self.take_hex4()?;
                        if let Some(c) = char::from_u32(hex) {
                            out.push(c);
                        } else {
                            // Lone surrogate or invalid code point; emit
                            // U+FFFD rather than fail — session JSONLs in
                            // the wild are not always strict.
                            out.push('\u{fffd}');
                        }
                    }
                    _ => return Err(self.err("invalid escape")),
                },
                Some(b) => {
                    // Best-effort UTF-8 reconstruction: append the raw
                    // byte through char::from_u32 when it is ASCII; for
                    // multi-byte we collect until UTF-8 decodes.
                    if b.is_ascii() {
                        out.push(b as char);
                    } else {
                        // Slurp UTF-8 continuation bytes.
                        let start = self.pos - 1;
                        while let Some(nb) = self.peek() {
                            if (nb & 0xC0) == 0x80 {
                                self.pos += 1;
                            } else {
                                break;
                            }
                        }
                        let slice = self.bytes.get(start..self.pos).unwrap_or(&[]);
                        match std::str::from_utf8(slice) {
                            Ok(s) => out.push_str(s),
                            Err(_) => out.push('\u{fffd}'),
                        }
                    }
                }
            }
        }
    }

    fn take_hex4(&mut self) -> Result<u32, ParseError> {
        let mut v: u32 = 0;
        for _ in 0..4 {
            let b = self.bump().ok_or_else(|| self.err("unterminated \\u escape"))?;
            let d = match b {
                b'0'..=b'9' => u32::from(b - b'0'),
                b'a'..=b'f' => u32::from(b - b'a') + 10,
                b'A'..=b'F' => u32::from(b - b'A') + 10,
                _ => return Err(self.err("invalid hex digit in \\u escape")),
            };
            v = (v << 4) | d;
        }
        Ok(v)
    }

    fn parse_bool(&mut self) -> Result<Value, ParseError> {
        if self.bytes.get(self.pos..self.pos + 4) == Some(b"true") {
            self.pos += 4;
            Ok(Value::Bool(true))
        } else if self.bytes.get(self.pos..self.pos + 5) == Some(b"false") {
            self.pos += 5;
            Ok(Value::Bool(false))
        } else {
            Err(self.err("invalid boolean literal"))
        }
    }

    fn parse_null(&mut self) -> Result<Value, ParseError> {
        if self.bytes.get(self.pos..self.pos + 4) == Some(b"null") {
            self.pos += 4;
            Ok(Value::Null)
        } else {
            Err(self.err("invalid null literal"))
        }
    }

    fn parse_number(&mut self) -> Result<Value, ParseError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while matches!(self.peek(), Some(b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')) {
            self.pos += 1;
        }
        let slice = self.bytes.get(start..self.pos).unwrap_or(&[]);
        let s = std::str::from_utf8(slice).map_err(|_| self.err("non-utf8 in number"))?;
        if s.is_empty() {
            return Err(self.err("empty number"));
        }
        Ok(Value::Number(s.to_string()))
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_object() {
        let v = parse(r#"{"b":2,"a":[1,2,3],"c":"hi"}"#).expect("parse");
        // BTreeMap → canonical sorts keys: a, b, c.
        assert_eq!(v.to_canonical(), r#"{"a":[1,2,3],"b":2,"c":"hi"}"#);
    }

    #[test]
    fn escapes() {
        let v = parse(r#""line1\nline2""#).expect("parse");
        assert_eq!(v.as_str(), Some("line1\nline2"));
    }

    #[test]
    fn nested() {
        let v = parse(r#"{"x":{"y":{"z":null}}}"#).expect("parse");
        assert_eq!(
            v.get("x").and_then(|v| v.get("y")).and_then(|v| v.get("z")),
            Some(&Value::Null)
        );
    }

    #[test]
    fn rejects_trailing() {
        assert!(parse("1 trailing").is_err());
    }
}
