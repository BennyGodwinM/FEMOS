//! The arrangement as data: a tree of tab groups and splits, plus floating
//! groups. Every change is a pure function on [`Dock`], so it can be tested
//! without a window. The same tree holds the panes and the graphics views.
//!
//! The invariant every operation keeps: an item is in exactly one group.

use serde::{Deserialize, Serialize};
use std::fmt::Debug;

/// What can be docked: a pane, or a view number.
pub trait Item: Copy + Eq + Ord + Debug {}
impl<T: Copy + Eq + Ord + Debug> Item for T {}

/// Deepest tree accepted from a file.
pub const DEEPEST: usize = 24;

fn yes() -> bool {
    true
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Group<T> {
    pub tabs: Vec<T>,
    /// The tab in front.
    pub active: usize,
    /// Unpinned, the group hides to a tab on the window edge.
    #[serde(default = "yes")]
    pub pinned: bool,
}

impl<T: Item> Group<T> {
    pub fn new(tabs: Vec<T>) -> Self {
        Group {
            tabs,
            active: 0,
            pinned: true,
        }
    }

    pub fn front(&self) -> Option<T> {
        self.tabs
            .get(self.active)
            .or_else(|| self.tabs.first())
            .copied()
    }

    pub fn has(&self, item: T) -> bool {
        self.tabs.contains(&item)
    }

    pub fn activate(&mut self, item: T) {
        if let Some(i) = self.tabs.iter().position(|t| *t == item) {
            self.active = i;
        }
    }

    fn retain(&mut self, keep: impl Fn(T) -> bool) {
        let front = self.front().filter(|f| keep(*f));
        let before = self
            .tabs
            .iter()
            .take(self.active)
            .filter(|t| keep(**t))
            .count();
        self.tabs.retain(|t| keep(*t));
        self.active = front
            .and_then(|f| self.tabs.iter().position(|t| *t == f))
            .unwrap_or_else(|| before.min(self.tabs.len().saturating_sub(1)));
    }
}

/// `Row` puts the two halves side by side, `Column` one above the other.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Axis {
    Row,
    Column,
}

/// How a split shares its space: one half in points, or a fraction.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Size {
    First(f32),
    Second(f32),
    Ratio(f32),
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Node<T> {
    Group(Group<T>),
    Split {
        axis: Axis,
        size: Size,
        first: Box<Node<T>>,
        second: Box<Node<T>>,
    },
    /// Where the graphics views go. Never in the tree of views itself.
    Center,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Zone {
    Left,
    Right,
    Top,
    Bottom,
    /// Into the group, as another tab.
    Tab,
}

impl Zone {
    fn split(self) -> Option<(Axis, bool)> {
        match self {
            Zone::Left => Some((Axis::Row, true)),
            Zone::Right => Some((Axis::Row, false)),
            Zone::Top => Some((Axis::Column, true)),
            Zone::Bottom => Some((Axis::Column, false)),
            Zone::Tab => None,
        }
    }
}

/// Where a floating group came from, so a double click puts it back.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Home<T> {
    Beside(T, Zone),
    Center(Zone),
    /// Along an edge of the whole area.
    Edge(Zone),
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Float<T> {
    pub group: Group<T>,
    /// Top left corner, from the corner of the area it floats over.
    pub pos: [f32; 2],
    pub size: [f32; 2],
    #[serde(default = "Option::default")]
    pub home: Option<Home<T>>,
}

/// What is being moved. A group is named by one of its items.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What<T> {
    Tab(T),
    Group(T),
}

/// Where it is dropped. Groups are named by one of their items, because paths
/// change as soon as the moved items are taken out.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Target<T> {
    Group {
        anchor: T,
        zone: Zone,
    },
    /// Among the tabs of a group, before position `index`.
    TabAt {
        anchor: T,
        index: usize,
    },
    /// Beside the graphics area.
    Center(Zone),
    /// Along an edge of the whole area.
    Edge(Zone),
    Float {
        pos: [f32; 2],
        size: [f32; 2],
    },
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Dock<T> {
    pub root: Option<Node<T>>,
    #[serde(default = "Vec::new")]
    pub floats: Vec<Float<T>>,
}

