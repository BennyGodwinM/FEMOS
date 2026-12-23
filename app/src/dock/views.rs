//! Several graphics views of one model: each with its own camera, display
//! options, hidden entities and result display; one selection between them.

use super::arrange::{SavedView, MOST_VIEWS};
use super::geom::{self, Metrics};
use super::look::Look;
use super::model::{Axis, Dock, Float, Group, Node, Size};
use super::{Drag, Hit, Moving};
use crate::commands::Command;
use crate::gfx::config::{DisplayMode, View as Orientation};
use crate::icons::{self, Icon};
use crate::post::Action as Post;
use crate::state::{AppState, View};
use crate::theme::rgb;
use crate::theme::space;
use crate::theme::stroke;
use crate::viewport::Viewport;
use eframe::egui::{self, pos2, vec2, Rect, Sense, Stroke};
use glam::Quat;
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tile {
    Horizontal,
    Vertical,
    Cascade,
    Tabs,
}

/// Position of view `number` in the list of views.
fn index_of(s: &AppState, number: u32) -> Option<usize> {
    s.views.iter().position(|v| v.number == number)
}

fn active_index(s: &AppState) -> usize {
    s.active_view.min(s.views.len().saturating_sub(1))
}

pub fn active_number(s: &AppState) -> u32 {
    s.views.get(active_index(s)).map_or(1, |v| v.number)
}

/// Gives the settings the options of the active view, keeping the previous
/// one's with it. Safe to call at any time.
pub fn sync(s: &mut AppState) {
    let active = active_number(s);
    let owner = s.dock.owner;
    if owner == active {
        return;
    }
    let (mut select, mut rotate) = (false, false);
    if let Some(old) = index_of(s, owner) {
        let old = &mut s.views[old];
        old.look = Look::of(&s.settings.graphics.view);
        std::mem::swap(&mut old.hidden, &mut s.doc.hidden);
        // The View Select and Rotate windows move with the view they act on.
        select = std::mem::take(&mut old.viewport.view_select_open);
        rotate = std::mem::take(&mut old.viewport.rotate_open);
    }
    let i = active_index(s);
    if let Some(new) = s.views.get_mut(i) {
        new.look.swap(&mut s.settings.graphics.view);
        std::mem::swap(&mut new.hidden, &mut s.doc.hidden);
        new.viewport.view_select_open |= select;
        new.viewport.rotate_open |= rotate;
    }
    s.dock.owner = active;
}

/// Makes view `number` the one that receives commands.
pub fn activate(s: &mut AppState, number: u32) {
    if let Some(i) = index_of(s, number) {
        s.active_view = i;
        let dock = &mut s.settings.layout.arrangement.views;
        dock.activate(number);
        dock.raise(number);
        sync(s);
    }
}

pub fn next(s: &mut AppState) {
    if s.views.is_empty() {
        return;
    }
    let number = s.views[(active_index(s) + 1) % s.views.len()].number;
    activate(s, number);
}

/// Matches the arrangement to the views that exist.
pub fn reconcile(s: &mut AppState) {
    let dock = &mut s.settings.layout.arrangement.views;
    let numbers: BTreeSet<u32> = s.views.iter().map(|v| v.number).collect();
    let docked: BTreeSet<u32> = dock.items().into_iter().collect();
    if numbers != docked {
        let gone: Vec<u32> = docked.difference(&numbers).copied().collect();
        dock.remove(&gone);
        for n in numbers.difference(&docked) {
            let beside = dock.items().first().copied();
            match beside.and_then(|b| dock.group_mut(b)) {
                Some(g) => g.tabs.push(*n),
                None => dock.root = Some(Node::group(vec![*n])),
            }
        }
    }
    let active = active_number(s);
    let dock = &mut s.settings.layout.arrangement.views;
    if dock.group_of(active).and_then(Group::front) != Some(active) {
        dock.activate(active);
    }
}

