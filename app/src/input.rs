//! Fixes applied to egui's raw input and output, in one place for the window
//! and the test harness alike.
//!
//! * A press, move and release that arrive in one frame (pen, touch, remote
//!   desktop, automation) are spread over successive frames, in order, so the
//!   drag they make is seen.
//! * In the accessibility tree the floating windows and dialogs come in the
//!   order they are stacked on screen, everything behind a modal dialog is
//!   marked disabled, and an "invoke" aimed there is dropped.
//! * Every container has a rectangle. egui leaves its panels, dialogs, menus and
//!   pop-ups without one; a client that looks for what is at a point by going
//!   down the tree through the rectangles then passes them by, with everything
//!   in them, and answers with whatever lies behind.
//! * A field with no name of its own is named after its label: the layout it
//!   sits in decides first, where things are on screen second.
//! * A combo box says whether its list is open, and can be expanded and
//!   collapsed as well as clicked.

use eframe::egui::{self, accesskit, Event, FullOutput, PointerButton, Pos2, RawInput};
use std::collections::{HashMap, HashSet};

/// Movement, in points, beyond which egui takes a press for a drag.
const DRAG_DISTANCE: f32 = 6.0;

#[derive(Default)]
struct Fixes {
    /// Events waiting for the next frame.
    pending: Vec<Event>,
    /// The button held, and where it went down.
    down: Option<(PointerButton, Pos2)>,
    /// Nodes behind the modal dialog of the last frame.
    blocked: HashSet<accesskit::NodeId>,
    /// Nodes of the last frame that can be expanded or collapsed.
    expandable: HashSet<accesskit::NodeId>,
}

pub fn install(ctx: &egui::Context) {
    // The application keeps the scale in its settings and has its own keys.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.add_plugin(Fixes::default());
}

/// How many of `events` belong to this frame. `down` follows the button.
fn cut(down: &mut Option<(PointerButton, Pos2)>, events: &[Event]) -> usize {
    let mut pressed_here = false;
    let mut moved_here = false;
    for (i, event) in events.iter().enumerate() {
        match event {
            Event::PointerButton {
                pos,
                button,
                pressed: true,
                ..
            } if down.is_none() => {
                *down = Some((*button, *pos));
                pressed_here = true;
                moved_here = false;
            }
            Event::PointerMoved(at) => {
                if let Some((_, from)) = down {
                    if from.distance(*at) > DRAG_DISTANCE {
                        // The press is seen on its own frame first.
                        if pressed_here {
                            return i;
                        }
                        moved_here = true;
                    }
                }
            }
            Event::PointerButton {
                button,
                pressed: false,
                ..
            } if down.is_some_and(|d| d.0 == *button) => {
                // The movement is seen while the button is still down.
                if moved_here {
                    return i;
                }
                *down = None;
                pressed_here = false;
            }
            _ => {}
        }
    }
    events.len()
}

impl egui::Plugin for Fixes {
    fn debug_name(&self) -> &'static str {
        "femos input and accessibility"
    }

    fn input_hook(&mut self, ctx: &egui::Context, input: &mut RawInput) {
        let mut events = std::mem::take(&mut self.pending);
        events.append(&mut input.events);
        unfold(&mut events, &self.expandable);
        let blocked = &self.blocked;
        events.retain(|e| {
            !matches!(e, Event::AccessKitActionRequest(r)
                if r.action == accesskit::Action::Click && blocked.contains(&r.target_node))
        });
        let now = cut(&mut self.down, &events);
        self.pending = events.split_off(now);
        input.events = events;
        if !self.pending.is_empty() {
            ctx.request_repaint();
        }
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut FullOutput) {
        if let Some(update) = &mut output.platform_output.accesskit_update {
            // Named first: `clip` takes the bounds of what is scrolled away.
            let places = places(ctx, update);
            name_fields(update, &places);
            clip(ctx, update);
            self.blocked = stack(ctx, update);
            self.expandable = expanded(ctx, update, &self.blocked);
        }
    }
}

/// egui opens and closes on a click and takes no notice of "expand" and
/// "collapse", so those become clicks. A client only sends the one that changes
/// the state.
fn unfold(events: &mut [Event], expandable: &HashSet<accesskit::NodeId>) {
    for event in events {
        if let Event::AccessKitActionRequest(r) = event {
            if matches!(
                r.action,
                accesskit::Action::Expand | accesskit::Action::Collapse
            ) && expandable.contains(&r.target_node)
            {
                r.action = accesskit::Action::Click;
            }
        }
    }
}

