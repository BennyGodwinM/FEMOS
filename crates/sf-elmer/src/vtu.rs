//! Reader of VTK XML unstructured grids (`.vtu`): points and point data, with
//! `ascii`, inline base64 and appended (raw or base64) arrays, plain or zlib
//! compressed. No XML library: the header is a flat list of tags, and raw
//! appended data is not XML at all.
//!
//! ElmerSolver's own writer (`VtuOutputSolver.F90`) produces raw appended or
//! ASCII arrays; the other two forms are read because other tools rewrite them.

/// Largest array accepted, in bytes (a guard against broken headers).
const MAX_BYTES: usize = 1 << 31;

/// One point data array.
#[derive(Clone, PartialEq, Debug)]
pub struct Array {
    pub name: String,
    pub components: usize,
    pub values: Vec<f64>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Grid {
    pub points: Vec<[f64; 3]>,
    pub point_data: Vec<Array>,
}

struct Tag<'a> {
    name: &'a str,
    attributes: Vec<(&'a str, &'a str)>,
    closing: bool,
    self_closed: bool,
    /// Where the text after the tag starts.
    end: usize,
    start: usize,
}

impl<'a> Tag<'a> {
    fn get(&self, key: &str) -> Option<&'a str> {
        self.attributes.iter().find(|a| a.0 == key).map(|a| a.1)
    }
}

fn next_tag(text: &str, from: usize) -> Option<Tag<'_>> {
    let start = from + text.get(from..)?.find('<')?;
    let close = start + text[start..].find('>')?;
    let mut inner = &text[start + 1..close];
    let closing = inner.starts_with('/');
    let self_closed = inner.ends_with('/');
    inner = inner.trim_start_matches('/').trim_end_matches('/').trim();
    let name = inner.split_whitespace().next().unwrap_or("");
    let mut rest = &inner[name.len()..];
    let mut attributes = Vec::new();
    while let Some((key, tail)) = rest.split_once('=') {
        let tail = tail.trim_start();
        let Some(quote) = tail.chars().next().filter(|c| *c == '"' || *c == '\'') else {
            break;
        };
        let Some((value, after)) = tail[1..].split_once(quote) else {
            break;
        };
        attributes.push((key.trim(), value));
        rest = after;
    }
    Some(Tag {
        name,
        attributes,
        closing,
        self_closed,
        end: close + 1,
        start,
    })
}

/// Decodes base64, ignoring blanks. Stops after `want` bytes when given.
/// Returns the bytes and how many characters of `text` were used.
fn base64(text: &[u8], want: Option<usize>) -> Result<(Vec<u8>, usize), String> {
    let mut out = Vec::new();
    let (mut group, mut held, mut padding, mut used) = (0u32, 0, 0, 0);
    for (i, &c) in text.iter().enumerate() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                padding += 1;
                0
            }
            c if c.is_ascii_whitespace() => continue,
            _ => break,
        };
        group = group << 6 | u32::from(v);
        held += 1;
        used = i + 1;
        if held == 4 {
            let bytes = group.to_be_bytes();
            out.extend_from_slice(&bytes[1..4 - padding.min(2)]);
            let done = padding > 0 || want.is_some_and(|w| out.len() >= w);
            (group, held, padding) = (0, 0, 0);
            if done {
                break;
            }
        }
    }
    if held != 0 {
        return Err("broken base64 data".to_string());
    }
    Ok((out, used))
}

#[derive(Clone, Copy)]
struct Encoding {
    big_endian: bool,
    wide_header: bool,
    compressed: bool,
}

fn uint(bytes: &[u8], at: usize, e: Encoding) -> Result<usize, String> {
    let width = if e.wide_header { 8 } else { 4 };
    let b = bytes
        .get(at..at + width)
        .ok_or("an array header is cut off")?;
    let fold = |v: u64, &x: &u8| v << 8 | u64::from(x);
    let v = if e.big_endian {
        b.iter().fold(0, fold)
    } else {
        b.iter().rev().fold(0, fold)
    };
    usize::try_from(v)
        .ok()
        .filter(|&v| v <= MAX_BYTES)
        .ok_or_else(|| "an array header holds an impossible size".to_string())
}

