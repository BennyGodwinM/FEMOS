//! Draws the panes: docked groups with caption bars and tabs, splitters, the
//! edge strips and fly-outs of auto-hidden panes, floating windows, and the
//! guides shown while something is dragged.

use super::geom::{self, Guide, Metrics, Splitter};
use super::model::{Axis, Dock, Item, Size, Target, What, Zone};
use super::{Drag, Flyout, Hit, Moving};
use crate::commands::Command;
use crate::panes::{self, chrome};
use crate::settings::Pane;
use crate::state::AppState;
use crate::theme::stroke;
use crate::theme::{rgb, Palette};
use eframe::egui::{
    self, pos2, vec2, CursorIcon, Id, LayerId, Order, PointerButton, Pos2, Rect, Sense, Stroke,
    UiBuilder, Vec2,
};

use super::arrange::DOCK_SIZE;

/// Smallest floating window.
const FLOAT_MIN: Vec2 = vec2(220.0, 140.0);
/// Size a pane takes when torn off.
const TORN: [f32; 2] = [340.0, 420.0];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Docked,
    Flyout,
    Floating,
    /// In an OS window of its own.
    Native,
}

/// The stable name of a floating group, whatever tab is in front.
fn key_of(tabs: &[Pane]) -> Option<Pane> {
    tabs.iter().copied().min()
}

pub fn show_pane(ui: &mut egui::Ui, s: &mut AppState, pane: Pane, commands: &mut Vec<Command>) {
    // F1 explains the pane under the pointer.
    if ui.rect_contains_pointer(ui.max_rect()) {
        s.tools.hovered = Some(pane);
    }
    match pane {
        Pane::ModelInfo => commands.extend(panes::model_info::show(ui, s)),
        Pane::EntityEditor => {
            panes::entity_editor::show(ui, s);
        }
        Pane::MeshingToolbox => commands.extend(panes::meshing_toolbox::show(ui, s)),
        Pane::PostProcessing => panes::postprocessing::show(ui, s),
        Pane::Messages => commands.extend(panes::messages::show(ui, s)),
        Pane::DataTable => commands.extend(panes::data_table::show(ui, s)),
        Pane::StrengthChecks => panes::strength::show(ui, s),
        Pane::Script => commands.extend(panes::script::show(ui, s)),
    }
}

/// The next pane in the arrangement becomes the current one (F6).
pub fn next_pane(s: &mut AppState) {
    let a = &s.settings.layout.arrangement;
    let order: Vec<Pane> = a
        .panes
        .items()
        .into_iter()
        .filter(|p| a.shows(*p))
        .collect();
    if order.is_empty() {
        return;
    }
    let at = s
        .dock
        .current
        .and_then(|c| order.iter().position(|p| *p == c))
        .map_or(0, |i| (i + 1) % order.len());
    let pane = order[at];
    s.settings.layout.arrangement.activate(pane);
    s.dock.current = Some(pane);
    s.dock.focus = Some(pane);
}

fn start_drag(s: &mut AppState, ctx: &egui::Context, what: What<Pane>) {
    let at = ctx
        .input(|i| i.pointer.press_origin().or(i.pointer.latest_pos()))
        .unwrap_or_default();
    // A floating group moved by its caption follows the pointer.
    let grab = match what {
        What::Group(p) => {
            let a = &s.settings.layout.arrangement;
            a.panes.float_of(p).map(|i| {
                let f = &a.panes.floats[i];
                let origin = s.dock.area.map_or(Pos2::ZERO, |r| r.min);
                let held = at - (origin + vec2(f.pos[0], f.pos[1]));
                ([held.x, held.y], f.pos)
            })
        }
        What::Tab(_) => None,
    };
    s.dock.drag = Some(Drag {
        moving: Moving::Pane(what),
        from: at,
        live: false,
        grab,
        staged: None,
    });
}

/// Floats a docked pane or group, or puts a floating one back.
pub fn toggle_float(s: &mut AppState, what: What<Pane>, from: Rect) {
    let (What::Tab(anchor) | What::Group(anchor)) = what;
    let origin = s.dock.area.map_or(Pos2::ZERO, |r| r.min);
    let dock = &mut s.settings.layout.arrangement.panes;
    if dock.float_of(anchor).is_some() {
        let home = super::arrange::Arrangement::femap()
            .panes
            .side_of(anchor)
            .unwrap_or(Zone::Right);
        dock.dock_back(anchor, home, DOCK_SIZE);
        s.dock.native_open.clear();
    } else {
        dock.set_pinned(anchor, true);
        let at = from.min - origin + vec2(30.0, 30.0);
        let size = [
            from.width().clamp(TORN[0], 640.0),
            from.height().clamp(200.0, TORN[1]),
        ];
        dock.float(what, [at.x, at.y], size);
    }
    s.dock.flyout = None;
    s.save_settings();
}