/// Says of every combo box whether its list is open (egui does not, and a client
/// then refuses to expand it). Returns what can be expanded.
fn expanded(
    ctx: &egui::Context,
    update: &mut accesskit::TreeUpdate,
    blocked: &HashSet<accesskit::NodeId>,
) -> HashSet<accesskit::NodeId> {
    let mut expandable = HashSet::new();
    for (id, node) in &mut update.nodes {
        if node.role() == accesskit::Role::ComboBox {
            node.set_expanded(egui::ComboBox::is_open(ctx, widget_id(*id)));
        }
        if node.is_expanded().is_some() && !blocked.contains(id) {
            expandable.insert(*id);
        }
    }
    expandable
}

/// The egui id behind a node.
fn widget_id(id: accesskit::NodeId) -> egui::Id {
    // SAFETY: node ids are the values of egui `Id`s, which are hashes already;
    // the function is only "unsafe" about their spread.
    #[allow(unsafe_code)]
    unsafe {
        egui::Id::from_high_entropy_bits(id.0)
    }
}

/// The widget behind a node.
fn response(ctx: &egui::Context, id: accesskit::NodeId) -> Option<egui::Response> {
    if id.0 == 0 {
        return None;
    }
    ctx.read_response(widget_id(id))
}

/// Cuts every node down to the part of its widget that can be pointed at, so
/// that rows scrolled out of sight do not answer a hit test over what is there.
fn clip(ctx: &egui::Context, update: &mut accesskit::TreeUpdate) {
    for (id, node) in &mut update.nodes {
        if node.bounds().is_none() {
            continue;
        }
        let Some(r) = response(ctx, *id) else {
            continue;
        };
        let seen = r.interact_rect;
        if seen.is_positive() {
            node.set_bounds(bounds(seen));
        } else {
            node.clear_bounds();
        }
    }
}

fn bounds(r: egui::Rect) -> accesskit::Rect {
    accesskit::Rect {
        x0: r.min.x.into(),
        y0: r.min.y.into(),
        x1: r.max.x.into(),
        y1: r.max.y.into(),
    }
}

/// Where a node's widget is laid out, scrolled into sight or not.
#[derive(Clone, Copy)]
struct Place {
    at: accesskit::Rect,
    layer: Option<egui::LayerId>,
}

fn places(
    ctx: &egui::Context,
    update: &accesskit::TreeUpdate,
) -> HashMap<accesskit::NodeId, Place> {
    update
        .nodes
        .iter()
        .filter_map(|(id, node)| {
            let widget = response(ctx, *id);
            let layer = widget.as_ref().map(|r| r.layer_id);
            let at = match widget {
                Some(r) if r.rect.is_positive() => bounds(r.rect),
                _ => node.bounds()?,
            };
            Some((*id, Place { at, layer }))
        })
        .collect()
}

/// What a field is called when nothing names it; `None` for other nodes.
fn kind_word(role: accesskit::Role) -> Option<&'static str> {
    use accesskit::Role;
    Some(match role {
        Role::TextInput | Role::MultilineTextInput => "Text field",
        Role::SpinButton | Role::Slider => "Number",
        Role::ComboBox => "List",
        Role::CheckBox => "Tick box",
        Role::RadioButton => "Choice",
        Role::ScrollBar => "Scroll bar",
        Role::ColorWell => "Color",
        _ => return None,
    })
}

/// Names the fields and scroll bars that have none: a field after its label,
/// else after its hint text, else after what kind of thing it is.
fn name_fields(update: &mut accesskit::TreeUpdate, places: &HashMap<accesskit::NodeId, Place>) {
    use accesskit::Role;
    // Two controls egui draws itself and says nothing about: the title bar of a
    // window, and the triangle that folds a section away.
    for (_, node) in &mut update.nodes {
        if node.role() == Role::Unknown
            && node.supports_action(accesskit::Action::Click)
            && node.label().is_none()
        {
            if let Some(at) = node.bounds() {
                if at.x1 - at.x0 > 4.0 * (at.y1 - at.y0) {
                    node.set_role(Role::TitleBar);
                    node.set_label("Window title bar");
                } else {
                    node.set_role(Role::DisclosureTriangle);
                    node.set_label("Expand or collapse");
                }
            }
        }
    }

    let mut names = label_names(&update.nodes, places);
    share_colour_names(&update.nodes, &mut names);
    for (id, node) in &mut update.nodes {
        let Some(kind) = kind_word(node.role()) else {
            continue;
        };
        if unnamed(node) {
            let name = names
                .remove(id)
                .unwrap_or_else(|| hint(node).unwrap_or(kind).to_string());
            node.set_label(name);
        }
    }
}

