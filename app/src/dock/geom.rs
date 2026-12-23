//! Where everything goes: rectangles of groups and splitters, splitter
//! limits, drop guides and floating windows. Pure functions of the tree.

use super::model::{Axis, Group, Item, Node, Size, Target, Zone};
use eframe::egui::{pos2, vec2, Pos2, Rect, Vec2};

/// Limits the layout is computed with.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Metrics {
    /// Width of a splitter.
    pub gap: f32,
    /// Smallest docked group.
    pub group_min: Vec2,
    /// Smallest graphics area.
    pub center_min: Vec2,
}

/// One splitter, and what dragging it may do.
#[derive(Clone, PartialEq, Debug)]
pub struct Splitter {
    /// Halves taken from the root; true is the second.
    pub path: Vec<bool>,
    pub rect: Rect,
    pub axis: Axis,
    pub size: Size,
    /// The split's own rectangle.
    pub area: Rect,
    /// Smallest and largest first half.
    pub limits: [f32; 2],
}

#[derive(Debug)]
pub struct Placed<T> {
    /// Groups, each named by its front shown item.
    pub groups: Vec<(T, Rect)>,
    pub center: Option<Rect>,
    pub splitters: Vec<Splitter>,
}

impl<T> Default for Placed<T> {
    fn default() -> Self {
        Placed {
            groups: Vec::new(),
            center: None,
            splitters: Vec::new(),
        }
    }
}

fn min_size<T: Item>(
    node: &Node<T>,
    m: &Metrics,
    shown: &dyn Fn(&Group<T>) -> Option<T>,
) -> Option<Vec2> {
    match node {
        Node::Group(g) => shown(g).map(|_| m.group_min),
        Node::Center => Some(m.center_min),
        Node::Split {
            axis,
            first,
            second,
            ..
        } => match (min_size(first, m, shown), min_size(second, m, shown)) {
            (Some(a), Some(b)) => Some(match axis {
                Axis::Row => vec2(a.x + m.gap + b.x, a.y.max(b.y)),
                Axis::Column => vec2(a.x.max(b.x), a.y + m.gap + b.y),
            }),
            (a, b) => a.or(b),
        },
    }
}

/// Keeps a splitter where both halves have room. With too little room for
/// both, they share it in proportion to their minimums.
pub fn clamp_split(first: f32, total: f32, min_first: f32, min_second: f32) -> f32 {
    let total = total.max(0.0);
    let first = if first.is_finite() { first } else { min_first };
    if min_first + min_second >= total {
        let both = (min_first + min_second).max(1.0);
        return total * min_first / both;
    }
    first.clamp(min_first, total - min_second)
}

/// Lays the tree into `area`. A group for which `shown` gives nothing takes no
/// room.
pub fn compute<T: Item>(
    node: &Node<T>,
    area: Rect,
    m: &Metrics,
    shown: &dyn Fn(&Group<T>) -> Option<T>,
) -> Placed<T> {
    let mut out = Placed::default();
    place(node, area, m, shown, &mut Vec::new(), &mut out);
    out
}

fn place<T: Item>(
    node: &Node<T>,
    area: Rect,
    m: &Metrics,
    shown: &dyn Fn(&Group<T>) -> Option<T>,
    path: &mut Vec<bool>,
    out: &mut Placed<T>,
) {
    match node {
        Node::Group(g) => {
            if let Some(front) = shown(g) {
                out.groups.push((front, area));
            }
        }
        Node::Center => out.center = Some(area),
        Node::Split {
            axis,
            size,
            first,
            second,
        } => {
            let (a, b) = (min_size(first, m, shown), min_size(second, m, shown));
            let (a, b) = match (a, b) {
                (Some(a), Some(b)) => (a, b),
                (Some(_), None) => return half(first, area, false, m, shown, path, out),
                (None, Some(_)) => return half(second, area, true, m, shown, path, out),
                (None, None) => return,
            };
            let along = |v: Vec2| match axis {
                Axis::Row => v.x,
                Axis::Column => v.y,
            };
            let total = (along(area.size()) - m.gap).max(0.0);
            let want = match *size {
                Size::First(px) => px,
                Size::Second(px) => total - px,
                Size::Ratio(f) => total * f,
            };
            // A half in points never squeezes the other below its minimum.
            let (min_a, min_b) = (along(a), along(b));
            let at = clamp_split(want, total, min_a, min_b);
            let (first_rect, bar, second_rect) = match axis {
                Axis::Row => {
                    let x = area.left() + at;
                    (
                        area.with_max_x(x),
                        Rect::from_min_max(pos2(x, area.top()), pos2(x + m.gap, area.bottom())),
                        area.with_min_x((x + m.gap).min(area.right())),
                    )
                }
                Axis::Column => {
                    let y = area.top() + at;
                    (
                        area.with_max_y(y),
                        Rect::from_min_max(pos2(area.left(), y), pos2(area.right(), y + m.gap)),
                        area.with_min_y((y + m.gap).min(area.bottom())),
                    )
                }
            };
            out.splitters.push(Splitter {
                path: path.clone(),
                rect: bar,
                axis: *axis,
                size: *size,
                area,
                limits: [min_a.min(at), (total - min_b).max(at)],
            });
            half(first, first_rect, false, m, shown, path, out);
            half(second, second_rect, true, m, shown, path, out);
        }
    }
}