/// The bytes of one array from a binary stream: a header, then the data. In
/// base64 the header of a compressed array is encoded on its own.
fn block(data: &[u8], text64: bool, e: Encoding) -> Result<Vec<u8>, String> {
    let width = if e.wide_header { 8 } else { 4 };
    let head = |n: usize| -> Result<(Vec<u8>, usize), String> {
        if text64 {
            base64(data, Some(n))
        } else {
            let bytes = data.get(..n).ok_or("an array is cut off")?;
            Ok((bytes.to_vec(), n))
        }
    };
    if !e.compressed {
        let (bytes, _) = head(width)?;
        let length = uint(&bytes, 0, e)?;
        let (all, _) = if text64 {
            // Writers encode header and data as one stream or as two.
            let (first, used) = base64(data, Some(width))?;
            if first.len() == width {
                let (rest, more) = base64(&data[used..], Some(length))?;
                ([first, rest].concat(), used + more)
            } else {
                base64(data, Some(width + length))?
            }
        } else {
            head(width + length)?
        };
        return all
            .get(width..width + length)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| "an array is cut off".to_string());
    }
    // nblocks, block size, last block size, one compressed size per block.
    let (first, _) = head(width)?;
    let blocks = uint(&first, 0, e)?;
    if blocks > data.len() {
        return Err("an array header holds an impossible block count".to_string());
    }
    let header_bytes = (3 + blocks) * width;
    let (header, used) = head(header_bytes)?;
    let size = uint(&header, width, e)?;
    let last = uint(&header, 2 * width, e)?;
    let mut compressed = Vec::with_capacity(blocks);
    let mut total = 0usize;
    for i in 0..blocks {
        let n = uint(&header, (3 + i) * width, e)?;
        total = total.saturating_add(n);
        compressed.push(n);
    }
    let body = if text64 {
        base64(&data[used..], Some(total))?.0
    } else {
        data.get(used..used.saturating_add(total))
            .ok_or("an array is cut off")?
            .to_vec()
    };
    let mut out = Vec::new();
    let mut at = 0;
    for (i, n) in compressed.into_iter().enumerate() {
        let want = if i + 1 == blocks && last > 0 {
            last
        } else {
            size
        };
        if out.len().saturating_add(want) > MAX_BYTES {
            return Err("an array is too large".to_string());
        }
        let part = body
            .get(at..at + n)
            .ok_or("a compressed block is cut off")?;
        let plain = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(part, want)
            .map_err(|e| format!("a compressed block cannot be read: {e}"))?;
        out.extend(plain);
        at += n;
    }
    Ok(out)
}

fn numbers(bytes: &[u8], kind: &str, big_endian: bool) -> Result<Vec<f64>, String> {
    macro_rules! read {
        ($t:ty) => {{
            const W: usize = std::mem::size_of::<$t>();
            bytes
                .chunks_exact(W)
                .map(|c| {
                    let mut b = [0u8; W];
                    b.copy_from_slice(c);
                    (if big_endian {
                        <$t>::from_be_bytes(b)
                    } else {
                        <$t>::from_le_bytes(b)
                    }) as f64
                })
                .collect()
        }};
    }
    Ok(match kind {
        "Float32" => read!(f32),
        "Float64" => read!(f64),
        "Int8" => read!(i8),
        "UInt8" => read!(u8),
        "Int16" => read!(i16),
        "UInt16" => read!(u16),
        "Int32" => read!(i32),
        "UInt32" => read!(u32),
        "Int64" => read!(i64),
        "UInt64" => read!(u64),
        other => return Err(format!("unknown number type \"{other}\"")),
    })
}

