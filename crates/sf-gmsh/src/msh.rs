//! MSH 4.1 and 2.2 ASCII reader. It never panics; every error names its line.

use std::collections::BTreeMap;

use crate::Error;

/// A model entity of an MSH 4.1 file.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Entity {
    /// Minimum and maximum corner; for a point both are its position.
    pub bbox: [[f64; 3]; 2],
    pub physical: Vec<i64>,
    /// Tags of the bounding entities, signs removed.
    pub boundary: Vec<i64>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct MshElement {
    pub tag: u64,
    /// Gmsh element type number.
    pub kind: u32,
    /// Elementary entity the element belongs to.
    pub entity: i64,
    /// Its first physical group, 0 for none.
    pub physical: i64,
    pub nodes: Vec<u64>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Msh {
    /// "4.1" or "2.2".
    pub version: String,
    pub nodes: BTreeMap<u64, [f64; 3]>,
    pub elements: Vec<MshElement>,
    /// Entities by dimension (4.1 only).
    pub entities: [BTreeMap<i64, Entity>; 4],
}

struct Lines<'a> {
    lines: std::str::Lines<'a>,
    number: usize,
}

impl<'a> Lines<'a> {
    fn fail<T>(&self, message: impl Into<String>) -> Result<T, Error> {
        Err(Error::Parse {
            line: self.number.max(1),
            message: message.into(),
        })
    }
    fn try_next(&mut self) -> Option<&'a str> {
        let line = self.lines.next()?;
        self.number += 1;
        Some(line.trim())
    }
    fn next(&mut self) -> Result<&'a str, Error> {
        match self.try_next() {
            Some(l) => Ok(l),
            None => self.fail("the file ends in the middle of a section"),
        }
    }
    fn expect(&mut self, what: &str) -> Result<(), Error> {
        let line = self.next()?;
        if line == what {
            Ok(())
        } else {
            self.fail(format!("expected {what}"))
        }
    }
    /// The next line as whole numbers.
    fn integers(&mut self) -> Result<Vec<i64>, Error> {
        let line = self.next()?;
        line.split_whitespace()
            .map(|t| {
                t.parse::<i64>()
                    .or_else(|_| self.fail("not a whole number"))
            })
            .collect()
    }
    fn reals(&mut self) -> Result<Vec<f64>, Error> {
        let line = self.next()?;
        line.split_whitespace()
            .map(|t| match t.parse::<f64>() {
                Ok(v) if v.is_finite() => Ok(v),
                _ => self.fail("not a number"),
            })
            .collect()
    }
    fn tag(&self, v: i64) -> Result<u64, Error> {
        u64::try_from(v)
            .ok()
            .filter(|v| *v > 0)
            .map_or_else(|| self.fail("tags start at 1"), Ok)
    }
    fn count(&self, v: Option<&i64>) -> Result<usize, Error> {
        v.and_then(|&v| usize::try_from(v).ok())
            .map_or_else(|| self.fail("a count is missing or negative"), Ok)
    }
}

/// Nodes of an element type, for those whose count is known.
pub(crate) fn node_count(kind: u32) -> Option<usize> {
    Some(match kind {
        1 => 2,
        2 => 3,
        3 => 4,
        4 => 4,
        5 => 8,
        6 => 6,
        7 => 5,
        8 => 3,
        9 => 6,
        10 => 9,
        11 => 10,
        12 => 27,
        13 => 18,
        14 => 14,
        15 => 1,
        16 => 8,
        17 => 20,
        18 => 15,
        19 => 13,
        _ => return None,
    })
}