pub fn new_view(s: &mut AppState) {
    if s.views.len() >= MOST_VIEWS {
        s.log
            .warn(format!("No more than {MOST_VIEWS} views can be open."));
        return;
    }
    sync(s);
    let number = s.views.iter().map(|v| v.number).max().unwrap_or(0) + 1;
    let look = Look::of(&s.settings.graphics.view);
    let mut viewport = Viewport::default();
    let mut display = None;
    if let Some(v) = s.views.get(active_index(s)) {
        viewport.restore_orientation(v.viewport.camera.orientation);
        display = Some(v.viewport.display.clone());
    }
    // The new view starts as a copy of the one it came from, still.
    if let Some(mut d) = display {
        d.animate = false;
        viewport.display = d;
    }
    let hidden = s.doc.hidden.clone();
    let beside = active_number(s);
    s.views.push(View {
        number,
        viewport,
        look,
        hidden,
    });
    let dock = &mut s.settings.layout.arrangement.views;
    match dock.group_mut(beside) {
        Some(g) => {
            g.tabs.push(number);
            g.activate(number);
        }
        None => reconcile(s),
    }
    activate(s, number);
    s.save_settings();
}

pub fn close(s: &mut AppState, number: u32) {
    if s.views.len() <= 1 {
        return;
    }
    let Some(i) = index_of(s, number) else { return };
    sync(s);
    let was_active = i == active_index(s);
    let keep = active_number(s);
    s.views.remove(i);
    s.settings.layout.arrangement.views.remove(&[number]);
    s.settings.layout.arrangement.saved.remove(&number);
    let next = if was_active {
        s.views[i.min(s.views.len() - 1)].number
    } else {
        keep
    };
    s.active_view = index_of(s, next).unwrap_or(0);
    sync(s);
    reconcile(s);
    s.save_settings();
}

/// The tree with the views side by side, stacked, cascaded or tabbed.
pub fn tiled(numbers: &[u32], how: Tile, active: u32, area: [f32; 2]) -> Dock<u32> {
    fn line(nodes: Vec<Node<u32>>, axis: Axis) -> Option<Node<u32>> {
        let n = nodes.len();
        nodes
            .into_iter()
            .enumerate()
            .rev()
            .fold(None, |rest, (i, node)| {
                Some(match rest {
                    None => node,
                    Some(rest) => Node::split(axis, Size::Ratio(1.0 / (n - i) as f32), node, rest),
                })
            })
    }
    let single = |n: &u32| Node::group(vec![*n]);
    match how {
        Tile::Tabs => {
            let mut g = Group::new(numbers.to_vec());
            g.activate(active);
            Dock::new(Some(Node::Group(g)))
        }
        Tile::Horizontal | Tile::Vertical => {
            // Horizontal tiles are wide: one above the other, as in FEMAP.
            let (along, across) = if how == Tile::Horizontal {
                (Axis::Column, Axis::Row)
            } else {
                (Axis::Row, Axis::Column)
            };
            // Four or more make a grid.
            let lines = if numbers.len() < 4 {
                numbers.len()
            } else {
                (numbers.len() as f32).sqrt().round() as usize
            };
            let lines = lines.max(1);
            let per = numbers.len().div_ceil(lines).max(1);
            let rows = numbers
                .chunks(per)
                .filter_map(|c| line(c.iter().map(single).collect(), across))
                .collect();
            Dock::new(line(rows, along))
        }
        Tile::Cascade => {
            let size = [area[0] * 0.65, area[1] * 0.65];
            let mut ordered: Vec<u32> = numbers.to_vec();
            ordered.sort_by_key(|n| *n == active);
            Dock {
                root: None,
                floats: ordered
                    .iter()
                    .enumerate()
                    .map(|(i, n)| Float {
                        group: Group::new(vec![*n]),
                        pos: [24.0 * i as f32 + 8.0, 24.0 * i as f32 + 8.0],
                        size,
                        home: None,
                    })
                    .collect(),
            }
        }
    }
}

pub fn tile(s: &mut AppState, how: Tile) {
    let numbers: Vec<u32> = s.views.iter().map(|v| v.number).collect();
    let area = s
        .dock
        .view_area
        .map_or([900.0, 600.0], |r| [r.width(), r.height()]);
    s.settings.layout.arrangement.views = tiled(&numbers, how, active_number(s), area);
    for v in &mut s.views {
        v.viewport.fit();
    }
    s.save_settings();
}