/// Caption, tabs and the front pane of one group, filling `rect`.
fn group(
    ui: &mut egui::Ui,
    s: &mut AppState,
    front: Pane,
    kind: Kind,
    commands: &mut Vec<Command>,
) {
    let p = s.palette();
    let a = &s.settings.layout.arrangement;
    let tabs: Vec<Pane> = match a.panes.group_of(front) {
        Some(g) => g.tabs.iter().copied().filter(|p| a.shows(*p)).collect(),
        None => return,
    };
    let rect = ui.max_rect();
    let ctx = ui.ctx().clone();
    let height = s.settings.chrome.caption_height;
    let spacing = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = 0.0;
    let lit = chrome::active_pane(&ctx) == front;
    let pinned = match kind {
        Kind::Docked => Some(true),
        Kind::Flyout => Some(false),
        Kind::Floating | Kind::Native => None,
    };
    let click = chrome::caption(ui, &p, front, height, lit, pinned);
    if click.close {
        commands.push(Command::TogglePane(front));
    }
    if click.pin {
        let pin = kind == Kind::Flyout;
        s.settings.layout.arrangement.panes.set_pinned(front, pin);
        s.dock.flyout = None;
        s.save_settings();
    }
    if click.title.double_clicked() {
        toggle_float(s, What::Group(front), rect);
    } else if kind != Kind::Native && click.title.drag_started_by(PointerButton::Primary) {
        start_drag(s, &ctx, What::Group(front));
    }
    let mut tab_rects = Vec::new();
    if tabs.len() > 1 {
        let id = Id::unique(("group-tabs", front.key()));
        let responses = egui::Panel::bottom(id)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(rgb(p.tab_strip)))
            .show(ui, |ui| chrome::tabs(ui, &p, &tabs, front))
            .inner;
        for (pane, r) in responses {
            tab_rects.push((pane, r.rect));
            if r.clicked() {
                s.settings.layout.arrangement.panes.activate(pane);
                ctx.data_mut(|d| d.insert_temp(Id::unique("active-pane"), pane));
                if let Some(f) = &mut s.dock.flyout {
                    if kind == Kind::Flyout {
                        f.pane = pane;
                    }
                }
                ctx.request_repaint();
            }
            if r.double_clicked() {
                toggle_float(s, What::Tab(pane), rect);
            } else if kind != Kind::Native && r.drag_started_by(PointerButton::Primary) {
                start_drag(s, &ctx, What::Tab(pane));
            }
        }
    }
    ui.spacing_mut().item_spacing.y = spacing;
    let body = ui.available_rect_before_wrap();
    if body.height() > 1.0 && body.width() > 1.0 {
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(body)
                .scope_id(Id::unique(("dock-pane", front.key()))),
        );
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        show_pane(&mut child, s, front, commands);
    }
    chrome::track(&ctx, rect, front);
    if matches!(kind, Kind::Docked | Kind::Floating) {
        s.dock.hits.push(Hit {
            anchor: front,
            rect,
            caption: click.title.rect,
            tabs: tab_rects,
            floating: kind == Kind::Floating,
        });
    }
}

/// A child of `ui` filling `rect` with a pane frame.
fn framed(ui: &mut egui::Ui, rect: Rect, p: &Palette, salt: (&str, Pane)) -> egui::Ui {
    ui.painter().rect(
        rect,
        0.0,
        rgb(p.panel),
        Stroke::new(stroke::THIN, rgb(p.border)),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink(1.0);
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .scope_id(Id::unique((salt.0, salt.1.key()))),
    );
    child.set_clip_rect(inner.intersect(ui.clip_rect()));
    child
}

/// Draws splitters and returns a new size while one is dragged.
pub fn splitters(
    ui: &mut egui::Ui,
    s: &mut AppState,
    salt: &str,
    list: &[Splitter],
) -> Option<(Vec<bool>, Size)> {
    let p = s.palette();
    let mut out = None;
    let mut release = false;
    for (i, sp) in list.iter().enumerate() {
        let row = sp.axis == Axis::Row;
        let grab = if row {
            sp.rect
                .expand2(vec2((6.0 - sp.rect.width()).max(0.0) / 2.0, 0.0))
        } else {
            sp.rect
                .expand2(vec2(0.0, (6.0 - sp.rect.height()).max(0.0) / 2.0))
        };
        let r = ui.interact(grab, Id::unique((salt, i)), Sense::drag());
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Splitter, true, format!("Splitter {}", i + 1))
        });
        let lit = r.hovered() || r.dragged();
        ui.painter().rect_filled(
            sp.rect,
            crate::theme::tokens::SQUARE,
            rgb(if lit { p.accent } else { p.splitter }),
        );
        if lit {
            ui.ctx().set_cursor_icon(if row {
                CursorIcon::ResizeHorizontal
            } else {
                CursorIcon::ResizeVertical
            });
        }
        if r.dragged() {
            if let Some(at) = r.interact_pointer_pos() {
                out = Some((sp.path.clone(), geom::dragged_size(sp, at)));
            }
        }
        release |= r.drag_stopped();
    }
    if release {
        s.save_settings();
    }
    out
}