fn element(
    lines: &Lines<'_>,
    msh: &Msh,
    tag: i64,
    kind: i64,
    entity: i64,
    physical: i64,
    nodes: &[i64],
) -> Result<MshElement, Error> {
    let Ok(kind) = u32::try_from(kind) else {
        return lines.fail("unknown element type");
    };
    if node_count(kind).is_some_and(|n| n != nodes.len()) || nodes.is_empty() {
        return lines.fail(format!(
            "element of type {kind} with {} node(s)",
            nodes.len()
        ));
    }
    let nodes: Vec<u64> = nodes
        .iter()
        .map(|&n| lines.tag(n))
        .collect::<Result<_, _>>()?;
    if let Some(n) = nodes.iter().find(|n| !msh.nodes.contains_key(n)) {
        return lines.fail(format!("node {n} is not defined"));
    }
    Ok(MshElement {
        tag: lines.tag(tag)?,
        kind,
        entity,
        physical,
        nodes,
    })
}

fn add_node(lines: &Lines<'_>, msh: &mut Msh, tag: i64, xyz: &[f64]) -> Result<(), Error> {
    let tag = lines.tag(tag)?;
    let Some(&[x, y, z]) = xyz.get(..3) else {
        return lines.fail("a node needs three coordinates");
    };
    if msh.nodes.insert(tag, [x, y, z]).is_some() {
        return lines.fail(format!("node {tag} is defined twice"));
    }
    Ok(())
}

fn entities(lines: &mut Lines<'_>, msh: &mut Msh) -> Result<(), Error> {
    let head = lines.integers()?;
    let [points, curves, surfaces, volumes] = &mut msh.entities;
    for (dim, map) in [points, curves, surfaces, volumes].into_iter().enumerate() {
        let n = lines.count(head.get(dim))?;
        for _ in 0..n {
            let v = lines.reals()?;
            let box_len = if dim == 0 { 3 } else { 6 };
            let mut rest = v.iter().copied();
            let Some(tag) = rest.next() else {
                return lines.fail("an entity without a tag");
            };
            let bbox: Vec<f64> = rest.by_ref().take(box_len).collect();
            if bbox.len() != box_len {
                return lines.fail("an entity without its box");
            }
            let mut list = |lines: &Lines<'_>| -> Result<Vec<i64>, Error> {
                let Some(n) = rest.next() else {
                    return lines.fail("an entity line is too short");
                };
                let mut out = Vec::new();
                for _ in 0..n.max(0.0) as u64 {
                    match rest.next() {
                        Some(t) => out.push(t as i64),
                        None => return lines.fail("an entity line is too short"),
                    }
                }
                Ok(out)
            };
            let physical = list(lines)?;
            let boundary = if dim == 0 {
                Vec::new()
            } else {
                list(lines)?.into_iter().map(i64::saturating_abs).collect()
            };
            let corner =
                |at: usize| std::array::from_fn(|k| bbox.get(at + k).copied().unwrap_or(0.0));
            let low: [f64; 3] = corner(0);
            let high = if dim == 0 { low } else { corner(3) };
            map.insert(
                tag as i64,
                Entity {
                    bbox: [low, high],
                    physical,
                    boundary,
                },
            );
        }
    }
    lines.expect("$EndEntities")
}

fn nodes41(lines: &mut Lines<'_>, msh: &mut Msh) -> Result<(), Error> {
    let head = lines.integers()?;
    let blocks = lines.count(head.first())?;
    for _ in 0..blocks {
        let block = lines.integers()?;
        let n = lines.count(block.get(3))?;
        let mut tags = Vec::new();
        for _ in 0..n {
            let t = lines.integers()?;
            let Some(&t) = t.first() else {
                return lines.fail("a node tag is missing");
            };
            tags.push(t);
        }
        for tag in tags {
            let xyz = lines.reals()?;
            add_node(lines, msh, tag, &xyz)?;
        }
    }
    lines.expect("$EndNodes")
}