/// Writes each view's options and camera into the arrangement, to be saved.
pub fn capture(s: &mut AppState) {
    let active = active_number(s);
    let owner = s.dock.owner;
    let a = &mut s.settings.layout.arrangement;
    a.active_view = active;
    for v in &s.views {
        let look = if v.number == owner {
            Look::of(&s.settings.graphics.view)
        } else {
            v.look
        };
        a.saved.insert(
            v.number,
            SavedView {
                look,
                orientation: v.viewport.camera.orientation.to_array(),
            },
        );
    }
}

/// Makes the views the arrangement asks for, keeping the ones that exist.
pub fn restore(s: &mut AppState) {
    sync(s);
    let a = &s.settings.layout.arrangement;
    let mut numbers = a.views.items();
    numbers.sort_unstable();
    if numbers.is_empty() {
        numbers.push(1);
    }
    let saved = a.saved.clone();
    let active = a.active_view;
    // The settings give up their options before the views are rearranged.
    let owner = s.dock.owner;
    if let Some(i) = index_of(s, owner) {
        s.views[i].look = Look::of(&s.settings.graphics.view);
        std::mem::swap(&mut s.views[i].hidden, &mut s.doc.hidden);
    }
    let mut old = std::mem::take(&mut s.views);
    for number in numbers {
        let kept = old.iter().position(|v| v.number == number);
        let mut view = match kept {
            Some(i) => old.swap_remove(i),
            None => View {
                number,
                viewport: Viewport::default(),
                look: Look::of(&s.settings.graphics.view),
                hidden: BTreeSet::new(),
            },
        };
        if let Some(sv) = saved.get(&number) {
            view.look = sv.look;
            let q = Quat::from_array(sv.orientation);
            if q.length_squared() > 0.5 {
                view.viewport.restore_orientation(q.normalize());
            }
        }
        s.views.push(view);
    }
    s.active_view = index_of(s, active).unwrap_or(0);
    s.dock.owner = 0;
    sync(s);
    reconcile(s);
}

/// The two result switches of a view's own toolbar.
fn toolbar(ui: &mut egui::Ui, s: &AppState, i: usize, commands: &mut Vec<Command>) {
    let Some(view) = s.views.get(i) else { return };
    let owner = view.number == s.dock.owner;
    let mode = if owner {
        s.settings.graphics.view.display_mode
    } else {
        view.look.display_mode
    };
    let has_results = !s.doc.results.sets.is_empty();
    let items: [(Icon, Command, bool, bool); 8] = [
        (
            Icon::Wireframe,
            Command::RenderStyle(DisplayMode::Wireframe),
            mode == DisplayMode::Wireframe,
            true,
        ),
        (
            Icon::HiddenLine,
            Command::RenderStyle(DisplayMode::HiddenLine),
            mode == DisplayMode::HiddenLine,
            true,
        ),
        (
            Icon::Shaded,
            Command::RenderStyle(DisplayMode::Shaded),
            mode == DisplayMode::Shaded,
            true,
        ),
        (
            Icon::ShadedEdges,
            Command::RenderStyle(DisplayMode::ShadedEdges),
            mode == DisplayMode::ShadedEdges,
            true,
        ),
        (
            Icon::Deform,
            Command::Post(Post::ToggleDeform),
            view.viewport.display.deform,
            has_results,
        ),
        (
            Icon::Contour,
            Command::Post(Post::ToggleContour),
            view.viewport.display.contour,
            has_results,
        ),
        (
            Icon::ViewIso,
            Command::Orient(Orientation::Isometric),
            false,
            true,
        ),
        (Icon::Autoscale, Command::Autoscale, false, true),
    ];
    for (icon, cmd, on, enabled) in items {
        let label = format!("View {}: {}", view.number, cmd.label());
        let r = icons::tool_button(ui, icon, 14.0, &label, enabled, on);
        if r.on_hover_text(cmd.label()).clicked() {
            commands.push(Command::Window(super::Action::ActivateView(view.number)));
            commands.push(cmd);
        }
    }
}

/// Width of the per-view toolbar.
const TOOLS: f32 = 8.0 * 21.0;

struct Title {
    short: String,
}

fn title(s: &AppState) -> Title {
    let title = if s.doc.model.title.is_empty() {
        s.doc.file_name()
    } else {
        s.doc.model.title.clone()
    };
    let mut short: String = title.chars().take(24).collect();
    if short.len() < title.len() {
        short.push_str("...");
    }
    Title { short }
}

