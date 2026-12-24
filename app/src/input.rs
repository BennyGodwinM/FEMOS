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
            clip(ctx, update);
            name_fields(update);
            self.blocked = stack(ctx, update);
        }
    }
}

/// The widget behind a node.
fn response(ctx: &egui::Context, id: accesskit::NodeId) -> Option<egui::Response> {
    if id.0 == 0 {
        return None;
    }
    // SAFETY: node ids are the values of egui `Id`s, which are hashes already;
    // the function is only "unsafe" about their spread.
    #[allow(unsafe_code)]
    let widget = unsafe { egui::Id::from_high_entropy_bits(id.0) };
    ctx.read_response(widget)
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
            node.set_bounds(accesskit::Rect {
                x0: seen.min.x.into(),
                y0: seen.min.y.into(),
                x1: seen.max.x.into(),
                y1: seen.max.y.into(),
            });
        } else {
            node.clear_bounds();
        }
    }
}

/// Names the fields and scroll bars that have none: a field after the label to
/// its left or above it, as it reads on screen.
fn name_fields(update: &mut accesskit::TreeUpdate) {
    use accesskit::Role;
    let labels: Vec<(accesskit::Rect, String)> = update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::Label)
        .filter_map(|(_, n)| Some((n.bounds()?, n.value().or_else(|| n.label())?.to_string())))
        .filter(|(_, text)| !text.trim().is_empty())
        .collect();
    for (_, node) in &mut update.nodes {
        // Two controls egui draws itself and says nothing about: the title bar
        // of a window, and the triangle that folds a section away.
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
        let kind = match node.role() {
            Role::TextInput | Role::MultilineTextInput => "Text field",
            Role::SpinButton | Role::Slider => "Number",
            Role::ComboBox => "List",
            Role::CheckBox => "Tick box",
            Role::RadioButton => "Choice",
            Role::ScrollBar => "Scroll bar",
            _ => continue,
        };
        if node.label().is_some_and(|l| !l.trim().is_empty()) || !node.labelled_by().is_empty() {
            continue;
        }
        let near = node.bounds().and_then(|at| {
            let mid = (at.y0 + at.y1) / 2.0;
            let left = labels
                .iter()
                .filter(|(l, _)| l.y0 <= mid && mid <= l.y1 && l.x1 <= at.x0 + 2.0)
                .max_by(|a, b| a.0.x1.total_cmp(&b.0.x1));
            let above = || {
                labels
                    .iter()
                    .filter(|(l, _)| {
                        l.y1 <= at.y0 + 2.0 && at.y0 - l.y1 < 40.0 && l.x0 < at.x1 && at.x0 < l.x1
                    })
                    .max_by(|a, b| a.0.y1.total_cmp(&b.0.y1))
            };
            left.or_else(above).map(|x| x.1.clone())
        });
        let name = match near.filter(|_| node.role() != Role::ScrollBar) {
            Some(text) => text,
            None => node.placeholder().unwrap_or(kind).to_string(),
        };
        node.set_label(name);
    }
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
            update.nodes[i].1.set_bounds(accesskit::Rect {
                x0: screen.min.x.into(),
                y0: screen.min.y.into(),
                x1: screen.max.x.into(),
                y1: screen.max.y.into(),
            });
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
}