/// Whether a field still wants a name. egui calls every colour button "Color".
fn unnamed(node: &accesskit::Node) -> bool {
    let own = node.label().is_some_and(|l| {
        !l.trim().is_empty() && !(node.role() == accesskit::Role::ColorWell && l == "Color")
    });
    !own && node.labelled_by().is_empty()
}

/// The hint text; an empty one is no name.
fn hint(node: &accesskit::Node) -> Option<&str> {
    node.placeholder().filter(|p| !p.trim().is_empty())
}

/// Colour buttons in a row share one label, which only the first may be near.
/// Buttons left with the same name are told apart by number.
fn share_colour_names(
    nodes: &[(accesskit::NodeId, accesskit::Node)],
    names: &mut HashMap<accesskit::NodeId, String>,
) {
    let wells: HashSet<accesskit::NodeId> = nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::ColorWell)
        .map(|(id, _)| *id)
        .collect();
    for (_, node) in nodes {
        let mut last: Option<String> = None;
        for child in node.children().iter().filter(|c| wells.contains(c)) {
            match (names.get(child), &last) {
                (Some(name), _) => last = Some(name.clone()),
                (None, Some(name)) => {
                    names.insert(*child, name.clone());
                }
                (None, None) => {}
            }
        }
    }
    let mut total: HashMap<String, usize> = HashMap::new();
    for name in wells.iter().filter_map(|id| names.get(id)) {
        *total.entry(name.clone()).or_default() += 1;
    }
    let mut seen: HashMap<String, usize> = HashMap::new();
    for id in in_reading_order(nodes) {
        if let Some(name) = names.get_mut(&id).filter(|_| wells.contains(&id)) {
            if total.get(name).is_some_and(|n| *n > 1) {
                let number = seen.entry(name.clone()).or_default();
                *number += 1;
                *name = format!("{name} {number}");
            }
        }
    }
}

/// The nodes as the tree has them, first to last. The update lists them in no
/// particular order, which would number the buttons differently every frame.
fn in_reading_order(nodes: &[(accesskit::NodeId, accesskit::Node)]) -> Vec<accesskit::NodeId> {
    let by_id: HashMap<accesskit::NodeId, &accesskit::Node> =
        nodes.iter().map(|(id, node)| (*id, node)).collect();
    let inner: HashSet<accesskit::NodeId> = nodes
        .iter()
        .flat_map(|(_, node)| node.children().iter().copied())
        .collect();
    let mut todo: Vec<accesskit::NodeId> = nodes
        .iter()
        .map(|(id, _)| *id)
        .filter(|id| !inner.contains(id))
        .collect();
    let mut order = Vec::new();
    while let Some(id) = todo.pop() {
        order.push(id);
        if let Some(node) = by_id.get(&id) {
            todo.extend(node.children().iter().rev());
        }
    }
    order
}

