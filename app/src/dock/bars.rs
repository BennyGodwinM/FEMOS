//! Where toolbars go: docked in rows along any edge, or floating. Pure
//! functions over the stored places, plus where the bars were last drawn.

use crate::toolbars::{Edge, Place, MOST_ROWS};
use eframe::egui::{Pos2, Rect};

/// One docked toolbar as drawn.
#[derive(Clone, PartialEq, Debug)]
pub struct BarHit {
    pub id: String,
    pub rect: Rect,
    pub edge: Edge,
    pub row: u8,
}

#[derive(Default)]
pub struct Runtime {
    pub hits: Vec<BarHit>,
    /// Where toolbars may dock: below the menu, above the status bar.
    pub window: Option<Rect>,
}

/// Where a dragged toolbar would land.
#[derive(Clone, PartialEq, Debug)]
pub enum Dest {
    /// Docked, before the named bar of that row, or at its end.
    Dock {
        edge: Edge,
        row: u8,
        before: Option<String>,
    },
    Float([f32; 2]),
}

/// How close to an edge, or the rows along it, docks a bar there.
pub const SNAP: f32 = 30.0;

fn upright(edge: Edge) -> bool {
    matches!(edge, Edge::Left | Edge::Right)
}

/// What a drop of `id` at `at` does.
pub fn destination(at: Pos2, window: Rect, hits: &[BarHit], id: &str) -> Dest {
    let others = || hits.iter().filter(|h| h.id != id);
    // On or beside the bars of a row: into that row.
    let in_row = others().find(|h| {
        if upright(h.edge) {
            at.x >= h.rect.left() - 2.0
                && at.x <= h.rect.right() + 2.0
                && window.y_range().contains(at.y)
        } else {
            at.y >= h.rect.top() - 1.0
                && at.y <= h.rect.bottom() + 1.0
                && window.x_range().contains(at.x)
        }
    });
    if let Some(h) = in_row {
        let (edge, row) = (h.edge, h.row);
        let along = |r: Rect| {
            if upright(edge) {
                r.center().y
            } else {
                r.center().x
            }
        };
        let pointer = if upright(edge) { at.y } else { at.x };
        let before = others()
            .filter(|h| h.edge == edge && h.row == row && along(h.rect) > pointer)
            .min_by(|a, b| along(a.rect).total_cmp(&along(b.rect)))
            .map(|h| h.id.clone());
        return Dest::Dock { edge, row, before };
    }
    if window.expand(SNAP).contains(at) {
        // Near an edge, past the rows already there: a new row inside them.
        let inner = |edge: Edge| -> (f32, u8) {
            let mut reach = 0.0_f32;
            let mut next = 0;
            for h in others().filter(|h| h.edge == edge) {
                reach = reach.max(match edge {
                    Edge::Left => h.rect.right() - window.left(),
                    Edge::Right => window.right() - h.rect.left(),
                    Edge::Top => h.rect.bottom() - window.top(),
                    _ => window.bottom() - h.rect.top(),
                });
                next = next.max(h.row + 1);
            }
            (reach, next.min(MOST_ROWS - 1))
        };
        let distance = |edge: Edge| match edge {
            Edge::Left => at.x - window.left(),
            Edge::Right => window.right() - at.x,
            Edge::Top => at.y - window.top(),
            _ => window.bottom() - at.y,
        };
        let nearest = [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom]
            .into_iter()
            .map(|e| (distance(e) - inner(e).0, e))
            .filter(|(d, _)| *d <= SNAP)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, edge)) = nearest {
            return Dest::Dock {
                edge,
                row: inner(edge).1,
                before: None,
            };
        }
    }
    Dest::Float([
        (at.x - window.left() - 20.0).max(0.0),
        (at.y - window.top() - 8.0).max(0.0),
    ])
}

/// Moves a bar. The list order is the order along the rows.
pub fn move_bar(places: &mut Vec<Place>, id: &str, dest: &Dest) {
    let Some(i) = places.iter().position(|p| p.id == id) else {
        return;
    };
    let mut bar = places.remove(i);
    match dest {
        Dest::Float(pos) => {
            bar.edge = Edge::Float;
            bar.pos = *pos;
            places.push(bar);
        }
        Dest::Dock { edge, row, before } => {
            bar.edge = *edge;
            bar.row = (*row).min(MOST_ROWS - 1);
            let at = before
                .as_ref()
                .and_then(|b| places.iter().position(|p| &p.id == b));
            match at {
                Some(at) => places.insert(at, bar),
                None => places.push(bar),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    fn hit(id: &str, x: f32, y: f32, edge: Edge, row: u8) -> BarHit {
        BarHit {
            id: id.into(),
            rect: Rect::from_min_size(pos2(x, y), vec2(200.0, 26.0)),
            edge,
            row,
        }
    }

    fn places() -> Vec<Place> {
        ["a", "b", "c"]
            .map(|id| Place {
                id: id.into(),
                visible: true,
                ..Place::default()
            })
            .to_vec()
    }

    fn order(p: &[Place]) -> Vec<(&str, Edge, u8)> {
        p.iter().map(|p| (p.id.as_str(), p.edge, p.row)).collect()
    }

    #[test]
    fn bars_reorder_change_row_dock_to_the_sides_and_float() {
        let window = Rect::from_min_size(pos2(0.0, 25.0), vec2(1400.0, 800.0));
        let hits = [
            hit("a", 0.0, 27.0, Edge::Top, 0),
            hit("b", 204.0, 27.0, Edge::Top, 0),
            hit("c", 0.0, 55.0, Edge::Top, 1),
        ];
        // Before the first bar of the same row.
        let d = destination(pos2(20.0, 40.0), window, &hits, "b");
        let mut p = places();
        move_bar(&mut p, "b", &d);
        assert_eq!(order(&p)[0], ("b", Edge::Top, 0));
        // At the end of the second row.
        let d = destination(pos2(900.0, 68.0), window, &hits, "a");
        assert_eq!(
            d,
            Dest::Dock {
                edge: Edge::Top,
                row: 1,
                before: None
            }
        );
        // Below the last row: a third one.
        let d = destination(pos2(600.0, 95.0), window, &hits, "a");
        assert!(
            matches!(
                d,
                Dest::Dock {
                    edge: Edge::Top,
                    row: 2,
                    ..
                }
            ),
            "{d:?}"
        );
        for (at, edge) in [
            (pos2(6.0, 400.0), Edge::Left),
            (pos2(1395.0, 400.0), Edge::Right),
            (pos2(700.0, 815.0), Edge::Bottom),
        ] {
            let d = destination(at, window, &hits, "a");
            let mut p = places();
            move_bar(&mut p, "a", &d);
            assert!(
                p.iter()
                    .any(|x| x.id == "a" && x.edge == edge && x.row == 0),
                "{d:?}"
            );
            assert_eq!(p.len(), 3);
        }
        // The middle of the window, or right outside it: floating.
        for at in [pos2(700.0, 400.0), pos2(3000.0, 400.0)] {
            let d = destination(at, window, &hits, "c");
            assert!(matches!(d, Dest::Float(_)), "{at:?} {d:?}");
        }
        let mut p = places();
        move_bar(&mut p, "nothing", &Dest::Float([0.0, 0.0]));
        assert_eq!(p, places());
    }
}