/// One group of views: the header with tabs and tools, and the front view.
fn group(
    ui: &mut egui::Ui,
    s: &mut AppState,
    tabs: &[u32],
    front: u32,
    floating: bool,
    commands: &mut Vec<Command>,
) {
    let p = s.palette();
    let Some(i) = index_of(s, front) else { return };
    let active = tabs.contains(&active_number(s));
    let rect = ui.max_rect();
    // A press anywhere in the group makes its view the active one, before the
    // view itself sees the press.
    let pressed = ui.input(|i| i.pointer.any_pressed());
    let here = pressed
        && ui
            .ctx()
            .pointer_interact_pos()
            .is_some_and(|at| rect.contains(at))
        && ui
            .ctx()
            .pointer_interact_pos()
            .and_then(|at| ui.ctx().layer_id_at(at))
            .is_none_or(|l| l == ui.layer_id());
    if here && front != active_number(s) {
        activate(s, front);
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    let title = title(s);
    let (header, caption) =
        ui.allocate_exact_size(vec2(rect.width(), 25.0), Sense::click_and_drag());
    caption.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::TitleBar, true, format!("View {front} caption"))
    });
    let fill = if active { p.caption_active } else { p.caption };
    ui.painter()
        .rect_filled(header, crate::theme::tokens::SQUARE, rgb(fill));
    let mut strip = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(
                header
                    .shrink2(vec2(2.0, 0.0))
                    .with_min_y(header.top() + 2.0),
            )
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    strip.set_clip_rect(header.intersect(ui.clip_rect()));
    strip.spacing_mut().item_spacing.x = 1.0;
    let mut tab_rects = Vec::with_capacity(tabs.len());
    let mut picked = None;
    let room = (header.width() - TOOLS - 60.0).max(60.0);
    let long = room / tabs.len().max(1) as f32 > 150.0;
    for &n in tabs {
        let label = if long {
            format!("{n} - {}", title.short)
        } else {
            format!("View {n}")
        };
        let on = n == front;
        let r = crate::panes::chrome::tab(&mut strip, &p, Icon::View, &label, on, false);
        if r.clicked() {
            picked = Some(n);
        }
        if r.drag_started_by(egui::PointerButton::Primary) {
            start_drag(&mut s.dock.drag, &strip, n);
            picked = Some(n);
        }
        tab_rects.push((n, r.rect));
    }
    strip.add_space(space::XS);
    if icons::small_button(&mut strip, Icon::NewView, "New View")
        .on_hover_text("New View")
        .clicked()
    {
        commands.push(Command::Window(super::Action::ActivateView(front)));
        commands.push(Command::NewView);
    }
    // The view's own tools at the right end of the header.
    let right = header.right_top() + vec2(-2.0, 2.0);
    let tools = Rect::from_min_max(
        pos2(
            (right.x - TOOLS - 22.0).max(strip.min_rect().right() + 4.0),
            right.y,
        ),
        pos2(right.x, header.bottom()),
    );
    let mut bar = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(tools)
            .id_salt("view-tools")
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    bar.set_clip_rect(tools.intersect(ui.clip_rect()));
    let radius = crate::theme::radii(bar.ctx()).sm;
    bar.painter().rect_filled(tools, radius, rgb(p.toolbar));
    bar.spacing_mut().item_spacing.x = 0.0;
    if s.views.len() > 1
        && icons::small_button(&mut bar, Icon::Close, &format!("Close View {front}"))
            .on_hover_text("Close View")
            .clicked()
    {
        commands.push(Command::Window(super::Action::ActivateView(front)));
        commands.push(Command::CloseView);
    }
    bar.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        toolbar(ui, s, i, commands);
    });
    if caption.drag_started_by(egui::PointerButton::Primary) {
        start_drag(&mut s.dock.drag, ui, front);
    }
    s.dock.view_hits.push(Hit {
        anchor: front,
        rect,
        caption: header,
        tabs: tab_rects,
        floating,
    });
    if let Some(n) = picked {
        activate(s, n);
    }

    let Some(i) = index_of(s, front) else { return };
    let body = ui.available_rect_before_wrap();
    let is_active = front == active_number(s);
    if is_active {
        // Where scripts' pictures of the graphics window are cut from.
        s.script.view_rect = Some(body);
    }
    let theme = s.theme();
    let view = &mut s.views[i];
    // An inactive view borrows the settings for as long as it is drawn.
    let borrowed = front != s.dock.owner;
    if borrowed {
        view.look.swap(&mut s.settings.graphics.view);
        std::mem::swap(&mut view.hidden, &mut s.doc.hidden);
    }
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(body)
            .scope_id(egui::Id::unique(("graphics-view", front))),
    );
    child.set_clip_rect(body.intersect(ui.clip_rect()));
    let picked = view.viewport.ui(
        &mut child,
        &mut s.doc,
        &mut s.settings.graphics,
        theme,
        &s.settings.post,
        &p,
        &mut s.log,
    );
    if borrowed {
        view.look.swap(&mut s.settings.graphics.view);
        std::mem::swap(&mut view.hidden, &mut s.doc.hidden);
    }
    if let Some(r) = picked {
        s.tree.reveal(&s.doc, r);
    }
    if active && s.views.len() > 1 {
        ui.painter().rect_stroke(
            rect,
            0.0,
            Stroke::new(stroke::THIN, rgb(p.accent)),
            egui::StrokeKind::Inside,
        );
    }
}