/// The names that labels give to fields. A label of a nearer scope of the
/// layout beats one of a wider scope, whatever their distance on screen.
fn label_names(
    nodes: &[(accesskit::NodeId, accesskit::Node)],
    places: &HashMap<accesskit::NodeId, Place>,
) -> HashMap<accesskit::NodeId, String> {
    use accesskit::Role;
    let mut parent = HashMap::new();
    let mut children = HashMap::new();
    for (id, node) in nodes {
        children.insert(*id, node.children().len());
        for child in node.children() {
            parent.insert(*child, *id);
        }
    }
    let labels: Vec<(accesskit::NodeId, Place, &str)> = nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::Label)
        .filter_map(|(id, n)| Some((*id, *places.get(id)?, n.value().or_else(|| n.label())?)))
        .filter(|(_, _, text)| !text.trim().is_empty())
        .collect();
    // What could own a label, so that it is not taken from under them.
    let controls: Vec<(accesskit::NodeId, Role, Place)> = nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::Button || kind_word(n.role()).is_some())
        .filter_map(|(id, n)| Some((*id, n.role(), *places.get(id)?)))
        .collect();

    let mut names = HashMap::new();
    for (id, node) in nodes {
        let role = node.role();
        if kind_word(role).is_none() || role == Role::ScrollBar || !unnamed(node) {
            continue;
        }
        let Some(&Place { at, layer }) = places.get(id) else {
            continue;
        };
        // How many scopes out each ancestor is. A scope that only wraps one
        // thing (a sized cell, say) does not count.
        let mut scopes = HashMap::new();
        let (mut up, mut out) = (*id, 0);
        while let Some(&above) = parent.get(&up) {
            scopes.insert(above, out);
            if children.get(&above).is_some_and(|n| *n > 1) {
                out += 1;
            }
            up = above;
        }
        // Whether another control is in the gap. Fields of one kind side by
        // side in one scope share their label.
        let taken = |gap: &dyn Fn(accesskit::Rect) -> bool| {
            controls.iter().any(|(other, r, place)| {
                other != id
                    && place.layer == layer
                    && !(*r == role && parent.get(other) == parent.get(id))
                    && gap(place.at)
            })
        };
        let mid = (at.y0 + at.y1) / 2.0;
        // (scopes out, which side, distance, text); the least wins.
        let best = labels
            .iter()
            .filter(|(_, place, _)| place.layer == layer)
            .filter_map(|(label, place, text)| {
                let l = place.at;
                let mut up = *label;
                let scope = loop {
                    up = *parent.get(&up)?;
                    if let Some(&scope) = scopes.get(&up) {
                        break scope;
                    }
                };
                let row = l.y0 <= mid && mid <= l.y1;
                if row && l.x1 <= at.x0 + 2.0 {
                    let between = |c: accesskit::Rect| {
                        c.y0 <= mid && mid <= c.y1 && c.x0 >= l.x1 - 2.0 && c.x1 <= at.x0 + 2.0
                    };
                    (!taken(&between)).then_some((scope, 0, at.x0 - l.x1, *text))
                } else if role == Role::ColorWell && scope == 0 && row && l.x0 >= at.x1 - 2.0 {
                    // A swatch is followed by its label.
                    Some((scope, 1, l.x0 - at.x1, *text))
                } else if l.y1 <= at.y0 + 2.0 && at.y0 - l.y1 < 40.0 && l.x0 < at.x1 && at.x0 < l.x1
                {
                    let between = |c: accesskit::Rect| {
                        c.y0 >= l.y1 - 2.0 && c.y1 <= at.y0 + 2.0 && c.x0 < at.x1 && at.x0 < c.x1
                    };
                    (!taken(&between)).then_some((scope, 2, at.y0 - l.y1, *text))
                } else {
                    None
                }
            })
            .min_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2)));
        let Some((scope, _, _, text)) = best else {
            continue;
        };
        // A hint text is the developer's own naming: only a label close by in
        // the layout overrules it.
        if scope >= 2 && hint(node).is_some() {
            continue;
        }
        let lower = text.to_lowercase();
        let name = if role != Role::ColorWell || lower.contains("colour") || lower.contains("color")
        {
            text.to_string()
        } else {
            format!("{} colour", text.trim_end_matches(':'))
        };
        names.insert(*id, name);
    }
    names
}

/// The layer a node's widgets are drawn on.
fn layer_of(
    ctx: &egui::Context,
    nodes: &[(accesskit::NodeId, accesskit::Node)],
    index: &HashMap<accesskit::NodeId, usize>,
    top: accesskit::NodeId,
) -> Option<egui::LayerId> {
    let mut todo = vec![top];
    while let Some(id) = todo.pop() {
        if let Some(r) = response(ctx, id) {
            return Some(r.layer_id);
        }
        if let Some(i) = index.get(&id) {
            todo.extend(nodes[*i].1.children().iter().rev());
        }
    }
    None
}