/// Handles on the right, bottom and corner of a floating window. Returns its
/// new size while one is dragged.
pub fn resize_handles(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash,
    rect: Rect,
) -> Option<[f32; 2]> {
    let edge = 5.0;
    let corner = 14.0;
    let handles = [
        (
            Rect::from_min_max(
                pos2(rect.right() - edge, rect.top() + 26.0),
                rect.right_bottom(),
            ),
            CursorIcon::ResizeHorizontal,
            [true, false],
        ),
        (
            Rect::from_min_max(pos2(rect.left(), rect.bottom() - edge), rect.right_bottom()),
            CursorIcon::ResizeVertical,
            [false, true],
        ),
        (
            Rect::from_min_max(
                rect.right_bottom() - Vec2::splat(corner),
                rect.right_bottom(),
            ),
            CursorIcon::ResizeNwSe,
            [true, true],
        ),
    ];
    let base = Id::unique(("resize", {
        use std::hash::Hasher as _;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        salt.hash(&mut h);
        h.finish()
    }));
    let mut out = None;
    for (i, (area, cursor, axes)) in handles.into_iter().enumerate() {
        let r = ui.interact(area, base.with(i), Sense::drag());
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Splitter, true, format!("Resize edge {}", i + 1))
        });
        if r.hovered() || r.dragged() {
            ui.ctx().set_cursor_icon(cursor);
        }
        if let Some(at) = r.interact_pointer_pos().filter(|_| r.dragged()) {
            let size = at - rect.min;
            out = Some([
                if axes[0] { size.x } else { rect.width() },
                if axes[1] { size.y } else { rect.height() },
            ]);
        }
    }
    // The grip marks in the corner.
    let c = rect.right_bottom();
    let color = ui.visuals().weak_text_color();
    for d in [4.0, 8.0] {
        ui.painter().line_segment(
            [c - vec2(d, 2.0), c - vec2(2.0, d)],
            Stroke::new(stroke::THIN, color),
        );
    }
    out
}

/// Auto-hidden panes by the side they belong to: left, right, top, bottom.
fn hidden(s: &AppState) -> [Vec<Pane>; 4] {
    let a = &s.settings.layout.arrangement;
    let mut out: [Vec<Pane>; 4] = Default::default();
    for g in a.panes.groups() {
        if g.pinned {
            continue;
        }
        let Some(&first) = g.tabs.first() else {
            continue;
        };
        let side = match a.panes.side_of(first) {
            Some(Zone::Right) => 1,
            Some(Zone::Top) => 2,
            Some(Zone::Bottom) => 3,
            _ => 0,
        };
        out[side].extend(g.tabs.iter().copied().filter(|p| a.shows(*p)));
    }
    out
}

/// The edge strips. Shrinks `area` by them and returns where they are.
fn strips(ui: &mut egui::Ui, s: &mut AppState, area: &mut Rect) -> Vec<Rect> {
    let p = s.palette();
    let sides = hidden(s);
    let mut rects = Vec::new();
    let wide = chrome::STRIP + 2.0;
    let open = s.dock.flyout.map(|f| f.pane);
    let now = ui.input(|i| i.time);
    let delay = f64::from(s.settings.chrome.flyout_delay);
    let mut resting = None;
    for (side, list) in sides.iter().enumerate() {
        if list.is_empty() {
            continue;
        }
        let rect = match side {
            0 => Rect::from_min_max(area.min, pos2(area.left() + wide, area.bottom())),
            1 => Rect::from_min_max(pos2(area.right() - wide, area.top()), area.max),
            2 => Rect::from_min_max(area.min, pos2(area.right(), area.top() + wide)),
            _ => Rect::from_min_max(pos2(area.left(), area.bottom() - wide), area.max),
        };
        match side {
            0 => area.min.x += wide,
            1 => area.max.x -= wide,
            2 => area.min.y += wide,
            _ => area.max.y -= wide,
        }
        ui.painter()
            .rect_filled(rect, crate::theme::tokens::SQUARE, rgb(p.tab_strip));
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(rect.shrink(1.0))
                .scope_id(Id::unique(("strip", side))),
        );
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        for (pane, r) in chrome::strip(&mut child, &p, list, side < 2, open) {
            if r.clicked() {
                let same = s.dock.flyout.is_some_and(|f| f.pane == pane && f.sticky);
                s.settings.layout.arrangement.panes.activate(pane);
                s.dock.flyout = (!same).then_some(Flyout {
                    pane,
                    sticky: true,
                    left_at: None,
                });
                ui.ctx().request_repaint();
            } else if r.hovered() {
                resting = Some(pane);
            }
        }
        rects.push(rect);
    }
    match resting {
        Some(pane) if s.dock.drag.is_none() => {
            let since = match s.dock.hover {
                Some((p, t)) if p == pane => t,
                _ => now,
            };
            s.dock.hover = Some((pane, since));
            let shown = s.dock.flyout.is_some_and(|f| f.pane == pane);
            if !shown && now - since >= delay {
                s.settings.layout.arrangement.panes.activate(pane);
                s.dock.flyout = Some(Flyout {
                    pane,
                    sticky: false,
                    left_at: None,
                });
                ui.ctx().request_repaint();
            } else if !shown {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(
                        (delay - (now - since)).max(0.01),
                    ));
            }
        }
        _ => s.dock.hover = None,
    }
    rects
}

