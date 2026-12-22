//! Reader for the subset of a SCIP index the call-graph overlay needs. Hand-written instead
//! of `prost` (decision D-S2). Field numbers follow `scip.proto` in `scip-code/scip`.

use anyhow::{Context, Result, anyhow, bail};

/// `SymbolRole.Definition`.
pub const ROLE_DEFINITION: u64 = 0x1;

/// `PositionEncoding`: 0 is unspecified.
pub const ENCODING_UTF8: u64 = 1;
pub const ENCODING_UTF16: u64 = 2;
pub const ENCODING_UTF32: u64 = 3;

/// 0-based line and column; columns count in the document's position encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Range {
    pub start: (u32, u32),
    pub end: (u32, u32),
}

#[derive(Debug, Default)]
pub struct Occurrence {
    pub range: Range,
    pub symbol: String,
    pub roles: u64,
    pub enclosing: Option<Range>,
}

#[derive(Debug, Default)]
pub struct Document {
    pub relative_path: String,
    pub encoding: u64,
    pub occurrences: Vec<Occurrence>,
}

#[derive(Debug, Default)]
pub struct Index {
    pub project_root: String,
    pub documents: Vec<Document>,
}

enum Value<'a> {
    Int(u64),
    Bytes(&'a [u8]),
    Fixed,
}

fn varint(buf: &mut &[u8]) -> Result<u64> {
    let mut out = 0u64;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = buf
            .split_first()
            .ok_or_else(|| anyhow!("truncated varint"))?;
        *buf = rest;
        out |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(out);
        }
    }
    bail!("varint longer than 64 bits")
}

fn take<'a>(buf: &mut &'a [u8], len: usize) -> Result<&'a [u8]> {
    let (head, rest) = buf
        .split_at_checked(len)
        .ok_or_else(|| anyhow!("truncated field"))?;
    *buf = rest;
    Ok(head)
}

/// Calls `visit(field_number, value)` for every field of one message.
fn fields<'a>(
    mut buf: &'a [u8],
    mut visit: impl FnMut(u64, Value<'a>) -> Result<()>,
) -> Result<()> {
    while !buf.is_empty() {
        let key = varint(&mut buf)?;
        let value = match key & 7 {
            0 => Value::Int(varint(&mut buf)?),
            1 => {
                take(&mut buf, 8)?;
                Value::Fixed
            }
            2 => {
                let len = usize::try_from(varint(&mut buf)?)?;
                Value::Bytes(take(&mut buf, len)?)
            }
            5 => {
                take(&mut buf, 4)?;
                Value::Fixed
            }
            other => bail!("unsupported wire type {other}"),
        };
        visit(key >> 3, value)?;
    }
    Ok(())
}

fn text(bytes: &[u8]) -> Result<String> {
    let s = std::str::from_utf8(bytes).context("non-UTF-8 string field")?;
    Ok(s.to_string())
}

/// The deprecated `range`/`enclosing_range` form: `[line, start, end]` or
/// `[start_line, start, end_line, end]`.
fn packed_range(mut bytes: &[u8]) -> Result<Option<Range>> {
    let mut n = Vec::with_capacity(4);
    while !bytes.is_empty() {
        n.push(varint(&mut bytes)? as u32);
    }
    Ok(match n[..] {
        [line, start, end] => Some(Range {
            start: (line, start),
            end: (line, end),
        }),
        [line, start, end_line, end] => Some(Range {
            start: (line, start),
            end: (end_line, end),
        }),
        _ => None,
    })
}

/// The int fields 1..=4 of a typed range message; proto3 omits zero fields.
fn int_fields(bytes: &[u8]) -> Result<[u32; 4]> {
    let mut n = [0u32; 4];
    fields(bytes, |field, value| {
        if let (1..=4, Value::Int(v)) = (field, value) {
            n[field as usize - 1] = v as u32;
        }
        Ok(())
    })?;
    Ok(n)
}

fn single_line_range(bytes: &[u8]) -> Result<Range> {
    let [line, start, end, _] = int_fields(bytes)?;
    Ok(Range {
        start: (line, start),
        end: (line, end),
    })
}

fn multi_line_range(bytes: &[u8]) -> Result<Range> {
    let [start_line, start, end_line, end] = int_fields(bytes)?;
    Ok(Range {
        start: (start_line, start),
        end: (end_line, end),
    })
}