fn start_drag(drag: &mut Option<Drag>, ui: &egui::Ui, number: u32) {
    let from = ui
        .input(|i| i.pointer.press_origin().or(i.pointer.latest_pos()))
        .unwrap_or_default();
    *drag = Some(Drag {
        moving: Moving::View(number),
        from,
        live: false,
        grab: None,
        staged: None,
    });
}

/// A cascaded view window: its tabs, the front one, position and size.
type Cascaded = (Vec<u32>, u32, [f32; 2], [f32; 2]);

/// Draws the views into `area`.
pub fn show(ui: &mut egui::Ui, s: &mut AppState, area: Rect, commands: &mut Vec<Command>) {
    reconcile(s);
    sync(s);
    s.dock.view_area = Some(area);
    s.dock.view_hits.clear();
    let p = s.palette();
    let c = &s.settings.chrome;
    let metrics = Metrics {
        gap: c.splitter_width,
        group_min: vec2(140.0, 100.0),
        center_min: vec2(c.center_min_width, c.center_min_height),
    };
    let placed = match &s.settings.layout.arrangement.views.root {
        Some(root) => geom::compute(root, area, &metrics, &|g| g.front()),
        None => Default::default(),
    };
    let tabs_of = |s: &AppState, n: u32| -> Vec<u32> {
        s.settings
            .layout
            .arrangement
            .views
            .group_of(n)
            .map_or_else(|| vec![n], |g| g.tabs.clone())
    };
    ui.painter()
        .rect_filled(area, crate::theme::tokens::SQUARE, rgb(p.tab_strip));
    for (front, rect) in &placed.groups {
        let tabs = tabs_of(s, *front);
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(*rect)
                .scope_id(egui::Id::unique(("view-group", *front))),
        );
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        group(&mut child, s, &tabs, *front, false, commands);
    }
    if let Some(size) = super::ui::splitters(ui, s, "view-split", &placed.splitters) {
        let (path, size) = size;
        s.settings.layout.arrangement.views.set_split(&path, size);
    }
    // Cascaded views, above the tree.
    let floats: Vec<Cascaded> = s
        .settings
        .layout
        .arrangement
        .views
        .floats
        .iter()
        .filter_map(|f| Some((f.group.tabs.clone(), f.group.front()?, f.pos, f.size)))
        .collect();
    for (tabs, front, pos, size) in floats {
        let rect = geom::keep_inside(pos, size, area, vec2(220.0, 160.0));
        // Painted in the window's own layer, so the order of the list is the
        // order on the screen and the 3D drawing clips as it should.
        ui.painter().rect_filled(
            rect.expand(1.0),
            crate::theme::radii(ui.ctx()).sm,
            rgb(p.splitter),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .scope_id(egui::Id::unique(("view-float", front))),
        );
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        group(&mut child, s, &tabs, front, true, commands);
        if let Some(size) = super::ui::resize_handles(ui, ("view-size", front), rect) {
            if let Some(i) = s.settings.layout.arrangement.views.float_of(front) {
                s.settings.layout.arrangement.views.floats[i].size = size;
                s.views.iter_mut().for_each(|v| v.viewport.redraw());
            }
        }
    }
    sync(s);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::dispatch;
    use crate::entity::{EntityRef, Kind};
    use crate::gfx::config::ViewItem;

    fn state() -> AppState {
        let mut s = AppState::new(crate::settings::Settings::default(), None);
        dispatch(&mut s, Command::OpenExample);
        s
    }

    #[test]
    fn views_have_their_own_camera_and_options_and_share_the_selection() {
        let mut s = state();
        dispatch(&mut s, Command::NewView);
        assert_eq!((s.views.len(), active_number(&s)), (2, 2));
        dispatch(&mut s, Command::Orient(Orientation::Top));
        dispatch(&mut s, Command::RenderStyle(DisplayMode::Wireframe));
        dispatch(&mut s, Command::ToggleView(ViewItem::Nodes));
        let nodes = s.settings.graphics.view.show_nodes;
        let node = EntityRef::new(Kind::Node, 1);
        s.doc.selection.set(node);
        s.doc.hidden.insert(EntityRef::new(Kind::Node, 2));

        activate(&mut s, 1);
        assert_ne!(
            s.settings.graphics.view.display_mode,
            DisplayMode::Wireframe
        );
        assert_ne!(s.settings.graphics.view.show_nodes, nodes);
        assert!(s.doc.hidden.is_empty(), "visibility belongs to the view");
        assert!(s.doc.selection.contains(node), "selection is shared");
        let q = |s: &AppState, i: usize| s.views[i].viewport.camera.orientation;
        assert!(q(&s, 0).angle_between(q(&s, 1)) > 0.1);

        activate(&mut s, 2);
        assert_eq!(
            s.settings.graphics.view.display_mode,
            DisplayMode::Wireframe
        );
        assert_eq!(s.doc.hidden.len(), 1);
        dispatch(&mut s, Command::CloseView);
        assert_eq!((s.views.len(), active_number(&s)), (1, 1));
        assert_eq!(s.settings.layout.arrangement.views.items(), [1]);
        assert!(s.doc.hidden.is_empty());
    }

    #[test]
    fn views_are_saved_and_come_back() {
        let mut s = state();
        dispatch(&mut s, Command::NewView);
        dispatch(&mut s, Command::Orient(Orientation::Top));
        dispatch(&mut s, Command::RenderStyle(DisplayMode::Wireframe));
        tile(&mut s, Tile::Vertical);
        activate(&mut s, 1);
        capture(&mut s);
        let text = serde_json::to_string(&s.settings).unwrap_or_default();
        let settings: crate::settings::Settings = serde_json::from_str(&text).unwrap_or_default();
        let mut back = AppState::new(settings, None);
        assert_eq!((back.views.len(), active_number(&back)), (2, 1));
        assert!(
            back.views[1]
                .viewport
                .camera
                .orientation
                .angle_between(s.views[1].viewport.camera.orientation)
                < 1e-3
        );
        activate(&mut back, 2);
        assert_eq!(
            back.settings.graphics.view.display_mode,
            DisplayMode::Wireframe
        );
        assert_eq!(back.settings.layout.arrangement.views.groups().len(), 2);
    }

    #[test]
    fn tiling_keeps_every_view() {
        for n in 1..=7u32 {
            let numbers: Vec<u32> = (1..=n).collect();
            for how in [Tile::Horizontal, Tile::Vertical, Tile::Cascade, Tile::Tabs] {
                let d = tiled(&numbers, how, 1, [800.0, 600.0]);
                let mut items = d.items();
                items.sort_unstable();
                assert_eq!(items, numbers, "{how:?} {n}");
                assert!(d.usable(0));
            }
        }
        let four = tiled(&[1, 2, 3, 4], Tile::Vertical, 1, [800.0, 600.0]);
        assert!(matches!(
            four.root,
            Some(Node::Split {
                axis: Axis::Row,
                ..
            })
        ));
        assert_eq!(four.groups().len(), 4);
    }
}