/// The auto-hidden group flown out over the window.
fn flyout(
    ui: &mut egui::Ui,
    s: &mut AppState,
    area: Rect,
    strips: &[Rect],
    commands: &mut Vec<Command>,
) {
    let Some(mut f) = s.dock.flyout else { return };
    let a = &s.settings.layout.arrangement;
    let unpinned = a.panes.group_of(f.pane).filter(|g| !g.pinned);
    let Some(front) = unpinned.and_then(|g| a.front(g)) else {
        s.dock.flyout = None;
        return;
    };
    let side = a.panes.side_of(front).unwrap_or(Zone::Left);
    let rect = match side {
        Zone::Left | Zone::Right => {
            let w = a
                .extent(front, Axis::Row)
                .clamp(FLOAT_MIN.x, (area.width() * 0.8).max(FLOAT_MIN.x));
            if side == Zone::Left {
                area.with_max_x(area.left() + w)
            } else {
                area.with_min_x(area.right() - w)
            }
        }
        _ => {
            let h = a
                .extent(front, Axis::Column)
                .clamp(FLOAT_MIN.y, (area.height() * 0.8).max(FLOAT_MIN.y));
            if side == Zone::Top {
                area.with_max_y(area.top() + h)
            } else {
                area.with_min_y(area.bottom() - h)
            }
        }
    };
    let p = s.palette();
    let ctx = ui.ctx().clone();
    let shown = egui::Area::new(Id::unique("dock-flyout"))
        .order(Order::Middle)
        .fixed_pos(rect.min)
        .constrain(false)
        .fade_in(false)
        .show(&ctx, |ui| {
            ui.set_clip_rect(rect.expand(4.0));
            backing(ui, rect, "Fly-out pane");
            ui.painter().rect_filled(
                rect.expand(3.0),
                crate::theme::radii(ui.ctx()).md,
                crate::theme::tokens::scrim(),
            );
            let mut child = framed(ui, rect, &p, ("flyout", front));
            group(&mut child, s, front, Kind::Flyout, commands);
        });
    // It stays while the pointer is on it, a menu is open, or a field is typed in.
    let now = ctx.input(|i| i.time);
    let (at, pressed, down) = ctx.input(|i| {
        (
            i.pointer.latest_pos(),
            i.pointer.any_pressed(),
            i.pointer.any_down(),
        )
    });
    let inside = at.is_some_and(|at| {
        rect.contains(at)
            || strips.iter().any(|r| r.contains(at))
            || ctx
                .layer_id_at(at)
                .is_some_and(|l| l != shown.response.layer_id && l.order >= Order::Middle)
    });
    let busy = egui::Popup::is_any_open(&ctx) || ctx.egui_wants_keyboard_input();
    // A tab clicked or a pin pressed may have changed it already.
    if s.dock.flyout.is_none() {
        return;
    }
    if inside || busy || down && !pressed {
        f.left_at = None;
    } else if f.sticky {
        if pressed && at.is_some() {
            s.dock.flyout = None;
            return;
        }
    } else {
        let since = *f.left_at.get_or_insert(now);
        let delay = f64::from(s.settings.chrome.flyout_delay);
        if now - since >= delay {
            s.dock.flyout = None;
            ctx.request_repaint();
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(
            (delay - (now - since)).max(0.01),
        ));
    }
    if let Some(open) = &mut s.dock.flyout {
        open.left_at = f.left_at;
    }
}