fn occurrence(bytes: &[u8]) -> Result<Occurrence> {
    let mut out = Occurrence::default();
    fields(bytes, |field, value| {
        match (field, value) {
            (1, Value::Bytes(b)) => out.range = packed_range(b)?.unwrap_or_default(),
            (2, Value::Bytes(b)) => out.symbol = text(b)?,
            (3, Value::Int(v)) => out.roles = v,
            (7, Value::Bytes(b)) => out.enclosing = packed_range(b)?,
            (8, Value::Bytes(b)) => out.range = single_line_range(b)?,
            (9, Value::Bytes(b)) => out.range = multi_line_range(b)?,
            (10, Value::Bytes(b)) => out.enclosing = Some(single_line_range(b)?),
            (11, Value::Bytes(b)) => out.enclosing = Some(multi_line_range(b)?),
            _ => {}
        }
        Ok(())
    })?;
    Ok(out)
}

fn document(bytes: &[u8]) -> Result<Document> {
    let mut out = Document::default();
    fields(bytes, |field, value| {
        match (field, value) {
            (1, Value::Bytes(b)) => out.relative_path = text(b)?,
            (2, Value::Bytes(b)) => out.occurrences.push(occurrence(b)?),
            (6, Value::Int(v)) => out.encoding = v,
            _ => {}
        }
        Ok(())
    })?;
    Ok(out)
}

pub fn decode(bytes: &[u8]) -> Result<Index> {
    let mut out = Index::default();
    fields(bytes, |field, value| {
        match (field, value) {
            // Metadata.project_root
            (1, Value::Bytes(b)) => fields(b, |field, value| {
                if let (3, Value::Bytes(root)) = (field, value) {
                    out.project_root = text(root)?;
                }
                Ok(())
            })?,
            (2, Value::Bytes(b)) => out.documents.push(document(b)?),
            _ => {}
        }
        Ok(())
    })?;
    Ok(out)
}

/// Protobuf writers for fixtures.
#[cfg(test)]
pub(crate) mod encode {
    use super::Range;

    fn varint(out: &mut Vec<u8>, mut v: u64) {
        while v >= 0x80 {
            out.push((v as u8) | 0x80);
            v >>= 7;
        }
        out.push(v as u8);
    }

    fn bytes(out: &mut Vec<u8>, field: u64, value: &[u8]) {
        varint(out, field << 3 | 2);
        varint(out, value.len() as u64);
        out.extend_from_slice(value);
    }

    fn packed(range: Range) -> Vec<u8> {
        let mut out = Vec::new();
        for n in [range.start.0, range.start.1, range.end.0, range.end.1] {
            varint(&mut out, n.into());
        }
        out
    }

    pub fn occurrence(range: Range, symbol: &str, roles: u64, enclosing: Option<Range>) -> Vec<u8> {
        let mut out = Vec::new();
        bytes(&mut out, 1, &packed(range));
        bytes(&mut out, 2, symbol.as_bytes());
        varint(&mut out, 3 << 3);
        varint(&mut out, roles);
        if let Some(e) = enclosing {
            bytes(&mut out, 7, &packed(e));
        }
        out
    }

    pub fn document(path: &str, encoding: u64, occurrences: &[Vec<u8>]) -> Vec<u8> {
        let mut out = Vec::new();
        bytes(&mut out, 1, path.as_bytes());
        for o in occurrences {
            bytes(&mut out, 2, o);
        }
        varint(&mut out, 6 << 3);
        varint(&mut out, encoding);
        out
    }

    pub fn index(project_root: &str, documents: &[Vec<u8>]) -> Vec<u8> {
        let mut metadata = Vec::new();
        bytes(&mut metadata, 3, project_root.as_bytes());
        let mut out = Vec::new();
        bytes(&mut out, 1, &metadata);
        for d in documents {
            bytes(&mut out, 2, d);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_round_trip_documents_and_ranges_when_decoding() {
        let range = Range {
            start: (2, 4),
            end: (2, 7),
        };
        let occurrence = encode::occurrence(range, "a b().", ROLE_DEFINITION, Some(range));
        let bytes = encode::index("file:///r", &[encode::document("a.rs", 1, &[occurrence])]);
        let index = decode(&bytes).unwrap();
        assert_eq!(index.project_root, "file:///r");
        let doc = &index.documents[0];
        assert_eq!((doc.relative_path.as_str(), doc.encoding), ("a.rs", 1));
        let o = &doc.occurrences[0];
        assert_eq!((o.range, o.enclosing), (range, Some(range)));
        assert_eq!((o.symbol.as_str(), o.roles), ("a b().", ROLE_DEFINITION));
    }

    #[test]
    fn should_read_typed_single_line_range_when_producer_uses_oneof() {
        // field 8 { line: 3, start_character: 1, end_character: 5 }
        let occurrence = [0x42, 6, 0x08, 3, 0x10, 1, 0x18, 5];
        let o = super::occurrence(&occurrence).unwrap();
        assert_eq!((o.range.start, o.range.end), ((3, 1), (3, 5)));
    }

    #[test]
    fn should_error_when_input_is_truncated() {
        assert!(decode(&[0x12, 10, 1]).is_err());
    }
}
