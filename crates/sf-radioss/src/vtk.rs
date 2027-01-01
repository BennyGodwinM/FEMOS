//! Legacy ASCII VTK files, as the solver's `anim_to_vtk` writes them: an
//! unstructured grid with the time in a field and data on points and cells.
//! Only what the result reader needs is kept; the cells are skipped.

/// A data array: `components` values for each point or cell.
#[derive(Clone, PartialEq, Debug)]
pub struct Array {
    pub name: String,
    pub components: usize,
    pub values: Vec<f64>,
}

/// The content of one file.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Grid {
    /// The `TIME` field of the file.
    pub time: Option<f64>,
    pub points: usize,
    pub cells: usize,
    pub point_data: Vec<Array>,
    pub cell_data: Vec<Array>,
}

impl Grid {
    /// The array of that name among `arrays`, whatever the case.
    pub fn find<'a>(arrays: &'a [Array], name: &str) -> Option<&'a Array> {
        arrays.iter().find(|a| a.name.eq_ignore_ascii_case(name))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Section {
    Top,
    Points,
    Cells,
}

struct Tokens<'a> {
    inner: std::iter::Peekable<std::str::SplitAsciiWhitespace<'a>>,
}

impl<'a> Tokens<'a> {
    fn word(&mut self, what: &str) -> Result<&'a str, String> {
        self.inner
            .next()
            .ok_or_else(|| format!("the file ends where {what} is expected"))
    }

    fn count(&mut self, what: &str) -> Result<usize, String> {
        let w = self.word(what)?;
        w.parse()
            .map_err(|_| format!("\"{w}\" is not a count ({what})"))
    }

    fn numbers(&mut self, n: usize, what: &str) -> Result<Vec<f64>, String> {
        let mut out = Vec::new();
        for _ in 0..n {
            let w = self.word(what)?;
            let v: f64 = w
                .parse()
                .map_err(|_| format!("\"{w}\" is not a number ({what})"))?;
            out.push(v);
        }
        Ok(out)
    }

    fn skip(&mut self, n: usize, what: &str) -> Result<(), String> {
        for _ in 0..n {
            self.word(what)?;
        }
        Ok(())
    }
}

fn product(a: usize, b: usize) -> Result<usize, String> {
    a.checked_mul(b)
        .ok_or_else(|| "a count of the file is too large".to_string())
}