/// Floating groups, as windows inside ours or as OS windows.
fn floating(
    ui: &mut egui::Ui,
    s: &mut AppState,
    area: Rect,
    before: &[Pane],
    commands: &mut Vec<Command>,
) {
    let a = &s.settings.layout.arrangement;
    let floats: Vec<(Pane, Pane, [f32; 2], [f32; 2])> = a
        .panes
        .floats
        .iter()
        .filter_map(|f| Some((key_of(&f.group.tabs)?, a.front(&f.group)?, f.pos, f.size)))
        // A pane floated during this frame has been drawn already.
        .filter(|f| before.contains(&f.0))
        .collect();
    let native = s.settings.chrome.native_floating;
    s.dock
        .native_open
        .retain(|k| native && floats.iter().any(|f| f.0 == *k));
    let ctx = ui.ctx().clone();
    for (key, front, pos, size) in floats {
        if native && native_window(&ctx, s, key, front, pos, size, commands) {
            continue;
        }
        let rect = geom::keep_inside(pos, size, area, FLOAT_MIN);
        let p = s.palette();
        let id = Id::unique(("dock-float", key.key()));
        egui::Area::new(id)
            .order(Order::Middle)
            .fixed_pos(rect.min)
            .constrain(false)
            .fade_in(false)
            .show(&ctx, |ui| {
                ui.set_clip_rect(rect.expand(5.0));
                backing(ui, rect, "Floating window");
                ui.painter().rect_filled(
                    rect.expand(4.0).translate(vec2(2.0, 3.0)),
                    crate::theme::radii(ui.ctx()).lg,
                    crate::theme::tokens::scrim(),
                );
                ui.painter().rect_filled(
                    rect.expand(2.0),
                    crate::theme::radii(ui.ctx()).sm,
                    rgb(p.splitter),
                );
                let mut child = framed(ui, rect, &p, ("float", key));
                group(&mut child, s, front, Kind::Floating, commands);
                if let Some(size) = resize_handles(ui, ("float-size", key.key()), rect) {
                    if let Some(i) = s.settings.layout.arrangement.panes.float_of(front) {
                        s.settings.layout.arrangement.panes.floats[i].size = size;
                    }
                }
                if ui.input(|i| i.pointer.any_released()) {
                    s.save_settings();
                }
            });
        if std::mem::take(&mut s.dock.raise_floats) {
            ctx.move_to_top(LayerId::new(Order::Middle, id));
        }
    }
}

/// One floating group in its own OS window. Returns false when the backend
/// cannot make one, so it is drawn inside ours instead.
fn native_window(
    ctx: &egui::Context,
    s: &mut AppState,
    key: Pane,
    front: Pane,
    pos: [f32; 2],
    size: [f32; 2],
    commands: &mut Vec<Command>,
) -> bool {
    if ctx.embed_viewports() {
        return false;
    }
    let (main, monitor) = ctx.input(|i| {
        let v = i.viewport();
        (v.inner_rect.map(|r| r.min), v.monitor_size)
    });
    let main = main.unwrap_or_default();
    let id = egui::ViewportId::from_hash_of(("dock-float", key.key()));
    let mut builder = egui::ViewportBuilder::default().with_title(front.label());
    if !s.dock.native_open.contains(&key) {
        let at = geom::keep_near(pos, monitor);
        builder = builder
            .with_position(main + vec2(at[0], at[1]))
            .with_inner_size([size[0].max(FLOAT_MIN.x), size[1].max(FLOAT_MIN.y)]);
    }
    let settled = s.dock.native_open.contains(&key);
    s.dock.native_open.insert(key);
    ctx.show_viewport_immediate(id, builder, |ui, _class| {
        let p = s.palette();
        let rect = ui.max_rect();
        let mut child = framed(ui, rect, &p, ("native", key));
        group(&mut child, s, front, Kind::Native, commands);
        let ctx = ui.ctx().clone();
        let (close, outer, inner) = ctx.input(|i| {
            let v = i.viewport();
            (v.close_requested(), v.outer_rect, v.inner_rect)
        });
        if close {
            let a = &s.settings.layout.arrangement;
            if let Some(g) = a.panes.group_of(front) {
                commands.extend(
                    g.tabs
                        .iter()
                        .filter(|p| a.shows(**p))
                        .map(|p| Command::TogglePane(*p)),
                );
            }
        }
        // Where the user has put it, relative to our window.
        if let (true, Some(outer), Some(inner)) = (settled, outer, inner) {
            if let Some(i) = s.settings.layout.arrangement.panes.float_of(front) {
                let f = &mut s.settings.layout.arrangement.panes.floats[i];
                f.pos = [outer.min.x - main.x, outer.min.y - main.y];
                f.size = [inner.width(), inner.height()];
            }
        }
    });
    true
}