/// Points and point data of a `.vtu` file; all pieces are joined.
pub fn parse(file: &[u8]) -> Result<Grid, String> {
    let marker = b"<AppendedData";
    let split = file.windows(marker.len()).position(|w| w == marker);
    let head_end = split.unwrap_or(file.len());
    let text = std::str::from_utf8(&file[..head_end])
        .map_err(|_| "the file header is not text".to_string())?;
    let mut appended: Option<(&[u8], bool)> = None;
    if let Some(at) = split {
        let tail = &file[at..];
        let close = tail
            .iter()
            .position(|&c| c == b'>')
            .ok_or("broken AppendedData tag")?;
        let base64_data = tail[..close].windows(6).any(|w| w == b"base64".as_slice());
        let start = tail[close..]
            .iter()
            .position(|&c| c == b'_')
            .ok_or("appended data has no start mark")?;
        appended = Some((&tail[close + start + 1..], base64_data));
    }

    let mut grid = Grid::default();
    let mut encoding = Encoding {
        big_endian: false,
        wide_header: false,
        compressed: false,
    };
    let (mut section, mut points, mut found, mut at) = ("", 0usize, false, 0);
    let mut piece_data: Vec<Array> = Vec::new();
    while let Some(tag) = next_tag(text, at) {
        at = tag.end;
        match (tag.name, tag.closing) {
            ("VTKFile", false) => {
                if tag.get("type") != Some("UnstructuredGrid") {
                    return Err("not a VTK unstructured grid".to_string());
                }
                found = true;
                encoding.big_endian = tag.get("byte_order") == Some("BigEndian");
                encoding.wide_header = tag.get("header_type") == Some("UInt64");
                match tag.get("compressor") {
                    None => {}
                    Some("vtkZLibDataCompressor") => encoding.compressed = true,
                    Some(other) => return Err(format!("unsupported compressor {other}")),
                }
            }
            ("Piece", false) => {
                points = tag
                    .get("NumberOfPoints")
                    .and_then(|v| v.parse().ok())
                    .filter(|&n| n <= MAX_BYTES / 24)
                    .ok_or("a piece without a usable NumberOfPoints")?;
            }
            ("Piece", true) => {
                for a in piece_data.drain(..) {
                    match grid.point_data.iter_mut().find(|b| b.name == a.name) {
                        Some(b) if b.components == a.components => b.values.extend(a.values),
                        Some(_) => return Err(format!("array {} changes its size", a.name)),
                        None => grid.point_data.push(a),
                    }
                }
            }
            ("PointData" | "Points" | "CellData" | "Cells", closing) => {
                section = if closing || tag.self_closed {
                    ""
                } else {
                    tag.name
                };
            }
            ("DataArray", false) if matches!(section, "PointData" | "Points") => {
                let name = tag.get("Name").unwrap_or("").to_string();
                let components: usize = tag
                    .get("NumberOfComponents")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1)
                    .clamp(1, 100);
                let kind = tag.get("type").unwrap_or("Float64");
                let body = if tag.self_closed {
                    ""
                } else {
                    let end = next_tag(text, tag.end).map_or(text.len(), |t| t.start);
                    &text[tag.end..end]
                };
                let values = match tag.get("format").unwrap_or("ascii") {
                    "ascii" => body
                        .split_ascii_whitespace()
                        .map(|v| {
                            v.parse::<f64>()
                                .map_err(|_| format!("array {name}: \"{v}\" is not a number"))
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                    "binary" => numbers(
                        &block(body.trim_start().as_bytes(), true, encoding)?,
                        kind,
                        encoding.big_endian,
                    )?,
                    "appended" => {
                        let (data, text64) = appended.ok_or("no appended data")?;
                        let offset: usize = tag
                            .get("offset")
                            .and_then(|v| v.parse().ok())
                            .ok_or("an appended array has no offset")?;
                        let data = data.get(offset..).ok_or("an offset is past the end")?;
                        numbers(&block(data, text64, encoding)?, kind, encoding.big_endian)?
                    }
                    other => return Err(format!("unknown array format \"{other}\"")),
                };
                if Some(values.len()) != points.checked_mul(components) {
                    return Err(format!(
                        "array {name} has {} values for {points} points of {components}",
                        values.len()
                    ));
                }
                if section == "Points" {
                    if components != 3 {
                        return Err("points do not have three coordinates".to_string());
                    }
                    grid.points.extend_from_slice(values.as_chunks::<3>().0);
                } else {
                    piece_data.push(Array {
                        name,
                        components,
                        values,
                    });
                }
            }
            _ => {}
        }
    }
    if !found {
        return Err("not a VTK XML file".to_string());
    }
    Ok(grid)
}