impl<T: Item> Node<T> {
    pub fn group(tabs: Vec<T>) -> Self {
        Node::Group(Group::new(tabs))
    }

    pub fn split(axis: Axis, size: Size, first: Node<T>, second: Node<T>) -> Self {
        Node::Split {
            axis,
            size,
            first: Box::new(first),
            second: Box::new(second),
        }
    }

    pub fn each_group<'a>(&'a self, f: &mut impl FnMut(&'a Group<T>)) {
        match self {
            Node::Group(g) => f(g),
            Node::Split { first, second, .. } => {
                first.each_group(f);
                second.each_group(f);
            }
            Node::Center => {}
        }
    }

    fn each_group_mut(&mut self, f: &mut impl FnMut(&mut Group<T>)) {
        match self {
            Node::Group(g) => f(g),
            Node::Split { first, second, .. } => {
                first.each_group_mut(f);
                second.each_group_mut(f);
            }
            Node::Center => {}
        }
    }

    pub fn has_center(&self) -> bool {
        match self {
            Node::Center => true,
            Node::Split { first, second, .. } => first.has_center() || second.has_center(),
            Node::Group(_) => false,
        }
    }

    fn centers(&self) -> usize {
        match self {
            Node::Center => 1,
            Node::Split { first, second, .. } => first.centers() + second.centers(),
            Node::Group(_) => 0,
        }
    }

    fn depth(&self) -> usize {
        match self {
            Node::Split { first, second, .. } => 1 + first.depth().max(second.depth()),
            _ => 1,
        }
    }

    fn finite(&self) -> bool {
        match self {
            Node::Split {
                size,
                first,
                second,
                ..
            } => {
                let v = match size {
                    Size::First(v) | Size::Second(v) | Size::Ratio(v) => *v,
                };
                v.is_finite() && v >= 0.0 && first.finite() && second.finite()
            }
            _ => true,
        }
    }

    /// Drops empty groups; a split with one half left becomes that half.
    fn pruned(self) -> Option<Self> {
        match self {
            Node::Group(g) => (!g.tabs.is_empty()).then_some(Node::Group(g)),
            Node::Center => Some(Node::Center),
            Node::Split {
                axis,
                size,
                first,
                second,
            } => match (first.pruned(), second.pruned()) {
                (Some(a), Some(b)) => Some(Node::split(axis, size, a, b)),
                (a, b) => a.or(b),
            },
        }
    }

    /// The node holding `anchor` (or the centre, for `None`), mutably.
    fn find_mut(&mut self, anchor: Option<T>) -> Option<&mut Node<T>> {
        let here = match self {
            Node::Group(g) => anchor.is_some_and(|a| g.has(a)),
            Node::Center => anchor.is_none(),
            Node::Split { .. } => false,
        };
        if here {
            return Some(self);
        }
        match self {
            Node::Split { first, second, .. } => {
                first.find_mut(anchor).or_else(|| second.find_mut(anchor))
            }
            _ => None,
        }
    }

    /// The side of the centre the group holding `anchor` lies on.
    fn side_of(&self, anchor: T) -> Option<(bool, Option<Zone>)> {
        match self {
            Node::Group(g) => g.has(anchor).then_some((true, None)),
            Node::Center => None,
            Node::Split {
                axis,
                first,
                second,
                ..
            } => {
                for (node, other, in_first) in [(first, second, true), (second, first, false)] {
                    if let Some((found, side)) = node.side_of(anchor) {
                        let here = other.has_center().then_some(match (axis, in_first) {
                            (Axis::Row, true) => Zone::Left,
                            (Axis::Row, false) => Zone::Right,
                            (Axis::Column, true) => Zone::Top,
                            (Axis::Column, false) => Zone::Bottom,
                        });
                        return Some((found, side.or(here)));
                    }
                }
                None
            }
        }
    }