/// Lifts every window, menu and pop-up out of the panel that opened it (egui
/// nests them there, under whatever is drawn after that panel), puts them on
/// top in the order they are stacked, and disables what a modal dialog covers.
/// Returns the disabled nodes.
fn stack(ctx: &egui::Context, update: &mut accesskit::TreeUpdate) -> HashSet<accesskit::NodeId> {
    let mut blocked = HashSet::new();
    let Some(root) = update.tree.as_ref().map(|t| t.root) else {
        return blocked;
    };
    let index: HashMap<accesskit::NodeId, usize> = update
        .nodes
        .iter()
        .enumerate()
        .map(|(i, (id, _))| (*id, i))
        .collect();
    let Some(&root_at) = index.get(&root) else {
        return blocked;
    };
    let (order, modal) = ctx.memory(|m| {
        let order: Vec<egui::LayerId> = m.layer_ids().collect();
        (order, m.top_modal_layer())
    });
    let rank = |layer: egui::LayerId| {
        let at = order.iter().position(|x| *x == layer).unwrap_or(0);
        (layer.order, at)
    };
    let base = (egui::Order::Background, 0);

    // Subtrees that lie above their parent, with their rank.
    let mut lifted = Vec::new();
    let mut kept = Vec::new();
    let mut todo = vec![(root, base)];
    while let Some((id, below)) = todo.pop() {
        let Some(&i) = index.get(&id) else {
            continue;
        };
        let mut stay = Vec::new();
        for child in update.nodes[i].1.children().to_vec() {
            let own = layer_of(ctx, &update.nodes, &index, child).map(rank);
            match own {
                Some(r) if r.0 > below.0 || (r.0 == below.0 && r.1 > below.1 && below != base) => {
                    lifted.push((r, child));
                    todo.push((child, r));
                }
                _ => {
                    stay.push(child);
                    todo.push((child, below));
                }
            }
        }
        if id == root {
            kept = stay;
        } else if stay.len() != update.nodes[i].1.children().len() {
            update.nodes[i].1.set_children(stay);
        }
    }
    lifted.sort_by_key(|c| c.0);

    if let Some(modal) = modal.map(rank) {
        let mut covered = kept.clone();
        covered.extend(lifted.iter().filter(|c| c.0 < modal).map(|c| c.1));
        while let Some(id) = covered.pop() {
            if let Some(&i) = index.get(&id) {
                let node = &mut update.nodes[i].1;
                node.set_disabled();
                covered.extend(node.children().iter());
                blocked.insert(id);
            }
        }
        for (_, id) in lifted.iter().filter(|c| c.0 == modal) {
            if let Some(&i) = index.get(id) {
                update.nodes[i].1.set_modal();
            }
        }
    }
    let top = modal.map(|m| {
        lifted
            .iter()
            .filter(|c| c.0 == rank(m))
            .map(|c| c.1)
            .collect::<HashSet<_>>()
    });
    kept.extend(lifted.into_iter().map(|c| c.1));
    update.nodes[root_at].1.set_children(kept);
    enclose(ctx, update, &index, root, &top.unwrap_or_default());
    blocked
}

/// Gives every node without a rectangle one that holds all that is in it, and
/// the modal dialog the whole window: with its backdrop it covers all of it, so
/// that nothing behind can be found at any point. A dialog is named after its
/// first line of text.
fn enclose(
    ctx: &egui::Context,
    update: &mut accesskit::TreeUpdate,
    index: &HashMap<accesskit::NodeId, usize>,
    root: accesskit::NodeId,
    modal: &HashSet<accesskit::NodeId>,
) {
    // Parents before their children, so that the reverse does children first.
    let mut order = vec![root];
    let mut next = 0;
    while next < order.len() {
        if let Some(&i) = index.get(&order[next]) {
            order.extend_from_slice(update.nodes[i].1.children());
        }
        next += 1;
    }
    let screen = ctx.content_rect();
    for id in order.into_iter().rev() {
        let Some(&i) = index.get(&id) else {
            continue;
        };
        if modal.contains(&id) {
            update.nodes[i].1.set_bounds(bounds(screen));
        } else if update.nodes[i].1.bounds().is_none() {
            let around = update.nodes[i]
                .1
                .children()
                .iter()
                .filter_map(|c| update.nodes[*index.get(c)?].1.bounds())
                .reduce(|a, b| a.union(b));
            if let Some(around) = around {
                update.nodes[i].1.set_bounds(around);
            }
        }
        let node = &update.nodes[i].1;
        if node.role() == accesskit::Role::Dialog && node.label().is_none() {
            if let Some(name) = first_text(update, index, id) {
                update.nodes[i].1.set_label(name);
            }
        }
    }
}

