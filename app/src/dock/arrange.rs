//! The saved arrangement: where the panes and views are, what is closed, the
//! named layouts, and the built-in ones. A damaged entry falls back to the
//! default and says so; it never stops the program.

use super::look::Look;
use super::model::{Axis, Dock, Group, Node, Size, Target, Zone};
use crate::settings::Pane;
use crate::toolbars::Place;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet};

pub const FEMAP: &str = "FEMAP default";
pub const CLASSIC: &str = "Classic (panes on both sides)";
pub const BUILT_IN: [&str; 2] = [FEMAP, CLASSIC];

/// Most graphics views a file may ask for.
pub const MOST_VIEWS: usize = 16;

/// Sizes a pane takes when it lands on an edge: width, height.
pub const DOCK_SIZE: [f32; 2] = [330.0, 180.0];

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct SavedView {
    pub look: Look,
    /// Camera orientation as a quaternion.
    pub orientation: [f32; 4],
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Arrangement {
    pub panes: Dock<Pane>,
    #[serde(default)]
    pub closed: BTreeSet<Pane>,
    /// Graphics views by number.
    pub views: Dock<u32>,
    #[serde(default)]
    pub saved: BTreeMap<u32, SavedView>,
    #[serde(default)]
    pub active_view: u32,
    /// Set when the stored arrangement could not be read.
    #[serde(skip)]
    pub damaged: bool,
    /// A pane a command asked to see, for the window to fly out if hidden.
    #[serde(skip)]
    pub reveal: Option<Pane>,
}

impl Default for Arrangement {
    fn default() -> Self {
        Arrangement::femap()
    }
}

fn bottom_of_center() -> Node<Pane> {
    Node::split(
        Axis::Column,
        Size::Second(DOCK_SIZE[1]),
        Node::Center,
        Node::group(vec![Pane::Messages, Pane::DataTable]),
    )
}

impl Arrangement {
    fn with_panes(root: Node<Pane>) -> Self {
        Arrangement {
            panes: Dock::new(Some(root)),
            closed: BTreeSet::new(),
            views: Dock::new(Some(Node::group(vec![1]))),
            saved: BTreeMap::new(),
            active_view: 1,
            damaged: false,
            reveal: None,
        }
    }

    /// FEMAP's arrangement: the dockable panes tabbed on the left, Messages
    /// and the Data Table under the graphics.
    pub fn femap() -> Self {
        Arrangement::with_panes(Node::split(
            Axis::Row,
            Size::First(DOCK_SIZE[0]),
            Node::group(vec![
                Pane::ModelInfo,
                Pane::MeshingToolbox,
                Pane::PostProcessing,
                Pane::EntityEditor,
                Pane::StrengthChecks,
                Pane::Script,
            ]),
            bottom_of_center(),
        ))
    }

    /// Model Info on the left, the editors on the right.
    pub fn classic() -> Self {
        Arrangement::with_panes(Node::split(
            Axis::Row,
            Size::First(270.0),
            Node::group(vec![Pane::ModelInfo]),
            Node::split(
                Axis::Row,
                Size::Second(340.0),
                bottom_of_center(),
                Node::group(vec![
                    Pane::EntityEditor,
                    Pane::MeshingToolbox,
                    Pane::PostProcessing,
                    Pane::StrengthChecks,
                    Pane::Script,
                ]),
            ),
        ))
    }

    pub fn built_in(name: &str) -> Option<Arrangement> {
        match name {
            FEMAP => Some(Arrangement::femap()),
            CLASSIC => Some(Arrangement::classic()),
            _ => None,
        }
    }

    pub fn shows(&self, p: Pane) -> bool {
        !self.closed.contains(&p)
    }

    /// The tab of a group that is showing: the front one, or the next open one.
    pub fn front(&self, g: &Group<Pane>) -> Option<Pane> {
        g.front()
            .filter(|p| self.shows(*p))
            .or_else(|| g.tabs.iter().copied().find(|p| self.shows(*p)))
    }

    /// Shows a pane and brings it to the front.
    pub fn activate(&mut self, p: Pane) {
        self.closed.remove(&p);
        self.panes.activate(p);
        self.panes.raise(p);
    }

    /// Makes the docked area or floating window holding `pane` at least (or,
    /// without `grow_only`, exactly) `px` wide or high.
    pub fn set_extent(&mut self, pane: Pane, axis: Axis, px: f32, grow_only: bool) {
        if let Some(i) = self.panes.float_of(pane) {
            let slot = &mut self.panes.floats[i].size[usize::from(axis == Axis::Column)];
            *slot = if grow_only { slot.max(px) } else { px };
            return;
        }
        fn walk(node: &mut Node<Pane>, pane: Pane, axis: Axis, px: f32, grow: bool) -> bool {
            match node {
                Node::Group(g) => g.has(pane),
                Node::Center => false,
                Node::Split {
                    axis: a,
                    size,
                    first,
                    second,
                } => {
                    let in_first = walk(first, pane, axis, px, grow);
                    let in_second = !in_first && walk(second, pane, axis, px, grow);
                    let beside_center =
                        (in_first && second.has_center()) || (in_second && first.has_center());
                    if beside_center && *a == axis {
                        match size {
                            Size::First(v) if in_first => *v = if grow { v.max(px) } else { px },
                            Size::Second(v) if in_second => *v = if grow { v.max(px) } else { px },
                            _ => {}
                        }
                    }
                    in_first || in_second
                }
            }
        }
        if let Some(root) = &mut self.panes.root {
            walk(root, pane, axis, px, grow_only);
        }
    }

    /// The width or height in points of the docked area holding `pane`.
    pub fn extent(&self, pane: Pane, axis: Axis) -> f32 {
        fn walk(node: &Node<Pane>, pane: Pane, axis: Axis) -> (bool, Option<f32>) {
            match node {
                Node::Group(g) => (g.has(pane), None),
                Node::Center => (false, None),
                Node::Split {
                    axis: a,
                    size,
                    first,
                    second,
                } => {
                    for (half, other, is_first) in [(first, second, true), (second, first, false)] {
                        let (found, px) = walk(half, pane, axis);
                        if !found {
                            continue;
                        }
                        let here = match size {
                            Size::First(v) if is_first => Some(*v),
                            Size::Second(v) if !is_first => Some(*v),
                            _ => None,
                        };
                        let here = here.filter(|_| *a == axis && other.has_center());
                        return (true, px.or(here));
                    }
                    (false, None)
                }
            }
        }
        let fallback = DOCK_SIZE[usize::from(axis == Axis::Column)];
        self.panes
            .root
            .as_ref()
            .and_then(|r| walk(r, pane, axis).1)
            .unwrap_or(fallback)
    }

    /// Repairs what can be repaired and replaces what cannot.
    pub fn sanitise(&mut self) {
        let fallback = Arrangement::femap();
        if !self.panes.usable(1) {
            self.panes = fallback.panes.clone();
            self.damaged = true;
        }
        if !self.views.usable(0) {
            self.views = fallback.views.clone();
            self.damaged = true;
        }
        self.panes.dedupe(|_| true);
        for pane in Pane::ALL {
            if self.panes.contains(pane) {
                continue;
            }
            // Beside the panes it is tabbed with by default.
            let mate = fallback.panes.group_of(pane).and_then(|g| {
                g.tabs
                    .iter()
                    .copied()
                    .find(|m| *m != pane && self.panes.contains(*m))
            });
            let target = match mate {
                Some(anchor) => Target::Group {
                    anchor,
                    zone: Zone::Tab,
                },
                None => Target::Edge(fallback.panes.side_of(pane).unwrap_or(Zone::Left)),
            };
            self.panes.insert(Group::new(vec![pane]), target, DOCK_SIZE);
        }
        let mut kept = 0;
        self.views.dedupe(|n| {
            kept += 1;
            n > 0 && kept <= MOST_VIEWS
        });
        if self.views.items().is_empty() {
            self.views = fallback.views;
        }
        self.saved
            .retain(|n, v| self.views.contains(*n) && v.orientation.iter().all(|x| x.is_finite()));
        if !self.views.contains(self.active_view) {
            self.active_view = self.views.items().first().copied().unwrap_or(1);
        }
    }
}

/// Written inside a one-element list, so that the settings merge replaces the
/// whole tree instead of mixing two of them entry by entry.
mod wrapped {
    use super::*;

    pub fn serialize<S: Serializer>(a: &Arrangement, s: S) -> Result<S::Ok, S::Error> {
        [a].serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Arrangement, D::Error> {
        let value = serde_json::Value::deserialize(d)?;
        let read = value
            .as_array()
            .filter(|a| a.len() == 1)
            .and_then(|a| Arrangement::deserialize(&a[0]).ok());
        Ok(read.unwrap_or_else(|| Arrangement {
            damaged: true,
            ..Arrangement::femap()
        }))
    }
}

/// A layout kept under a name.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Stored {
    #[serde(with = "wrapped")]
    pub arrangement: Arrangement,
    pub toolbars: Vec<Place>,
}

impl Stored {
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }

    /// Reads a layout file. Anything unusable is an error, not a layout.
    pub fn from_json(text: &str) -> Result<Stored, String> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if value.get("arrangement").is_none() {
            return Err("not a layout file".into());
        }
        let mut s = Stored::deserialize(value).map_err(|e| e.to_string())?;
        s.arrangement.sanitise();
        if s.arrangement.damaged {
            return Err("the arrangement in it is damaged".into());
        }
        Ok(s)
    }
}