    /// A neighbour of the group holding `anchor`, and the zone of the
    /// neighbour it occupies.
    fn home_of(&self, anchor: T) -> Option<Home<T>> {
        let Node::Split {
            axis,
            first,
            second,
            ..
        } = self
        else {
            return None;
        };
        for (node, other, in_first) in [(first, second, true), (second, first, false)] {
            let here = matches!(node.as_ref(), Node::Group(g) if g.has(anchor));
            if here {
                let zone = match (axis, in_first) {
                    (Axis::Row, true) => Zone::Left,
                    (Axis::Row, false) => Zone::Right,
                    (Axis::Column, true) => Zone::Top,
                    (Axis::Column, false) => Zone::Bottom,
                };
                return Some(match other.as_ref() {
                    Node::Group(g) => Home::Beside(g.front()?, zone),
                    Node::Center => Home::Center(zone),
                    // A bigger block holding the centre: the outer edge.
                    n if n.has_center() => Home::Edge(zone),
                    n => {
                        let mut first_item = None;
                        n.each_group(&mut |g| first_item = first_item.or_else(|| g.front()));
                        Home::Beside(first_item?, zone)
                    }
                });
            }
        }
        first.home_of(anchor).or_else(|| second.home_of(anchor))
    }
}

impl<T: Item> Dock<T> {
    pub fn new(root: Option<Node<T>>) -> Self {
        Dock {
            root,
            floats: Vec::new(),
        }
    }

    /// Every group, docked ones first.
    pub fn groups(&self) -> Vec<&Group<T>> {
        let mut out = Vec::new();
        if let Some(r) = &self.root {
            r.each_group(&mut |g| out.push(g));
        }
        out.extend(self.floats.iter().map(|f| &f.group));
        out
    }

    pub fn items(&self) -> Vec<T> {
        self.groups()
            .iter()
            .flat_map(|g| g.tabs.iter().copied())
            .collect()
    }

    pub fn contains(&self, item: T) -> bool {
        self.group_of(item).is_some()
    }

    pub fn group_of(&self, item: T) -> Option<&Group<T>> {
        let mut found = None;
        if let Some(r) = &self.root {
            r.each_group(&mut |g| {
                if found.is_none() && g.has(item) {
                    found = Some(g);
                }
            });
        }
        found.or_else(|| self.floats.iter().map(|f| &f.group).find(|g| g.has(item)))
    }

    pub fn group_mut(&mut self, item: T) -> Option<&mut Group<T>> {
        let docked = self
            .root
            .as_mut()
            .and_then(|r| r.find_mut(Some(item)))
            .and_then(|n| match n {
                Node::Group(g) => Some(g),
                _ => None,
            });
        match docked {
            Some(g) => Some(g),
            None => self
                .floats
                .iter_mut()
                .map(|f| &mut f.group)
                .find(|g| g.has(item)),
        }
    }

    pub fn float_of(&self, item: T) -> Option<usize> {
        self.floats.iter().position(|f| f.group.has(item))
    }

    pub fn activate(&mut self, item: T) {
        if let Some(g) = self.group_mut(item) {
            g.activate(item);
        }
    }

    /// The side of the graphics area a docked group is on.
    pub fn side_of(&self, item: T) -> Option<Zone> {
        self.root.as_ref()?.side_of(item)?.1
    }

    /// Hides or restores the whole group holding `item`. Floating groups
    /// cannot be unpinned.
    pub fn set_pinned(&mut self, item: T, pinned: bool) {
        if self.float_of(item).is_some() {
            return;
        }
        if let Some(g) = self.group_mut(item) {
            g.pinned = pinned;
            g.activate(item);
        }
    }

    /// Moves a floating group to the top of the pile.
    pub fn raise(&mut self, item: T) {
        if let Some(i) = self.float_of(item) {
            let f = self.floats.remove(i);
            self.floats.push(f);
        }
    }