/// Places one half of a split, keeping the path to it.
fn half<T: Item>(
    node: &Node<T>,
    area: Rect,
    second: bool,
    m: &Metrics,
    shown: &dyn Fn(&Group<T>) -> Option<T>,
    path: &mut Vec<bool>,
    out: &mut Placed<T>,
) {
    path.push(second);
    place(node, area, m, shown, path, out);
    path.pop();
}

/// The new size of a splitter dragged to `pointer`.
pub fn dragged_size(s: &Splitter, pointer: Pos2) -> Size {
    let (at, total) = match s.axis {
        Axis::Row => (
            pointer.x - s.area.left() - s.rect.width() / 2.0,
            s.area.width() - s.rect.width(),
        ),
        Axis::Column => (
            pointer.y - s.area.top() - s.rect.height() / 2.0,
            s.area.height() - s.rect.height(),
        ),
    };
    let [lo, hi] = s.limits;
    let at = if at.is_finite() {
        at.max(lo).min(hi.max(lo))
    } else {
        lo
    };
    match s.size {
        Size::First(_) => Size::First(at),
        Size::Second(_) => Size::Second((total - at).max(0.0)),
        Size::Ratio(_) => Size::Ratio((at / total.max(1.0)).clamp(0.0, 1.0)),
    }
}

/// Side of the guide squares and the space between them.
const GUIDE: f32 = 34.0;
const GUIDE_STEP: f32 = 38.0;

/// One drop guide: the square to point at, what it does, and the area the
/// dropped item would cover.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Guide<T> {
    pub square: Rect,
    pub target: Target<T>,
    pub preview: Rect,
    pub zone: Zone,
}

fn part_of(of: Rect, zone: Zone, part: f32) -> Rect {
    let w = of.width() * part;
    let h = of.height() * part;
    match zone {
        Zone::Left => of.with_max_x(of.left() + w),
        Zone::Right => of.with_min_x(of.right() - w),
        Zone::Top => of.with_max_y(of.top() + h),
        Zone::Bottom => of.with_min_y(of.bottom() - h),
        Zone::Tab => of,
    }
}

const SIDES: [Zone; 4] = [Zone::Left, Zone::Right, Zone::Top, Zone::Bottom];

/// The four guides along the edges of the whole area.
pub fn edge_guides<T: Item>(area: Rect, sizes: [f32; 2]) -> impl Iterator<Item = Guide<T>> {
    SIDES.into_iter().map(move |zone| {
        let c = area.center();
        let inset = GUIDE / 2.0 + 6.0;
        let at = match zone {
            Zone::Left => pos2(area.left() + inset, c.y),
            Zone::Right => pos2(area.right() - inset, c.y),
            Zone::Top => pos2(c.x, area.top() + inset),
            _ => pos2(c.x, area.bottom() - inset),
        };
        let (part, of) = match zone {
            Zone::Left | Zone::Right => (sizes[0], area.width()),
            _ => (sizes[1], area.height()),
        };
        Guide {
            square: Rect::from_center_size(at, Vec2::splat(GUIDE)),
            target: Target::Edge(zone),
            preview: part_of(area, zone, (part / of.max(1.0)).min(0.6)),
            zone,
        }
    })
}

/// The cross of guides over the group or area under the pointer. `anchor`
/// names a group; `None` is the graphics area, which takes no tabs.
pub fn cross_guides<T: Item>(over: Rect, anchor: Option<T>) -> impl Iterator<Item = Guide<T>> {
    let c = over.center();
    [Zone::Left, Zone::Right, Zone::Top, Zone::Bottom, Zone::Tab]
        .into_iter()
        .filter_map(move |zone| {
            let off = match zone {
                Zone::Left => vec2(-GUIDE_STEP, 0.0),
                Zone::Right => vec2(GUIDE_STEP, 0.0),
                Zone::Top => vec2(0.0, -GUIDE_STEP),
                Zone::Bottom => vec2(0.0, GUIDE_STEP),
                Zone::Tab => Vec2::ZERO,
            };
            let target = match anchor {
                Some(anchor) => Target::Group { anchor, zone },
                None if zone == Zone::Tab => return None,
                None => Target::Center(zone),
            };
            Some(Guide {
                square: Rect::from_center_size(c + off, Vec2::splat(GUIDE)),
                target,
                preview: part_of(over, zone, 0.5),
                zone,
            })
        })
}