/// Draws everything between the toolbars and the status bar.
/// Sizes the left and bottom panes from the window when it, or the model,
/// changes. A size chosen by hand is left alone.
fn size_to_window(ctx: &egui::Context, s: &mut AppState, area: Rect) {
    let key = (
        [area.width().round(), area.height().round()],
        s.doc.file_name(),
    );
    if s.dock.sized_for.as_ref() == Some(&key) {
        return;
    }
    s.dock.sized_for = Some(key);
    let needed = crate::panes::model_info::content_width(ctx, s);
    let c = &s.settings.chrome;
    // Never more than two fifths of the window, unless the minimum asks it.
    let fit = |want: f32, least: f32, whole: f32| want.max(least).min((whole * 0.4).max(least));
    let wanted = [
        fit(
            (area.width() * c.dock_width_percent / 100.0).max(needed),
            c.dock_min_width,
            area.width(),
        ),
        fit(
            area.height() * c.dock_height_percent / 100.0,
            c.dock_min_height,
            area.height(),
        ),
    ];
    let docks = [(Pane::ModelInfo, Axis::Row), (Pane::Messages, Axis::Column)];
    for (i, (pane, axis)) in docks.into_iter().enumerate() {
        let layout = &mut s.settings.layout;
        let now = layout.arrangement.extent(pane, axis);
        let untouched = [layout.auto_dock[i], DOCK_SIZE[i]]
            .iter()
            .any(|was| (now - was).abs() < 0.5);
        if untouched {
            let px = wanted[i].round();
            layout.arrangement.set_extent(pane, axis, px, false);
            layout.auto_dock[i] = px;
        }
    }
}

pub fn show(ui: &mut egui::Ui, s: &mut AppState, commands: &mut Vec<Command>) {
    let whole = ui.available_rect_before_wrap();
    ui.allocate_rect(whole, Sense::hover());
    let ctx = ui.ctx().clone();
    let p = s.palette();
    s.dock.current = Some(chrome::active_pane(&ctx));
    if let Some(pane) = s.dock.focus.take() {
        ctx.data_mut(|d| d.insert_temp(Id::unique("active-pane"), pane));
        s.dock.current = Some(pane);
        s.dock.raise_floats = false;
        let a = &s.settings.layout.arrangement;
        if a.panes.group_of(pane).is_some_and(|g| !g.pinned) {
            s.dock.flyout = Some(Flyout {
                pane,
                sticky: true,
                left_at: None,
            });
        } else if a.panes.float_of(pane).is_some() {
            let key = a.panes.group_of(pane).and_then(|g| key_of(&g.tabs));
            if let Some(key) = key {
                ctx.move_to_top(LayerId::new(
                    Order::Middle,
                    Id::unique(("dock-float", key.key())),
                ));
            }
        }
    }
    // A command showing an auto-hidden pane flies it out.
    if let Some(pane) = s.settings.layout.arrangement.reveal.take() {
        let a = &s.settings.layout.arrangement;
        if a.panes.group_of(pane).is_some_and(|g| !g.pinned) {
            s.dock.flyout = Some(Flyout {
                pane,
                sticky: true,
                left_at: None,
            });
            ctx.request_repaint();
        }
    }
    s.dock.hits.clear();
    size_to_window(&ctx, s, whole);
    let floating_before: Vec<Pane> = s
        .settings
        .layout
        .arrangement
        .panes
        .floats
        .iter()
        .filter_map(|f| key_of(&f.group.tabs))
        .collect();
    ui.painter()
        .rect_filled(whole, crate::theme::tokens::SQUARE, rgb(p.splitter));
    let mut area = whole;
    let strip_rects = strips(ui, s, &mut area);
    s.dock.area = Some(area);
    let c = &s.settings.chrome;
    let metrics = Metrics {
        gap: c.splitter_width,
        group_min: vec2(c.group_min_width, c.group_min_height),
        center_min: vec2(c.center_min_width, c.center_min_height),
    };
    let a = &s.settings.layout.arrangement;
    let placed = match &a.panes.root {
        Some(root) => geom::compute(root, area, &metrics, &|g| a.front(g).filter(|_| g.pinned)),
        None => Default::default(),
    };
    for (front, rect) in &placed.groups {
        let mut child = framed(ui, *rect, &p, ("group", *front));
        group(&mut child, s, *front, Kind::Docked, commands);
    }
    if let Some(rect) = placed.center {
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(rect)
                .scope_id(Id::unique("graphics-area")),
        );
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        super::views::show(&mut child, s, rect, commands);
    }
    if let Some((path, size)) = splitters(ui, s, "pane-split", &placed.splitters) {
        s.settings.layout.arrangement.panes.set_split(&path, size);
    }
    floating(ui, s, area, &floating_before, commands);
    if floating_before.len() != s.settings.layout.arrangement.panes.floats.len() {
        ctx.request_repaint();
    }
    flyout(ui, s, area, &strip_rects, commands);
    drag(&ctx, s);
}

/// Panes and views nothing may be dropped on while `what` moves.
fn excluded(dock: &Dock<Pane>, what: What<Pane>) -> Vec<Pane> {
    match what {
        What::Group(p) => dock.group_of(p).map_or_else(Vec::new, |g| g.tabs.clone()),
        What::Tab(_) => Vec::new(),
    }
}

/// What a drop at `at` would do, and the guides to draw for it.
pub struct Drop<T> {
    pub guides: Vec<Guide<T>>,
    /// The target pointed at, and the area it would cover.
    pub hit: Option<(Target<T>, Rect)>,
}