    /// Takes items out of the tree and the floating groups.
    pub fn remove(&mut self, items: &[T]) {
        let keep = |t: T| !items.contains(&t);
        if let Some(mut r) = self.root.take() {
            r.each_group_mut(&mut |g| g.retain(keep));
            self.root = r.pruned();
        }
        for f in &mut self.floats {
            f.group.retain(keep);
        }
        self.floats.retain(|f| !f.group.tabs.is_empty());
    }

    /// Moves a tab or a group to a target. Returns whether anything changed.
    /// Whatever the target, no item is lost: one that cannot be placed floats.
    pub fn move_to(&mut self, what: What<T>, target: Target<T>, sizes: [f32; 2]) -> bool {
        let (moved, front) = match what {
            What::Tab(t) if self.contains(t) => (vec![t], t),
            What::Group(a) => match self.group_of(a) {
                Some(g) => (g.tabs.clone(), g.front().unwrap_or(a)),
                None => return false,
            },
            What::Tab(_) => return false,
        };
        // A target named by a moved item is renamed to one that stays.
        let stays = |dock: &Self, anchor: T| -> Option<T> {
            if moved.contains(&anchor) {
                dock.group_of(anchor)?
                    .tabs
                    .iter()
                    .copied()
                    .find(|t| !moved.contains(t))
            } else {
                dock.contains(anchor).then_some(anchor)
            }
        };
        let target = match target {
            Target::Group { anchor, zone } => match stays(self, anchor) {
                Some(anchor) => Target::Group { anchor, zone },
                None => return false,
            },
            Target::TabAt { anchor, mut index } => {
                let Some(group) = self.group_of(anchor) else {
                    return false;
                };
                // The index counted the tabs being moved away.
                index -= group
                    .tabs
                    .iter()
                    .take(index)
                    .filter(|t| moved.contains(t))
                    .count();
                match stays(self, anchor) {
                    Some(anchor) => Target::TabAt { anchor, index },
                    None => return false,
                }
            }
            other => other,
        };
        let before = self.clone();
        self.remove(&moved);
        let mut group = Group::new(moved);
        group.activate(front);
        self.insert(group, target, sizes);
        *self != before
    }

    /// Puts a group whose items are in no other group into place.
    pub fn insert(&mut self, mut group: Group<T>, target: Target<T>, sizes: [f32; 2]) {
        if group.tabs.is_empty() {
            return;
        }
        let float = |dock: &mut Self, group, pos, size| {
            dock.floats.push(Float {
                group,
                pos,
                size,
                home: None,
            })
        };
        match target {
            Target::Float { pos, size } => float(self, group, pos, size),
            Target::Group {
                anchor,
                zone: Zone::Tab,
            }
            | Target::TabAt { anchor, .. } => {
                let index = match target {
                    Target::TabAt { index, .. } => Some(index),
                    _ => None,
                };
                let front = group.front();
                match self.group_mut(anchor) {
                    Some(g) => {
                        let at = index.unwrap_or(g.tabs.len()).min(g.tabs.len());
                        g.tabs.splice(at..at, group.tabs);
                        if let Some(f) = front {
                            g.activate(f);
                        }
                    }
                    None => float(self, group, [40.0, 40.0], sizes),
                }
            }
            Target::Group { anchor, zone } => {
                // Beside a floating group there is nothing to split: join it.
                if self.float_of(anchor).is_some() {
                    let t = Target::Group {
                        anchor,
                        zone: Zone::Tab,
                    };
                    return self.insert(group, t, sizes);
                }
                group.pinned = true;
                self.split_node(Some(anchor), group, zone, Size::Ratio(0.5), sizes);
            }
            Target::Center(zone) => {
                let size = Self::fixed(zone, sizes);
                self.split_node(None, group, zone, size, sizes);
            }
            Target::Edge(zone) => {
                let Some((axis, first)) = zone.split() else {
                    return float(self, group, [40.0, 40.0], sizes);
                };
                group.pinned = true;
                let new = Node::Group(group);
                self.root = Some(match self.root.take() {
                    None => new,
                    Some(old) => {
                        let size = Self::fixed(zone, sizes);
                        if first {
                            Node::split(axis, size, new, old)
                        } else {
                            Node::split(axis, size, old, new)
                        }
                    }
                });
            }
        }
    }