/// The first line of text under a node, in reading order.
fn first_text(
    update: &accesskit::TreeUpdate,
    index: &HashMap<accesskit::NodeId, usize>,
    top: accesskit::NodeId,
) -> Option<String> {
    let mut todo = vec![top];
    while let Some(id) = todo.pop() {
        let node = &update.nodes[*index.get(&id)?].1;
        if node.role() == accesskit::Role::Label {
            if let Some(text) = node.value().or_else(|| node.label()) {
                if !text.trim().is_empty() {
                    return Some(text.to_string());
                }
            }
        }
        todo.extend(node.children().iter().rev());
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    use accesskit::{Node, NodeId, Rect, Role};

    fn button(x: f32, pressed: bool) -> Event {
        Event::PointerButton {
            pos: Pos2::new(x, 0.0),
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }
    fn at(x: f32) -> Event {
        Event::PointerMoved(Pos2::new(x, 0.0))
    }

    #[test]
    fn a_coalesced_drag_is_cut_after_the_press_and_before_the_release() {
        let events = [
            at(0.0),
            button(0.0, true),
            at(50.0),
            at(90.0),
            button(90.0, false),
        ];
        let mut down = None;
        let first = cut(&mut down, &events);
        assert_eq!(first, 2);
        let second = cut(&mut down, &events[first..]);
        assert_eq!(second, 2);
        assert_eq!(cut(&mut down, &events[first + second..]), 1);
        assert_eq!(down, None);
    }

    #[test]
    fn a_click_is_left_whole() {
        let events = [at(0.0), button(0.0, true), at(2.0), button(2.0, false)];
        let mut down = None;
        assert_eq!(cut(&mut down, &events), events.len());
        assert_eq!(down, None);
    }

    /// Names the fields of a tree built by hand: (id, parent, node, x, y,
    /// layer). Every node is 50 wide and 20 high, and has no bounds, as if
    /// scrolled out of sight: only the layout says where it is.
    fn named(rows: Vec<(u64, u64, Node, f64, f64, &str)>) -> Vec<String> {
        let mut nodes = vec![(NodeId(0), Node::new(Role::Window))];
        let mut places = HashMap::new();
        for (id, parent, node, x, y, layer) in rows {
            for above in nodes.iter_mut().filter(|n| n.0 == NodeId(parent)) {
                above.1.push_child(NodeId(id));
            }
            let at = Rect::new(x, y, x + 50.0, y + 20.0);
            let layer = Some(egui::LayerId::new(
                egui::Order::Middle,
                egui::Id::unique(layer),
            ));
            places.insert(NodeId(id), Place { at, layer });
            nodes.push((NodeId(id), node));
        }
        let mut update = accesskit::TreeUpdate {
            nodes,
            tree: None,
            tree_id: accesskit::TreeId::ROOT,
            focus: NodeId(0),
        };
        name_fields(&mut update, &places);
        update
            .nodes
            .iter()
            .filter(|(_, n)| kind_word(n.role()).is_some())
            .map(|(_, n)| n.label().unwrap_or_default().to_string())
            .collect()
    }

    fn scope() -> Node {
        Node::new(Role::GenericContainer)
    }
    fn label(text: &str) -> Node {
        let mut node = Node::new(Role::Label);
        node.set_value(text);
        node
    }
    fn field() -> Node {
        Node::new(Role::TextInput)
    }
    fn hinted(hint: &str) -> Node {
        let mut node = field();
        node.set_placeholder(hint);
        node
    }

    #[test]
    fn a_label_to_the_left_or_above_names_the_field() {
        let got = named(vec![
            (1, 0, label("Left"), 0.0, 0.0, "a"),
            (2, 0, field(), 60.0, 0.0, "a"),
            (3, 0, label("Above"), 0.0, 100.0, "a"),
            (4, 0, field(), 0.0, 125.0, "a"),
        ]);
        assert_eq!(got, ["Left", "Above"]);
    }

    #[test]
    fn a_nearer_label_of_another_scope_does_not_win() {
        let got = named(vec![
            (1, 0, scope(), 0.0, 0.0, "a"),
            (2, 1, label("Own"), 0.0, 0.0, "a"),
            (3, 1, field(), 200.0, 0.0, "a"),
            (4, 0, scope(), 0.0, 0.0, "a"),
            (5, 4, label("Title"), 100.0, 0.0, "a"),
        ]);
        assert_eq!(got, ["Own"]);
    }

    #[test]
    fn a_hint_beats_a_far_label_of_another_pane() {
        let got = named(vec![
            (1, 0, scope(), 0.0, 0.0, "a"),
            (2, 1, label("Shear planes"), 0.0, 0.0, "a"),
            (3, 0, scope(), 0.0, 0.0, "a"),
            (4, 3, scope(), 0.0, 0.0, "a"),
            (5, 4, hinted("Filter"), 500.0, 0.0, "a"),
            (6, 4, label("in the row"), 0.0, 300.0, "a"),
            (7, 3, label("in the pane"), 0.0, 300.0, "a"),
        ]);
        assert_eq!(got, ["Filter"]);
    }

    #[test]
    fn an_empty_hint_is_no_name() {
        let got = named(vec![(1, 0, hinted(""), 0.0, 0.0, "a")]);
        assert_eq!(got, ["Text field"]);
    }

    #[test]
    fn a_wrapper_around_the_field_alone_is_not_a_scope() {
        let got = named(vec![
            (1, 0, scope(), 0.0, 0.0, "a"),
            (2, 1, label("Path"), 0.0, 0.0, "a"),
            (3, 1, scope(), 60.0, 0.0, "a"),
            (4, 3, scope(), 60.0, 0.0, "a"),
            (5, 4, hinted("empty: search"), 60.0, 0.0, "a"),
        ]);
        assert_eq!(got, ["Path"]);
    }

    #[test]
    fn a_label_of_another_layer_never_counts() {
        let got = named(vec![
            (1, 0, label("Title"), 0.0, 0.0, "below"),
            (2, 0, field(), 60.0, 0.0, "a"),
        ]);
        assert_eq!(got, ["Text field"]);
    }

    #[test]
    fn a_control_in_between_takes_the_label() {
        let got = named(vec![
            (1, 0, label("Name"), 0.0, 0.0, "a"),
            (2, 0, Node::new(Role::Button), 60.0, 0.0, "a"),
            (3, 0, field(), 120.0, 0.0, "a"),
            (4, 0, label("Over"), 0.0, 100.0, "a"),
            (5, 0, Node::new(Role::Button), 0.0, 122.0, "a"),
            (6, 0, field(), 0.0, 144.0, "a"),
        ]);
        assert_eq!(got, ["Text field", "Text field"]);
    }

    #[test]
    fn like_fields_side_by_side_share_a_label() {
        let got = named(vec![
            (1, 0, label("Offset"), 0.0, 0.0, "a"),
            (2, 0, field(), 60.0, 0.0, "a"),
            (3, 0, field(), 120.0, 0.0, "a"),
        ]);
        assert_eq!(got, ["Offset", "Offset"]);
    }

    #[test]
    fn colour_buttons_are_named_and_told_apart() {
        let well = || {
            let mut node = Node::new(Role::ColorWell);
            node.set_label("Color");
            node
        };
        let got = named(vec![
            // A swatch followed by its label.
            (1, 0, scope(), 0.0, 0.0, "a"),
            (2, 1, well(), 0.0, 0.0, "a"),
            (3, 1, label("Background"), 60.0, 0.0, "a"),
            // A palette under one label, wider than the label.
            (4, 0, label("Palette"), 0.0, 100.0, "a"),
            (5, 0, scope(), 0.0, 125.0, "a"),
            (6, 5, well(), 0.0, 125.0, "a"),
            (7, 5, well(), 60.0, 125.0, "a"),
        ]);
        assert_eq!(
            got,
            ["Background colour", "Palette colour 1", "Palette colour 2"]
        );
    }

    #[test]
    fn numbers_follow_the_tree_not_the_update() {
        let child = |id: u64| NodeId(id);
        let mut root = Node::new(Role::Window);
        root.set_children(vec![child(1), child(2)]);
        let nodes = vec![(child(2), field()), (child(1), field()), (child(0), root)];
        assert_eq!(in_reading_order(&nodes), [child(0), child(1), child(2)]);
    }

    #[test]
    fn expand_and_collapse_become_clicks_only_where_they_apply() {
        let request = |action, node| {
            Event::AccessKitActionRequest(accesskit::ActionRequest {
                action,
                target_tree: accesskit::TreeId::ROOT,
                target_node: NodeId(node),
                data: None,
            })
        };
        let mut events = [
            request(accesskit::Action::Expand, 1),
            request(accesskit::Action::Collapse, 1),
            request(accesskit::Action::Expand, 2),
        ];
        unfold(&mut events, &HashSet::from([NodeId(1)]));
        assert_eq!(
            events,
            [
                request(accesskit::Action::Click, 1),
                request(accesskit::Action::Click, 1),
                request(accesskit::Action::Expand, 2),
            ]
        );
    }
}