/// Resolves a pointer position against the groups drawn and the guides.
pub fn resolve<T: Item>(
    at: Pos2,
    area: Rect,
    center: Option<Rect>,
    hits: &[Hit<T>],
    excluded: &[T],
    sizes: [f32; 2],
) -> Drop<T> {
    let mut guides: Vec<Guide<T>> = geom::edge_guides(area, sizes).collect();
    // Floating windows lie on top of the docked groups.
    let over = hits
        .iter()
        .filter(|h| h.rect.contains(at) && !excluded.contains(&h.anchor))
        .max_by_key(|h| h.floating);
    match over {
        Some(h) if h.floating => guides
            .extend(geom::cross_guides(h.rect, Some(h.anchor)).filter(|g| g.zone == Zone::Tab)),
        Some(h) => guides.extend(geom::cross_guides(h.rect, Some(h.anchor))),
        None => {
            if let Some(c) = center.filter(|c| c.contains(at)) {
                guides.extend(geom::cross_guides::<T>(c, None));
            }
        }
    }
    let mut hit = guides
        .iter()
        .find(|g| g.square.contains(at))
        .map(|g| (g.target, g.preview));
    if let (None, Some(h)) = (hit, over) {
        // Among the tabs: before the one pointed at, or after its middle.
        let tab = h.tabs.iter().enumerate().find(|(_, t)| t.1.contains(at));
        if let Some((i, (_, r))) = tab {
            let after = at.x > r.center().x;
            let x = if after { r.right() } else { r.left() };
            hit = Some((
                Target::TabAt {
                    anchor: h.anchor,
                    index: i + usize::from(after),
                },
                Rect::from_min_max(pos2(x - 2.0, r.top()), pos2(x + 2.0, r.bottom())),
            ));
        } else if h.caption.contains(at) {
            hit = Some((
                Target::Group {
                    anchor: h.anchor,
                    zone: Zone::Tab,
                },
                h.rect,
            ));
        }
    }
    Drop { guides, hit }
}

fn zone_icon(painter: &egui::Painter, square: Rect, zone: Zone, p: &Palette, lit: bool) {
    painter.rect(
        square,
        4.0,
        rgb(if lit { p.hover } else { p.toolbar }),
        Stroke::new(if lit { 2.0 } else { 1.0 }, rgb(p.accent)),
        egui::StrokeKind::Inside,
    );
    let window = square.shrink(7.0);
    let fill = match zone {
        Zone::Left => window.with_max_x(window.center().x),
        Zone::Right => window.with_min_x(window.center().x),
        Zone::Top => window.with_max_y(window.center().y),
        Zone::Bottom => window.with_min_y(window.center().y),
        Zone::Tab => window,
    };
    painter.rect_filled(fill, crate::theme::tokens::SQUARE, rgb(p.accent));
    painter.rect_stroke(
        window,
        0.0,
        Stroke::new(stroke::THIN, rgb(p.text)),
        egui::StrokeKind::Inside,
    );
    painter.hline(
        window.x_range(),
        window.top() + 3.0,
        Stroke::new(stroke::THIN, rgb(p.text)),
    );
}

/// The guides, the preview and the label following the pointer.
fn paint_guides<T: Item>(ctx: &egui::Context, p: &Palette, drop: &Drop<T>, at: Pos2, label: &str) {
    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("dock-guides")));
    if let Some((_, preview)) = drop.hit {
        painter.rect(
            preview,
            crate::theme::radii(ctx).md,
            rgb(p.accent).gamma_multiply(0.28),
            Stroke::new(stroke::THICK, rgb(p.accent)),
            egui::StrokeKind::Inside,
        );
    }
    for g in &drop.guides {
        let lit = drop.hit.is_some_and(|(t, _)| t == g.target);
        zone_icon(&painter, g.square, g.zone, p, lit);
    }
    let font = egui::TextStyle::Body.resolve(&ctx.global_style());
    let galley = painter.layout_no_wrap(label.to_string(), font, rgb(p.text));
    let tag = Rect::from_min_size(at + vec2(14.0, 16.0), galley.size() + vec2(14.0, 6.0));
    painter.rect(
        tag,
        crate::theme::radii(ctx).md,
        rgb(p.panel),
        Stroke::new(stroke::THIN, rgb(p.accent)),
        egui::StrokeKind::Inside,
    );
    painter.galley(tag.min + vec2(7.0, 3.0), galley, rgb(p.text));
}