    /// The size a group takes when it lands beside the centre or on an edge.
    fn fixed(zone: Zone, [width, height]: [f32; 2]) -> Size {
        match zone {
            Zone::Left => Size::First(width),
            Zone::Right => Size::Second(width),
            Zone::Top => Size::First(height),
            Zone::Bottom => Size::Second(height),
            Zone::Tab => Size::Ratio(0.5),
        }
    }

    fn split_node(
        &mut self,
        anchor: Option<T>,
        group: Group<T>,
        zone: Zone,
        size: Size,
        float_size: [f32; 2],
    ) {
        let node = self.root.as_mut().and_then(|r| r.find_mut(anchor));
        match (node, zone.split()) {
            (Some(node), Some((axis, first))) => {
                let old = std::mem::replace(node, Node::Center);
                let new = Node::Group(group);
                *node = if first {
                    Node::split(axis, size, new, old)
                } else {
                    Node::split(axis, size, old, new)
                };
            }
            _ => self.floats.push(Float {
                group,
                pos: [40.0, 40.0],
                size: float_size,
                home: None,
            }),
        }
    }

    /// Floats a docked group (or one tab of it) and remembers where it was.
    pub fn float(&mut self, what: What<T>, pos: [f32; 2], size: [f32; 2]) -> bool {
        let anchor = match what {
            What::Tab(t) | What::Group(t) => t,
        };
        if self.float_of(anchor).is_some() && matches!(what, What::Group(_)) {
            return false;
        }
        let home = self.home_of(what);
        if !self.move_to(what, Target::Float { pos, size }, size) {
            return false;
        }
        if let Some(i) = self.float_of(anchor) {
            self.floats[i].home = home;
        }
        true
    }

    fn home_of(&self, what: What<T>) -> Option<Home<T>> {
        let (anchor, tab) = match what {
            What::Tab(t) => (t, true),
            What::Group(t) => (t, false),
        };
        if tab {
            let other = self.group_of(anchor)?.tabs.iter().find(|t| **t != anchor);
            if let Some(other) = other {
                return Some(Home::Beside(*other, Zone::Tab));
            }
        }
        self.root.as_ref()?.home_of(anchor)
    }

    /// Puts a floating group back where it came from, else along `fallback`.
    pub fn dock_back(&mut self, item: T, fallback: Zone, sizes: [f32; 2]) -> bool {
        let Some(i) = self.float_of(item) else {
            return false;
        };
        let f = self.floats.remove(i);
        let target = match f.home {
            Some(Home::Beside(anchor, zone)) if self.contains(anchor) => {
                Target::Group { anchor, zone }
            }
            Some(Home::Center(zone)) if self.root.as_ref().is_some_and(Node::has_center) => {
                Target::Center(zone)
            }
            Some(Home::Edge(zone)) => Target::Edge(zone),
            _ => Target::Edge(fallback),
        };
        // Back beside its neighbour it takes the size it had floating.
        let sizes = match f.home {
            Some(_) => [f.size[0].min(sizes[0]), f.size[1].min(sizes[1])],
            None => sizes,
        };
        self.insert(f.group, target, sizes);
        true
    }

    /// Sets the size of the split at `path` (true = second half).
    pub fn set_split(&mut self, path: &[bool], new: Size) {
        let mut node = self.root.as_mut();
        for second in path {
            node = match node {
                Some(Node::Split {
                    first, second: s, ..
                }) => Some(if *second { s } else { first }),
                _ => None,
            };
        }
        if let Some(Node::Split { size, .. }) = node {
            *size = new;
        }
    }