/// Reads a legacy ASCII VTK file.
pub fn parse(text: &str) -> Result<Grid, String> {
    // The first two lines are the version and a free title.
    let mut lines = text.splitn(3, '\n');
    let version = lines.next().unwrap_or_default();
    if !version.starts_with("# vtk DataFile") {
        return Err("not a VTK file: the first line is not \"# vtk DataFile ...\"".into());
    }
    lines.next();
    let mut t = Tokens {
        inner: lines
            .next()
            .unwrap_or_default()
            .split_ascii_whitespace()
            .peekable(),
    };
    let format = t.word("ASCII")?;
    if !format.eq_ignore_ascii_case("ASCII") {
        return Err(format!("the VTK file is {format}, not ASCII"));
    }
    let mut grid = Grid::default();
    let mut section = Section::Top;
    while let Some(keyword) = t.inner.next() {
        let tuples = match section {
            Section::Points => grid.points,
            Section::Cells => grid.cells,
            Section::Top => 0,
        };
        let keep = |grid: &mut Grid, array: Array| match section {
            Section::Points => grid.point_data.push(array),
            Section::Cells => grid.cell_data.push(array),
            Section::Top => {}
        };
        match keyword.to_ascii_uppercase().as_str() {
            "DATASET" => {
                let kind = t.word("the kind of data set")?;
                if !kind.eq_ignore_ascii_case("UNSTRUCTURED_GRID") {
                    return Err(format!(
                        "the VTK data set is {kind}, not an unstructured grid"
                    ));
                }
            }
            "FIELD" => {
                t.word("the name of a field")?;
                for _ in 0..t.count("the arrays of a field")? {
                    let name = t.word("the name of an array")?.to_string();
                    let components = t.count("components")?;
                    let n = t.count("tuples")?;
                    t.word("the type of an array")?;
                    let values = t.numbers(product(components, n)?, &name)?;
                    if section == Section::Top {
                        if name.eq_ignore_ascii_case("TIME") {
                            grid.time = values.first().copied();
                        }
                    } else if n == tuples {
                        keep(
                            &mut grid,
                            Array {
                                name,
                                components,
                                values,
                            },
                        );
                    }
                }
            }
            "POINTS" => {
                grid.points = t.count("the number of points")?;
                t.word("the type of the points")?;
                t.skip(product(grid.points, 3)?, "the points")?;
            }
            "CELLS" => {
                grid.cells = t.count("the number of cells")?;
                let size = t.count("the size of the cells")?;
                t.skip(size, "the cells")?;
            }
            "CELL_TYPES" => {
                let n = t.count("the number of cell types")?;
                t.skip(n, "the cell types")?;
            }
            "POINT_DATA" => {
                if t.count("the number of points")? != grid.points {
                    return Err("POINT_DATA does not have the number of points".into());
                }
                section = Section::Points;
            }
            "CELL_DATA" => {
                if t.count("the number of cells")? != grid.cells {
                    return Err("CELL_DATA does not have the number of cells".into());
                }
                section = Section::Cells;
            }
            "SCALARS" => {
                let name = t.word("the name of an array")?.to_string();
                t.word("the type of an array")?;
                let components = match t.inner.peek().and_then(|w| w.parse::<usize>().ok()) {
                    Some(c) => {
                        t.inner.next();
                        c
                    }
                    None => 1,
                };
                if t.inner
                    .peek()
                    .is_some_and(|w| w.eq_ignore_ascii_case("LOOKUP_TABLE"))
                {
                    t.inner.next();
                    t.word("the name of a lookup table")?;
                }
                let values = t.numbers(product(tuples, components)?, &name)?;
                keep(
                    &mut grid,
                    Array {
                        name,
                        components,
                        values,
                    },
                );
            }
            word @ ("VECTORS" | "NORMALS" | "TENSORS") => {
                let components = if word == "TENSORS" { 9 } else { 3 };
                let name = t.word("the name of an array")?.to_string();
                t.word("the type of an array")?;
                let values = t.numbers(product(tuples, components)?, &name)?;
                keep(
                    &mut grid,
                    Array {
                        name,
                        components,
                        values,
                    },
                );
            }
            other => return Err(format!("unexpected \"{other}\" in the VTK file")),
        }
    }
    Ok(grid)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "# vtk DataFile Version 3.0\nvtk output\nASCII\nDATASET UNSTRUCTURED_GRID\n\
        FIELD FieldData 2\nTIME 1 1 double\n4.5e-05\nCYCLE 1 1 int\n7\nPOINTS 2 float\n0 0 0\n1 0 0\n\
        CELLS 1 3\n2 0 1\nCELL_TYPES 1\n3\nPOINT_DATA 2\nSCALARS NODE_ID int 1\nLOOKUP_TABLE default\n\
        11\n12\nVECTORS Displacement float\n0 0 0\n0.5 0 -1e-3\nCELL_DATA 1\nSCALARS ELEMENT_ID int 1\n\
        LOOKUP_TABLE default\n9\nTENSORS Stress float\n1 2 3\n2 4 5\n3 5 6\n";

    #[test]
    fn reads_what_the_converter_writes() {
        let g = parse(FILE).unwrap();
        assert_eq!(g.time, Some(4.5e-5));
        assert_eq!((g.points, g.cells), (2, 1));
        assert_eq!(
            Grid::find(&g.point_data, "node_id").unwrap().values,
            [11.0, 12.0]
        );
        let d = Grid::find(&g.point_data, "Displacement").unwrap();
        assert_eq!((d.components, d.values[3], d.values[5]), (3, 0.5, -1e-3));
        assert_eq!(Grid::find(&g.cell_data, "Stress").unwrap().components, 9);
    }

    #[test]
    fn broken_files_are_errors_not_panics() {
        assert!(parse("").is_err());
        assert!(parse("# vtk DataFile Version 3.0\nx\nBINARY\n").is_err());
        for cut in 0..FILE.len() {
            // Every truncation either reads or says why not.
            let _ = parse(&FILE[..cut]);
        }
        assert!(parse(&FILE.replace("POINTS 2", "POINTS 99999999999999999999")).is_err());
        assert!(parse(&FILE.replace("0.5", "abc")).is_err());
        assert!(parse(&FILE.replace("CELL_TYPES", "WHAT")).is_err());
    }
}
