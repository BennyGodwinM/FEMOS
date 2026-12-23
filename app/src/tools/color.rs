//! Colour by property, material, element type, group or id, per-entity colours
//! from Modify > Color, and the legend that goes with them.

use crate::gfx::config::{ColorBy, ViewConfig};
use sf_model::{Id, Model};
use std::collections::BTreeMap;

/// Entries a legend lists before it says how many more there are.
pub const LEGEND_ROWS: usize = 12;

/// A colour from the palette, which repeats.
pub fn from_palette(palette: &[[u8; 3]], n: usize) -> [u8; 3] {
    palette
        .get(n % palette.len().max(1))
        .copied()
        .unwrap_or([128, 128, 128])
}

/// What an element is coloured by.
fn key(model: &Model, by: ColorBy, groups: &BTreeMap<Id, Id>, element: Id) -> Option<u32> {
    let e = model.elements.get(&element)?;
    Some(match by {
        ColorBy::Property => e.pid,
        ColorBy::Material => model
            .properties
            .get(&e.pid)
            .and_then(|p| p.data.material_ids().first().copied())
            .unwrap_or(0),
        ColorBy::Type => e.kind as u32,
        ColorBy::Group => groups.get(&element).copied().unwrap_or(0),
        ColorBy::Id => element,
        ColorBy::Single => return None,
    })
}

/// The first group each element is in.
fn membership(model: &Model, by: ColorBy) -> BTreeMap<Id, Id> {
    let mut out = BTreeMap::new();
    if by == ColorBy::Group {
        for (&g, group) in &model.groups {
            for &e in &group.elements {
                out.entry(e).or_insert(g);
            }
        }
    }
    out
}

/// The colour of every element that does not take the view's one colour.
/// Colours set with Modify > Color win over the colour-by rule.
pub fn element_colors(model: &Model, view: &ViewConfig) -> BTreeMap<Id, [u8; 3]> {
    let by = view.color_by;
    let custom = &model.colors;
    if matches!(by, ColorBy::Single | ColorBy::Type) && custom.is_empty() {
        return BTreeMap::new();
    }
    let groups = membership(model, by);
    model
        .elements
        .iter()
        .filter_map(|(&id, e)| {
            let own = custom
                .elements
                .get(&id)
                .or_else(|| custom.properties.get(&e.pid));
            let color = match own {
                Some(c) => *c,
                None => {
                    if by == ColorBy::Type {
                        return None;
                    }
                    let k = key(model, by, &groups, id)?;
                    // Grey for "none of them".
                    if k == 0 {
                        [128, 128, 128]
                    } else {
                        from_palette(&view.palette, k as usize)
                    }
                }
            };
            Some((id, color))
        })
        .collect()
}

/// A legend row: a colour and what it stands for.
pub type Row = ([u8; 3], String);

/// The legend: a title and rows. Empty when there is nothing
/// to tell apart (one colour, or colours by id).
pub fn legend(model: &Model, view: &ViewConfig) -> Option<(String, Vec<Row>)> {
    let by = view.color_by;
    if matches!(by, ColorBy::Single | ColorBy::Type | ColorBy::Id) {
        return None;
    }
    let groups = membership(model, by);
    let mut found: BTreeMap<u32, [u8; 3]> = BTreeMap::new();
    for (&id, e) in &model.elements {
        let Some(k) = key(model, by, &groups, id) else {
            continue;
        };
        found.entry(k).or_insert_with(|| {
            let own = model.colors.properties.get(&e.pid);
            match own {
                Some(c) if by == ColorBy::Property => *c,
                _ if k == 0 => [128, 128, 128],
                _ => from_palette(&view.palette, k as usize),
            }
        });
    }
    if found.is_empty() {
        return None;
    }
    let title = |t: Option<&String>| t.map(String::as_str).unwrap_or("").to_string();
    let total = found.len();
    let mut rows: Vec<Row> = found
        .into_iter()
        .take(LEGEND_ROWS)
        .map(|(k, color)| {
            let text = match by {
                _ if k == 0 => "None".to_string(),
                ColorBy::Property => {
                    format!("{k}..{}", title(model.properties.get(&k).map(|p| &p.title)))
                }
                ColorBy::Material => {
                    format!("{k}..{}", title(model.materials.get(&k).map(|m| &m.title)))
                }
                ColorBy::Group => format!("{k}..{}", title(model.groups.get(&k).map(|g| &g.title))),
                _ => k.to_string(),
            };
            (color, text)
        })
        .collect();
    if total > LEGEND_ROWS {
        rows.push(([128, 128, 128], format!("and {} more", total - LEGEND_ROWS)));
    }
    let name = match by {
        ColorBy::Property => "Property",
        ColorBy::Material => "Material",
        _ => "Group",
    };
    Some((name.into(), rows))
}