    /// Whether a tree read from a file can be used: the right number of
    /// centres, not too deep, sizes that are numbers.
    pub fn usable(&self, centers: usize) -> bool {
        let found = self.root.as_ref().map_or(0, Node::centers);
        let shape = self
            .root
            .as_ref()
            .is_none_or(|r| r.depth() <= DEEPEST && r.finite());
        found == centers
            && shape
            && self
                .floats
                .iter()
                .all(|f| f.pos.iter().chain(&f.size).all(|v| v.is_finite()))
    }

    /// Removes second copies of items and items `known` rejects.
    pub fn dedupe(&mut self, mut known: impl FnMut(T) -> bool) {
        let mut seen = std::collections::BTreeSet::new();
        let mut visit = |g: &mut Group<T>| {
            g.tabs.retain(|t| known(*t) && seen.insert(*t));
            g.active = g.active.min(g.tabs.len().saturating_sub(1));
        };
        if let Some(mut r) = self.root.take() {
            r.each_group_mut(&mut visit);
            self.root = r.pruned();
        }
        for f in &mut self.floats {
            visit(&mut f.group);
        }
        self.floats.retain(|f| !f.group.tabs.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [f32; 2] = [300.0, 180.0];

    /// Left group {1,2,3}, centre, bottom group {4,5}.
    fn sample() -> Dock<u32> {
        Dock::new(Some(Node::split(
            Axis::Row,
            Size::First(300.0),
            Node::group(vec![1, 2, 3]),
            Node::split(
                Axis::Column,
                Size::Second(180.0),
                Node::Center,
                Node::group(vec![4, 5]),
            ),
        )))
    }

    fn sorted(d: &Dock<u32>) -> Vec<u32> {
        let mut v = d.items();
        v.sort_unstable();
        v
    }

    #[test]
    fn a_tab_docks_floats_and_returns() {
        let mut d = sample();
        assert_eq!(d.side_of(1), Some(Zone::Left));
        assert_eq!(d.side_of(4), Some(Zone::Bottom));
        // Tear off.
        assert!(d.float(What::Tab(2), [10.0, 20.0], SIZES));
        assert_eq!(d.float_of(2), Some(0));
        assert_eq!(d.group_of(1).map(|g| g.tabs.clone()), Some(vec![1, 3]));
        // And back, as a tab of the group it left.
        assert!(d.dock_back(2, Zone::Right, SIZES));
        assert!(d.floats.is_empty());
        assert!(d
            .group_of(1)
            .is_some_and(|g| g.has(2) && g.front() == Some(2)));
        assert_eq!(sorted(&d), [1, 2, 3, 4, 5]);
    }

    #[test]
    fn a_whole_group_floats_and_returns_to_its_side() {
        for anchor in [1, 4] {
            let mut d = sample();
            let side = d.side_of(anchor);
            assert!(d.float(What::Group(anchor), [10.0, 20.0], SIZES));
            assert_eq!(
                d.floats[0].group.tabs.len(),
                if anchor == 1 { 3 } else { 2 }
            );
            assert!(!d.float(What::Group(anchor), [0.0, 0.0], SIZES));
            assert!(d.dock_back(anchor, Zone::Right, SIZES));
            assert_eq!(d.side_of(anchor), side);
            assert_eq!(d, sample(), "round trip from {anchor}");
        }
    }

    #[test]
    fn splits_tabs_and_edges() {
        let mut d = sample();
        let group = |a, zone| Target::Group { anchor: a, zone };
        assert!(d.move_to(What::Tab(3), group(1, Zone::Bottom), SIZES));
        assert_eq!(d.side_of(3), Some(Zone::Left));
        assert_eq!(d.groups().len(), 3);
        assert!(d.move_to(What::Tab(3), group(4, Zone::Tab), SIZES));
        assert_eq!(d.group_of(3).map(|g| g.tabs.clone()), Some(vec![4, 5, 3]));
        assert_eq!(d.groups().len(), 2, "the emptied split collapses");
        assert!(d.move_to(What::Group(4), Target::Edge(Zone::Right), SIZES));
        assert_eq!(d.side_of(4), Some(Zone::Right));
        assert!(d.move_to(What::Tab(4), Target::Center(Zone::Top), SIZES));
        assert_eq!(d.side_of(4), Some(Zone::Top));
        assert_eq!(sorted(&d), [1, 2, 3, 4, 5]);
        assert!(d.usable(1));
    }

    #[test]
    fn tabs_reorder_and_self_drops_change_nothing() {
        let mut d = sample();
        let at = |a, i| Target::TabAt {
            anchor: a,
            index: i,
        };
        assert!(d.move_to(What::Tab(1), at(2, 3), SIZES));
        assert_eq!(d.group_of(1).map(|g| g.tabs.clone()), Some(vec![2, 3, 1]));
        assert!(d.move_to(What::Tab(1), at(2, 0), SIZES));
        assert_eq!(d.group_of(1).map(|g| g.tabs.clone()), Some(vec![1, 2, 3]));
        let before = d.clone();
        for t in [
            Target::Group {
                anchor: 1,
                zone: Zone::Tab,
            },
            Target::Group {
                anchor: 2,
                zone: Zone::Left,
            },
            at(1, 1),
        ] {
            assert!(!d.move_to(What::Group(1), t, SIZES), "{t:?}");
            assert_eq!(d, before);
        }
        // A lone tab dropped beside itself stays.
        let mut d = Dock::new(Some(Node::split(
            Axis::Row,
            Size::First(100.0),
            Node::group(vec![9]),
            Node::Center,
        )));
        let t = Target::Group {
            anchor: 9,
            zone: Zone::Top,
        };
        assert!(!d.move_to(What::Tab(9), t, SIZES));
        assert_eq!(d.items(), [9]);
    }

    #[test]
    fn unknown_anchors_lose_nothing() {
        let mut d = sample();
        for target in [
            Target::Group {
                anchor: 99,
                zone: Zone::Left,
            },
            Target::TabAt {
                anchor: 99,
                index: 7,
            },
        ] {
            assert!(!d.move_to(What::Tab(1), target, SIZES));
        }
        assert!(!d.move_to(What::Tab(99), Target::Edge(Zone::Left), SIZES));
        d.insert(Group::new(vec![6]), Target::Center(Zone::Tab), SIZES);
        assert_eq!(sorted(&d), [1, 2, 3, 4, 5, 6]);
        d.move_to(What::Tab(6), Target::Edge(Zone::Tab), SIZES);
        assert_eq!(sorted(&d), [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn every_move_keeps_every_item_once() {
        // A long pseudo-random walk over all operations.
        let mut d = sample();
        let mut x: u64 = 0x2545_F491_4F6C_DD1D;
        let mut roll = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        let zones = [Zone::Left, Zone::Right, Zone::Top, Zone::Bottom, Zone::Tab];
        for step in 0..6000 {
            let a = 1 + roll(5) as u32;
            let b = 1 + roll(5) as u32;
            let zone = zones[roll(5) as usize];
            let what = if roll(2) == 0 {
                What::Tab(a)
            } else {
                What::Group(a)
            };
            match roll(7) {
                0 => {
                    d.move_to(what, Target::Group { anchor: b, zone }, SIZES);
                }
                1 => {
                    let index = roll(6) as usize;
                    d.move_to(what, Target::TabAt { anchor: b, index }, SIZES);
                }
                2 => {
                    d.move_to(what, Target::Edge(zone), SIZES);
                }
                3 => {
                    d.move_to(what, Target::Center(zone), SIZES);
                }
                4 => {
                    d.float(what, [1.0, 1.0], SIZES);
                }
                5 => {
                    d.dock_back(a, zone, SIZES);
                }
                _ => d.set_pinned(a, roll(2) == 0),
            }
            assert_eq!(sorted(&d), [1, 2, 3, 4, 5], "step {step}");
            assert!(d.usable(1), "step {step}: {d:?}");
        }
    }
}