/// Moves the drag in progress on: shows where it would land, and drops it when
/// the button is let go. Anything not dropped on a target stays or floats.
pub fn drag(ctx: &egui::Context, s: &mut AppState) {
    let Some(mut d) = s.dock.drag.take() else {
        return;
    };
    if matches!(d.moving, Moving::Toolbar(_)) {
        s.dock.drag = Some(d);
        return;
    }
    let (at, down, screen) = ctx.input(|i| {
        (
            i.pointer.latest_pos(),
            i.pointer.primary_down(),
            i.viewport_rect(),
        )
    });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        cancel(s, &d);
        return;
    }
    let at = d.staged.or(at);
    let down = down || d.staged.is_some();
    let area = s.dock.area.unwrap_or(screen);
    let Some(at) = at else {
        // The pointer has left the window: keep waiting while it is held.
        if down {
            s.dock.drag = Some(d);
        }
        return;
    };
    d.live |= at.distance(d.from) >= s.settings.chrome.drag_threshold;
    if !d.live {
        if down {
            s.dock.drag = Some(d);
        }
        return;
    }
    // A floating window follows the pointer.
    if let (Moving::Pane(What::Group(pane)), Some((held, _))) = (&d.moving, d.grab) {
        let dock = &mut s.settings.layout.arrangement.panes;
        if let Some(i) = dock.float_of(*pane) {
            let to = at - area.min - vec2(held[0], held[1]);
            dock.floats[i].pos = [to.x, to.y.max(0.0)];
        }
    }
    let p = s.palette();
    match &d.moving {
        Moving::Pane(what) => {
            let what = *what;
            let out = excluded(&s.settings.layout.arrangement.panes, what);
            let found = resolve(at, area, s.dock.view_area, &s.dock.hits, &out, DOCK_SIZE);
            let (What::Tab(pane) | What::Group(pane)) = what;
            if down {
                paint_guides(ctx, &p, &found, at, pane.label());
                ctx.set_cursor_icon(CursorIcon::Grabbing);
                ctx.request_repaint();
                s.dock.drag = Some(d);
                return;
            }
            if !screen.contains(at) {
                cancel(s, &d);
                return;
            }
            drop_pane(
                s,
                what,
                found.hit.map(|h| h.0),
                at - area.min,
                d.grab.is_some(),
            );
        }
        Moving::View(number) => {
            let number = *number;
            let views = s.dock.view_area.unwrap_or(area);
            let found = resolve(
                at,
                views,
                None,
                &s.dock.view_hits,
                &[],
                [views.width() / 2.0, views.height() / 2.0],
            );
            if down {
                paint_guides(ctx, &p, &found, at, &format!("View {number}"));
                ctx.set_cursor_icon(CursorIcon::Grabbing);
                ctx.request_repaint();
                s.dock.drag = Some(d);
                return;
            }
            // A view dropped nowhere stays where it was.
            if let Some((target, _)) = found.hit {
                let sizes = [views.width() / 2.0, views.height() / 2.0];
                let dock = &mut s.settings.layout.arrangement.views;
                if dock.move_to(What::Tab(number), target, sizes) {
                    even(dock);
                    s.views.iter_mut().for_each(|v| v.viewport.fit());
                    super::views::activate(s, number);
                    s.save_settings();
                }
            }
        }
        Moving::Toolbar(_) => {}
    }
}

/// Views split from each other share the space, whatever size they came with.
fn even(dock: &mut Dock<u32>) {
    fn walk(node: &mut super::model::Node<u32>) {
        if let super::model::Node::Split {
            size,
            first,
            second,
            ..
        } = node
        {
            if !matches!(size, Size::Ratio(_)) {
                *size = Size::Ratio(0.5);
            }
            walk(first);
            walk(second);
        }
    }
    if let Some(root) = &mut dock.root {
        walk(root);
    }
}

/// Puts back a floating window that was being moved.
pub fn cancel(s: &mut AppState, d: &Drag) {
    if let (Moving::Pane(What::Group(pane)), Some((_, pos))) = (&d.moving, d.grab) {
        let dock = &mut s.settings.layout.arrangement.panes;
        if let Some(i) = dock.float_of(*pane) {
            dock.floats[i].pos = pos;
        }
    }
}

/// Applies a drop. With no target a docked pane floats where it was let go.
pub fn drop_pane(
    s: &mut AppState,
    what: What<Pane>,
    target: Option<Target<Pane>>,
    at: Vec2,
    was_floating: bool,
) {
    let dock = &mut s.settings.layout.arrangement.panes;
    match target {
        Some(target) => {
            dock.move_to(what, target, DOCK_SIZE);
        }
        None if !was_floating => {
            let pos = [(at.x - 60.0).max(0.0), (at.y - 11.0).max(0.0)];
            let (What::Tab(anchor) | What::Group(anchor)) = what;
            // A tab torn off a floating window floats again where it lands.
            if dock.float_of(anchor).is_some() {
                dock.move_to(what, Target::Float { pos, size: TORN }, DOCK_SIZE);
            } else {
                dock.float(what, pos, TORN);
            }
        }
        None => {}
    }
    s.dock.raise_floats = true;
    s.save_settings();
}

/// Takes the clicks that fall between the controls of a window over the others.
fn backing(ui: &mut egui::Ui, rect: Rect, name: &str) {
    ui.allocate_rect(rect, Sense::click_and_drag())
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Pane, true, name));
}