/// The window and everything arranged in it, as stored in the settings.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    #[serde(with = "wrapped")]
    pub arrangement: Arrangement,
    pub named: BTreeMap<String, Stored>,
    pub window: [f32; 2],
    /// The width of the left panes and height of the bottom panes last set
    /// from the window. Sizes that differ were chosen by hand and are kept.
    pub auto_dock: [f32; 2],
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            arrangement: Arrangement::femap(),
            named: BTreeMap::new(),
            window: [1440.0, 880.0],
            auto_dock: DOCK_SIZE,
        }
    }
}

impl Layout {
    pub fn shows(&self, p: Pane) -> bool {
        self.arrangement.shows(p)
    }

    pub fn set_shown(&mut self, p: Pane, on: bool) {
        if on {
            self.arrangement.closed.remove(&p);
        } else {
            self.arrangement.closed.insert(p);
        }
    }

    /// Shows a pane and brings its tab to the front; one hidden on an edge
    /// flies out.
    pub fn activate(&mut self, p: Pane) {
        self.arrangement.activate(p);
        self.arrangement.reveal = Some(p);
    }

    /// Every name a layout can be loaded by.
    pub fn names(&self) -> Vec<String> {
        BUILT_IN
            .iter()
            .map(|n| n.to_string())
            .chain(self.named.keys().cloned())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_panes(a: &Arrangement) -> bool {
        let mut items = a.panes.items();
        items.sort_unstable();
        let mut all = Pane::ALL.to_vec();
        all.sort_unstable();
        items == all
    }

    #[test]
    fn the_built_in_layouts_are_complete() {
        for name in BUILT_IN {
            let mut a = Arrangement::built_in(name).unwrap_or_default();
            let before = a.clone();
            a.sanitise();
            assert!(a == before && all_panes(&a), "{name}");
        }
        let f = Arrangement::femap();
        assert_eq!(f.panes.side_of(Pane::EntityEditor), Some(Zone::Left));
        assert_eq!(f.panes.side_of(Pane::Messages), Some(Zone::Bottom));
        assert_eq!(
            Arrangement::classic().panes.side_of(Pane::EntityEditor),
            Some(Zone::Right)
        );
    }

    #[test]
    fn a_layout_round_trips() {
        let mut l = Layout::default();
        let a = &mut l.arrangement;
        a.closed.insert(Pane::Script);
        a.panes.set_pinned(Pane::Messages, false);
        assert!(a.panes.float(
            super::super::model::What::Tab(Pane::PostProcessing),
            [30.0, 40.0],
            [320.0, 400.0]
        ));
        l.named.insert(
            "mine".into(),
            Stored {
                arrangement: a.clone(),
                toolbars: Vec::new(),
            },
        );
        let text = serde_json::to_string(&l).unwrap_or_default();
        let back: Layout = serde_json::from_str(&text).unwrap_or_default();
        assert_eq!(back, l);
        let stored = &l.named["mine"];
        let again = Stored::from_json(&stored.to_json().unwrap_or_default());
        assert_eq!(again.as_ref(), Ok(stored));
    }

    #[test]
    fn a_corrupted_layout_falls_back_to_the_default() {
        for bad in [
            "7",
            "[]",
            "[{\"panes\":3}]",
            "[{\"panes\":{\"root\":null},\"views\":{\"root\":null}}]",
            "\"x\"",
        ] {
            let text = format!("{{\"arrangement\":{bad},\"window\":[900,700]}}");
            let mut l: Layout = serde_json::from_str(&text).unwrap_or_default();
            l.arrangement.sanitise();
            assert!(l.arrangement.damaged, "{bad}");
            assert_eq!(l.arrangement.panes, Arrangement::femap().panes, "{bad}");
            assert_eq!(l.window, [900.0, 700.0]);
        }
        assert!(Stored::from_json("{ not json").is_err());
        assert!(Stored::from_json("{\"other\":1}").is_err());
        assert!(Stored::from_json("{\"arrangement\":[1]}").is_err());
    }

    #[test]
    fn repeats_and_missing_panes_are_repaired() {
        let mut a = Arrangement::with_panes(Node::split(
            Axis::Row,
            Size::First(200.0),
            Node::group(vec![Pane::ModelInfo, Pane::ModelInfo]),
            Node::split(
                Axis::Row,
                Size::Second(200.0),
                Node::Center,
                Node::group(vec![Pane::ModelInfo, Pane::Messages]),
            ),
        ));
        a.views = Dock::new(Some(Node::group(vec![0, 2, 2])));
        a.sanitise();
        assert!(all_panes(&a) && !a.damaged);
        assert_eq!((a.views.items(), a.active_view), (vec![2], 2));
    }

    #[test]
    fn a_pane_can_be_widened() {
        let mut a = Arrangement::classic();
        a.set_extent(Pane::Script, Axis::Row, 520.0, true);
        a.set_extent(Pane::Messages, Axis::Column, 300.0, false);
        let text = format!("{:?}", a.panes);
        assert!(
            text.contains("Second(520.0)") && text.contains("Second(300.0)"),
            "{text}"
        );
    }
}