fn elements41(lines: &mut Lines<'_>, msh: &mut Msh) -> Result<(), Error> {
    let head = lines.integers()?;
    let blocks = lines.count(head.first())?;
    for _ in 0..blocks {
        let block = lines.integers()?;
        let &[dim, entity, kind, _] = block.as_slice() else {
            return lines.fail("a block of elements needs four numbers");
        };
        let n = lines.count(block.get(3))?;
        let physical = usize::try_from(dim)
            .ok()
            .and_then(|d| msh.entities.get(d))
            .and_then(|m| m.get(&entity))
            .and_then(|e| e.physical.first())
            .map_or(0, |p| p.saturating_abs());
        for _ in 0..n {
            let v = lines.integers()?;
            let Some((&tag, nodes)) = v.split_first() else {
                return lines.fail("an empty element line");
            };
            let e = element(lines, msh, tag, kind, entity, physical, nodes)?;
            msh.elements.push(e);
        }
    }
    lines.expect("$EndElements")
}

fn nodes22(lines: &mut Lines<'_>, msh: &mut Msh) -> Result<(), Error> {
    let head = lines.integers()?;
    for _ in 0..lines.count(head.first())? {
        let v = lines.reals()?;
        let Some((&tag, xyz)) = v.split_first() else {
            return lines.fail("an empty node line");
        };
        add_node(lines, msh, tag as i64, xyz)?;
    }
    lines.expect("$EndNodes")
}

fn elements22(lines: &mut Lines<'_>, msh: &mut Msh) -> Result<(), Error> {
    let head = lines.integers()?;
    for _ in 0..lines.count(head.first())? {
        let v = lines.integers()?;
        let [tag, kind, ntags, rest @ ..] = v.as_slice() else {
            return lines.fail("an element line is too short");
        };
        let ntags = lines.count(Some(ntags))?;
        let Some((tags, nodes)) = rest.split_at_checked(ntags) else {
            return lines.fail("an element line is shorter than its tags");
        };
        let physical = tags.first().copied().unwrap_or(0);
        let entity = tags.get(1).copied().unwrap_or(0);
        let e = element(lines, msh, *tag, *kind, entity, physical, nodes)?;
        msh.elements.push(e);
    }
    lines.expect("$EndElements")
}

/// Reads an ASCII MSH file of version 4.1 or 2.2.
pub fn read_msh(text: &str) -> Result<Msh, Error> {
    let mut lines = Lines {
        lines: text.lines(),
        number: 0,
    };
    let mut msh = Msh::default();
    let first = lines.try_next().unwrap_or("");
    if first != "$MeshFormat" {
        return lines.fail("not an MSH file: it does not start with $MeshFormat");
    }
    let format = lines.next()?;
    let mut t = format.split_whitespace();
    let (version, file_type) = (t.next().unwrap_or(""), t.next().unwrap_or(""));
    let v4 = match version {
        "4.1" => true,
        "2.2" => false,
        _ => {
            return lines.fail(format!(
                "MSH version {version} is not read (4.1 and 2.2 are)"
            ))
        }
    };
    if file_type != "0" {
        return lines.fail("binary MSH files are not read");
    }
    msh.version = version.to_string();
    lines.expect("$EndMeshFormat")?;
    let (mut seen_nodes, mut seen_elements) = (false, false);
    while let Some(line) = lines.try_next() {
        match line {
            "" => {}
            "$Entities" if v4 => entities(&mut lines, &mut msh)?,
            "$Nodes" if v4 => {
                nodes41(&mut lines, &mut msh)?;
                seen_nodes = true;
            }
            "$Nodes" => {
                nodes22(&mut lines, &mut msh)?;
                seen_nodes = true;
            }
            "$Elements" if v4 => {
                elements41(&mut lines, &mut msh)?;
                seen_elements = true;
            }
            "$Elements" => {
                elements22(&mut lines, &mut msh)?;
                seen_elements = true;
            }
            s if s.starts_with('$') && !s.starts_with("$End") => {
                let end = format!("$End{}", &s[1..]);
                while lines.next()? != end {}
            }
            _ => return lines.fail("expected the start of a section"),
        }
    }
    if !seen_nodes || !seen_elements {
        return lines.fail("the file has no nodes or no elements section");
    }
    Ok(msh)
}