/// A rectangle for a floating window inside `area`, its caption always
/// reachable. A window larger than the area is shrunk to it.
pub fn keep_inside(pos: [f32; 2], size: [f32; 2], area: Rect, min: Vec2) -> Rect {
    let fix = |v: f32, d: f32| if v.is_finite() { v } else { d };
    let w = fix(size[0], min.x).max(min.x).min(area.width().max(min.x));
    let h = fix(size[1], min.y).max(min.y).min(area.height().max(min.y));
    let x = (area.left() + fix(pos[0], 0.0))
        .min(area.right() - w)
        .max(area.left());
    let y = (area.top() + fix(pos[1], 0.0))
        .min(area.bottom() - h)
        .max(area.top());
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

/// The offset of a native window from the main one, brought back when it is
/// further away than a monitor (a screen that is no longer there).
pub fn keep_near(offset: [f32; 2], monitor: Option<Vec2>) -> [f32; 2] {
    let m = monitor.unwrap_or(vec2(1920.0, 1080.0));
    let ok = |v: f32, m: f32| v.is_finite() && v.abs() < m.max(200.0);
    if ok(offset[0], m.x) && ok(offset[1], m.y) {
        offset
    } else {
        [80.0, 80.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: Metrics = Metrics {
        gap: 4.0,
        group_min: Vec2::new(150.0, 80.0),
        center_min: Vec2::new(240.0, 160.0),
    };

    fn tree() -> Node<u32> {
        Node::split(
            Axis::Row,
            Size::First(300.0),
            Node::group(vec![1]),
            Node::split(
                Axis::Column,
                Size::Second(180.0),
                Node::Center,
                Node::group(vec![2]),
            ),
        )
    }

    fn area(w: f32, h: f32) -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(w, h))
    }

    #[test]
    fn sizes_are_kept_and_clamped() {
        let shown = |g: &Group<u32>| g.front();
        let p = compute(&tree(), area(1400.0, 800.0), &M, &shown);
        assert_eq!(p.groups[0].1.width(), 300.0);
        assert_eq!(p.groups[1].1.height(), 180.0);
        assert_eq!(p.center.map(|c| c.width()), Some(1096.0));
        // A small window keeps the graphics area usable.
        let p = compute(&tree(), area(500.0, 300.0), &M, &shown);
        assert!(p
            .center
            .is_some_and(|c| c.width() >= 240.0 && c.height() >= 119.0));
        // Too small for anything: shares, never negative.
        let p = compute(&tree(), area(100.0, 50.0), &M, &shown);
        for r in p.groups.iter().map(|g| g.1).chain(p.center) {
            assert!(r.width() >= 0.0 && r.height() >= 0.0, "{r:?}");
        }
        assert_eq!(clamp_split(f32::NAN, 500.0, 100.0, 100.0), 100.0);
        assert_eq!(clamp_split(900.0, 500.0, 100.0, 100.0), 400.0);
        assert_eq!(clamp_split(-9.0, 500.0, 100.0, 100.0), 100.0);
    }

    #[test]
    fn hidden_groups_take_no_room() {
        let p = compute(&tree(), area(1000.0, 600.0), &M, &|_| None);
        assert_eq!(p.center, Some(area(1000.0, 600.0)));
        assert!(p.splitters.is_empty() && p.groups.is_empty());
    }

    #[test]
    fn splitters_drag_within_limits() {
        let shown = |g: &Group<u32>| g.front();
        let p = compute(&tree(), area(1400.0, 800.0), &M, &shown);
        let left = &p.splitters[0];
        assert_eq!(dragged_size(left, pos2(502.0, 10.0)), Size::First(500.0));
        assert_eq!(dragged_size(left, pos2(-50.0, 10.0)), Size::First(150.0));
        assert_eq!(dragged_size(left, pos2(5000.0, 0.0)), Size::First(1156.0));
        let bottom = &p.splitters[1];
        assert_eq!(bottom.path, [true]);
        assert_eq!(
            dragged_size(bottom, pos2(600.0, 502.0)),
            Size::Second(296.0)
        );
    }

    #[test]
    fn floating_windows_come_back_on_screen() {
        let screen = Rect::from_min_size(pos2(0.0, 90.0), vec2(1000.0, 600.0));
        let min = vec2(150.0, 100.0);
        for pos in [[5000.0, 5000.0], [-800.0, -20.0], [f32::NAN, 10.0]] {
            let r = keep_inside(pos, [300.0, 200.0], screen, min);
            assert!(screen.contains_rect(r), "{pos:?} {r:?}");
        }
        let r = keep_inside([0.0, 0.0], [4000.0, 4000.0], screen, min);
        assert_eq!(r, screen);
        assert_eq!(
            keep_near([9000.0, 0.0], Some(vec2(2560.0, 1440.0))),
            [80.0, 80.0]
        );
        assert_eq!(keep_near([-900.0, 20.0], None), [-900.0, 20.0]);
    }
}
