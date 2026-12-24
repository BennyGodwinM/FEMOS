//! The dockable-pane look: caption bars, the tab strip along the bottom of a
//! tab group, the edge strips of auto-hidden panes
//! and the status bar.

use crate::commands::Command;
use crate::entity::{self, Kind};
use crate::icons::{self, Icon};
use crate::settings::Pane;
use crate::state::AppState;
use crate::theme::space;
use crate::theme::stroke;
use crate::theme::{rgb, Palette};
use eframe::egui::{self, Align2, FontId, Sense, Stroke};
use serde::{Deserialize, Serialize};

/// Sizes and switches of the window layout that are not pane sizes.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ChromeSettings {
    pub caption_height: f32,
    pub splitter_width: f32,
    pub tree_icon_size: f32,
    pub tree_lines: bool,
    pub row_tint: bool,
    /// Width of the name column in property grids.
    pub property_label_width: f32,
    /// Default size of the pane columns, as percent of the window.
    pub dock_width_percent: f32,
    pub dock_height_percent: f32,
    /// Smallest default size of the left panes and the bottom panes.
    pub dock_min_width: f32,
    pub dock_min_height: f32,
    /// Smallest docked pane group.
    pub group_min_width: f32,
    pub group_min_height: f32,
    /// Smallest graphics area.
    pub center_min_width: f32,
    pub center_min_height: f32,
    /// Seconds the pointer rests before an auto-hidden pane flies out, and
    /// after leaving before it goes back.
    pub flyout_delay: f32,
    /// Floating panes are OS windows of their own, not windows inside ours.
    pub native_floating: bool,
    /// Points the pointer moves before a press becomes a drag.
    pub drag_threshold: f32,
    /// What Reset Pane Layout puts back.
    pub default_layout: String,
}

impl Default for ChromeSettings {
    fn default() -> Self {
        ChromeSettings {
            dock_width_percent: 18.0,
            dock_height_percent: 20.0,
            dock_min_width: crate::dock::arrange::DOCK_SIZE[0],
            dock_min_height: crate::dock::arrange::DOCK_SIZE[1],
            group_min_width: 160.0,
            group_min_height: 80.0,
            center_min_width: 240.0,
            center_min_height: 160.0,
            flyout_delay: 0.3,
            native_floating: false,
            drag_threshold: 6.0,
            default_layout: crate::dock::arrange::FEMAP.to_string(),
            caption_height: 22.0,
            splitter_width: 4.0,
            tree_icon_size: 16.0,
            tree_lines: true,
            row_tint: true,
            property_label_width: 146.0,
        }
    }
}

impl ChromeSettings {
    pub fn sanitise(&mut self) {
        let clamp =
            |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        self.caption_height = clamp(self.caption_height, 18.0, 40.0, 22.0);
        self.dock_width_percent = clamp(self.dock_width_percent, 10.0, 40.0, 18.0);
        self.dock_height_percent = clamp(self.dock_height_percent, 10.0, 50.0, 20.0);
        self.dock_min_width = clamp(self.dock_min_width, 160.0, 900.0, 330.0);
        self.dock_min_height = clamp(self.dock_min_height, 80.0, 600.0, 180.0);
        self.splitter_width = clamp(self.splitter_width, 0.0, 12.0, 4.0);
        self.tree_icon_size = clamp(self.tree_icon_size, 12.0, 28.0, 16.0);
        self.property_label_width = clamp(self.property_label_width, 90.0, 320.0, 146.0);
        self.group_min_width = clamp(self.group_min_width, 100.0, 500.0, 160.0);
        self.group_min_height = clamp(self.group_min_height, 50.0, 400.0, 80.0);
        self.center_min_width = clamp(self.center_min_width, 160.0, 900.0, 240.0);
        self.center_min_height = clamp(self.center_min_height, 100.0, 700.0, 160.0);
        self.flyout_delay = clamp(self.flyout_delay, 0.0, 3.0, 0.3);
        self.drag_threshold = clamp(self.drag_threshold, 2.0, 30.0, 6.0);
    }
}

pub fn preferences(ui: &mut egui::Ui, c: &mut ChromeSettings) {
    egui::Grid::new("chrome")
        .num_columns(2)
        .spacing([space::L, 4.0])
        .show(ui, |ui| {
            for (label, v, range) in [
                ("Caption bar height", &mut c.caption_height, 18.0..=40.0),
                ("Splitter width", &mut c.splitter_width, 0.0..=12.0),
                ("Tree icon size", &mut c.tree_icon_size, 12.0..=28.0),
                (
                    "Property name column",
                    &mut c.property_label_width,
                    90.0..=320.0,
                ),
                (
                    "Side panes, percent of window",
                    &mut c.dock_width_percent,
                    10.0..=40.0,
                ),
                (
                    "Bottom panes, percent of window",
                    &mut c.dock_height_percent,
                    10.0..=50.0,
                ),
                ("Side panes, at least", &mut c.dock_min_width, 160.0..=900.0),
                (
                    "Bottom panes, at least",
                    &mut c.dock_min_height,
                    80.0..=600.0,
                ),
                ("Smallest pane width", &mut c.group_min_width, 100.0..=500.0),
                (
                    "Smallest pane height",
                    &mut c.group_min_height,
                    50.0..=400.0,
                ),
                (
                    "Smallest graphics width",
                    &mut c.center_min_width,
                    160.0..=900.0,
                ),
                (
                    "Smallest graphics height",
                    &mut c.center_min_height,
                    100.0..=700.0,
                ),
                ("Drag starts after", &mut c.drag_threshold, 2.0..=30.0),
            ] {
                ui.label(label);
                ui.add(crate::numbers::slider(ui, v, range).step_by(1.0));
                ui.end_row();
            }
            ui.label("Fly-out delay, seconds");
            ui.add(crate::numbers::slider(ui, &mut c.flyout_delay, 0.0..=3.0).step_by(0.05));
            ui.end_row();
            ui.label("Floating panes as OS windows");
            crate::theme::switch(ui, &mut c.native_floating, "");
            ui.end_row();
            ui.label("Default layout");
            egui::ComboBox::from_id_salt("default-layout")
                .selected_text(c.default_layout.clone())
                .show_ui(ui, |ui| {
                    for name in crate::dock::arrange::BUILT_IN {
                        ui.selectable_value(&mut c.default_layout, name.to_string(), name);
                    }
                });
            ui.end_row();
            ui.label("Model Info tree lines");
            crate::theme::switch(ui, &mut c.tree_lines, "");
            ui.end_row();
            ui.label("Alternate row tint");
            crate::theme::switch(ui, &mut c.row_tint, "");
            ui.end_row();
        });
    ui.add_space(space::XS);
    ui.horizontal(|ui| {
        if ui.button("Restore layout defaults").clicked() {
            *c = ChromeSettings::default();
        }
    });
}

pub fn pane_icon(pane: Pane) -> Icon {
    match pane {
        Pane::ModelInfo => Icon::TreePane,
        Pane::EntityEditor => Icon::EditorPane,
        Pane::MeshingToolbox => Icon::ToolboxPane,
        Pane::Messages => Icon::MessagesPane,
        Pane::DataTable => Icon::TablePane,
        Pane::PostProcessing => Icon::PostPane,
        Pane::StrengthChecks => Icon::TablePane,
        Pane::Script => Icon::Script,
    }
}

fn active_id() -> egui::Id {
    egui::Id::unique("active-pane")
}

/// The pane last clicked in; its caption takes the accent colour.
pub fn active_pane(ctx: &egui::Context) -> Pane {
    ctx.data(|d| d.get_temp(active_id()))
        .unwrap_or(Pane::ModelInfo)
}

/// Marks `pane` active when the pointer was pressed inside `rect`.
pub fn track(ctx: &egui::Context, rect: egui::Rect, pane: Pane) {
    let pressed = ctx.input(|i| i.pointer.any_pressed());
    if pressed && ctx.pointer_interact_pos().is_some_and(|p| rect.contains(p)) {
        ctx.data_mut(|d| d.insert_temp(active_id(), pane));
        ctx.request_repaint();
    }
}

/// A square caption button; returns whether it was clicked.
fn caption_button(ui: &mut egui::Ui, rect: egui::Rect, icon: Icon, label: &str) -> bool {
    let r = ui.interact(rect, ui.scope_id().with(label), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if r.hovered() {
        ui.painter().rect_filled(
            rect,
            crate::theme::radii(ui.ctx()).sm,
            ui.visuals().widgets.hovered.weak_bg_fill,
        );
    }
    icons::paint(ui.painter(), rect.shrink(2.0), icon, true);
    r.on_hover_text(label).clicked()
}

pub struct CaptionClick {
    pub pin: bool,
    pub close: bool,
    /// The bar itself, for dragging and double clicks.
    pub title: egui::Response,
}

/// A pane's caption bar: icon, title, pin and close. A floating pane has no
/// pin (`pinned` is `None`).
pub fn caption(
    ui: &mut egui::Ui,
    p: &Palette,
    pane: Pane,
    height: f32,
    active: bool,
    pinned: Option<bool>,
) -> CaptionClick {
    let (rect, title) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        Sense::click_and_drag(),
    );
    title.widget_info(|| {
        let name = format!("{} caption", pane.label());
        egui::WidgetInfo::labeled(egui::Role::TitleBar, true, name)
    });
    let (fill, text) = if active {
        (p.caption_active, p.caption_active_text)
    } else {
        (p.caption, p.caption_text)
    };
    ui.painter()
        .rect_filled(rect, crate::theme::tokens::SQUARE, rgb(fill));
    let icon = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 13.0, rect.center().y),
        egui::Vec2::splat(16.0),
    );
    icons::paint(ui.painter(), icon, pane_icon(pane), true);
    let size = egui::TextStyle::Body.resolve(ui.style()).size;
    ui.painter_at(rect.with_max_x(rect.right() - 2.0 * height))
        .text(
            egui::pos2(rect.left() + 25.0, rect.center().y),
            Align2::LEFT_CENTER,
            pane.label(),
            FontId::proportional(size),
            rgb(text),
        );
    let side = (height - 4.0).min(20.0);
    let button = |slot: f32| {
        let c = egui::pos2(
            rect.right() - 3.0 - side / 2.0 - slot * (side + 2.0),
            rect.center().y,
        );
        egui::Rect::from_center_size(c, egui::Vec2::splat(side))
    };
    // On the accent bar the pale outline icons stay readable in both themes.
    if active {
        let slots: &[f32] = if pinned.is_some() {
            &[0.0, 1.0]
        } else {
            &[0.0]
        };
        for &slot in slots {
            let radius = crate::theme::radii(ui.ctx()).sm;
            ui.painter()
                .rect_filled(button(slot), radius, rgb(p.caption));
        }
    }
    let pin = pinned.is_some_and(|pinned| {
        let pin_icon = if pinned { Icon::Pin } else { Icon::Unpin };
        let pin_label = format!("{} {}", if pinned { "Unpin" } else { "Pin" }, pane.label());
        caption_button(ui, button(1.0), pin_icon, &pin_label)
    });
    let close = caption_button(
        ui,
        button(0.0),
        Icon::Close,
        &format!("Close {}", pane.label()),
    );
    CaptionClick { pin, close, title }
}

/// One tab: icon and name, in Nuxt UI's "link" style: muted text, and the
/// chosen one with an accent line. Returns its response, which can be dragged.
pub fn tab(
    ui: &mut egui::Ui,
    p: &Palette,
    icon: Icon,
    label: &str,
    on: bool,
    from_bottom: bool,
) -> egui::Response {
    let size = egui::TextStyle::Body.resolve(ui.style()).size;
    let radius = crate::theme::radii(ui.ctx()).md;
    let font = FontId::proportional(size);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, egui::Color32::PLACEHOLDER);
    let width = galley.size().x + 34.0;
    let height = (size + 11.0).round();
    let (rect, r) = ui.allocate_exact_size(egui::vec2(width, height), Sense::click_and_drag());
    // A tab, with a selected state: not a toggle, so it can be invoked.
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Tab, true, label));
    ui.ctx()
        .accesskit_node_builder(r.id, |node| node.set_selected(on));
    let color = if on {
        rgb(p.highlighted)
    } else if r.hovered() {
        rgb(p.text)
    } else {
        rgb(p.weak)
    };
    if on {
        ui.painter().rect_filled(rect, radius, rgb(p.panel));
        let y = if from_bottom {
            rect.bottom() - 1.0
        } else {
            rect.top() + 1.0
        };
        ui.painter().hline(
            rect.x_range().shrink(radius.max(4.0)),
            y,
            Stroke::new(stroke::THICK, rgb(p.accent)),
        );
    } else if r.hovered() {
        ui.painter()
            .rect_filled(rect.shrink(1.0), radius, rgb(p.hover));
    }
    let at = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 14.0, rect.center().y),
        egui::Vec2::splat(16.0),
    );
    icons::paint(ui.painter(), at, icon, true);
    ui.painter().galley(
        egui::pos2(rect.left() + 26.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    r
}

/// The tabs along the bottom of a tab group, each with its response.
pub fn tabs(
    ui: &mut egui::Ui,
    p: &Palette,
    panes: &[Pane],
    active: Pane,
) -> Vec<(Pane, egui::Response)> {
    let mut out = Vec::with_capacity(panes.len());
    // A second row rather than a clipped name when the dock is narrow.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 1.0);
        ui.add_space(space::XS);
        for &pane in panes {
            let r = tab(ui, p, pane_icon(pane), pane.label(), pane == active, true);
            out.push((pane, r));
        }
    });
    out
}

pub const STRIP: f32 = 24.0;

/// The names of auto-hidden panes on a narrow strip along a window edge.
pub fn strip(
    ui: &mut egui::Ui,
    p: &Palette,
    panes: &[Pane],
    upright: bool,
    open: Option<Pane>,
) -> Vec<(Pane, egui::Response)> {
    let mut out = Vec::with_capacity(panes.len());
    let size = egui::TextStyle::Body.resolve(ui.style()).size;
    let layout = if upright {
        egui::Layout::top_down(egui::Align::Min)
    } else {
        egui::Layout::left_to_right(egui::Align::Min)
    };
    ui.with_layout(layout, |ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
        for &pane in panes {
            let galley = ui.painter().layout_no_wrap(
                pane.label().to_string(),
                FontId::proportional(size),
                rgb(p.caption_text),
            );
            let long = galley.size().x + 34.0;
            let extent = if upright {
                egui::vec2(STRIP, long)
            } else {
                egui::vec2(long, STRIP)
            };
            let (rect, r) = ui.allocate_exact_size(extent, Sense::click());
            let label = format!("Show {}", pane.label());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
            let fill = if r.hovered() || open == Some(pane) {
                p.hover
            } else {
                p.caption
            };
            ui.painter().rect(
                rect.shrink(1.0),
                crate::theme::radii(ui.ctx()).md,
                rgb(fill),
                Stroke::new(stroke::THIN, rgb(p.border)),
                egui::StrokeKind::Inside,
            );
            let centre = if upright {
                egui::pos2(rect.center().x, rect.top() + 13.0)
            } else {
                egui::pos2(rect.left() + 13.0, rect.center().y)
            };
            icons::paint(
                ui.painter(),
                egui::Rect::from_center_size(centre, egui::Vec2::splat(16.0)),
                pane_icon(pane),
                true,
            );
            if upright {
                let at = egui::pos2(rect.center().x + galley.size().y / 2.0, rect.top() + 26.0);
                let text = egui::epaint::TextShape::new(at, galley, rgb(p.caption_text))
                    .with_angle(std::f32::consts::FRAC_PI_2);
                ui.painter().add(text);
            } else {
                let at = egui::pos2(rect.left() + 26.0, rect.center().y - galley.size().y / 2.0);
                ui.painter().galley(at, galley, rgb(p.caption_text));
            }
            out.push((pane, r));
        }
    });
    out
}

/// A sunken status-bar field: icon and text.
fn cell(ui: &mut egui::Ui, p: &Palette, icon: Icon, text: &str, clickable: bool) -> egui::Response {
    let size = egui::TextStyle::Body.resolve(ui.style()).size;
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_string(), FontId::proportional(size), rgb(p.text));
    let extent = egui::vec2(galley.size().x + 30.0, (size + 8.0).round());
    let (rect, r) = ui.allocate_exact_size(
        extent,
        if clickable {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    r.widget_info(|| {
        if clickable {
            egui::WidgetInfo::labeled(egui::Role::Button, true, text)
        } else {
            egui::WidgetInfo::labeled(egui::Role::Label, true, text)
        }
    });
    let fill = if clickable && r.hovered() {
        p.hover
    } else {
        p.panel
    };
    ui.painter().rect(
        rect,
        crate::theme::radii(ui.ctx()).md,
        rgb(fill),
        Stroke::new(stroke::THIN, rgb(p.toolbar_edge)),
        egui::StrokeKind::Inside,
    );
    let at = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 12.0, rect.center().y),
        egui::Vec2::splat(16.0),
    );
    icons::paint(ui.painter(), at, icon, true);
    ui.painter().galley(
        egui::pos2(rect.left() + 23.0, rect.center().y - galley.size().y / 2.0),
        galley,
        rgb(p.text),
    );
    r
}

/// Counts on the left, then the active sets as pickers.
pub fn status_bar(ui: &mut egui::Ui, s: &AppState) -> Option<Command> {
    let p = s.palette();
    let mut command = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let m = &s.doc.model;
        cell(
            ui,
            &p,
            Icon::Node,
            &format!("Nodes: {}", m.nodes.len()),
            false,
        );
        cell(
            ui,
            &p,
            Icon::Element,
            &format!("Elements: {}", m.elements.len()),
            false,
        );
        ui.add_space(space::L);
        let a = s.doc.active;
        let trays = [
            ("Prop", "Active property", Kind::Property, a.property),
            ("Ld", "Active load set", Kind::LoadSet, a.load_set),
            (
                "Con",
                "Active constraint set",
                Kind::ConstraintSet,
                a.constraint_set,
            ),
            ("Grp", "Active group", Kind::Group, a.group),
            ("Out", "Active output set", Kind::OutputSet, a.output_set),
        ];
        for (name, hint, kind, active) in trays {
            // The "Out" cell names what the window shows, animation included.
            let animated = s
                .views
                .get(s.active_view)
                .and_then(|v| v.viewport.animated_set());
            let active = if kind == Kind::OutputSet {
                animated.or(active)
            } else {
                active
            };
            let title_of = |r: entity::EntityRef| match entity::result_set(&s.doc, r.id) {
                Some(set) if r.kind == Kind::OutputSet => {
                    entity::set_title(set, s.settings.post.value_format)
                }
                _ => entity::title(&s.doc, r),
            };
            let shown = match active {
                Some(id) => {
                    let title = title_of(entity::EntityRef::new(kind, id));
                    let short: String = title.chars().take(20).collect();
                    let cut = if short.len() < title.len() { "..." } else { "" };
                    format!("{name}: {id}..{short}{cut}")
                }
                None => format!("{name}: none"),
            };
            let r = cell(ui, &p, icons::for_kind(kind), &shown, true);
            let r = r.on_hover_text(hint);
            egui::Popup::menu(&r).show(|ui| {
                ui.set_min_width(200.0);
                ui.weak(hint);
                let all = entity::all_of(&s.doc, kind);
                if all.is_empty() {
                    ui.weak("None in the model");
                }
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for r in all {
                            let text = format!("{}..{}", r.id, title_of(r));
                            let item = crate::toolbars::menu_item(
                                ui,
                                None,
                                &text,
                                true,
                                Some(active == Some(r.id)),
                            );
                            if item.clicked() {
                                command = Some(Command::Activate(r));
                                ui.close();
                            }
                        }
                    });
            });
        }
        // The contoured vector of the active window, beside its output set.
        if let Some((_, set)) = crate::panes::postprocessing::current_set(s) {
            let view = s
                .views
                .get(s.active_view.min(s.views.len().saturating_sub(1)));
            let chosen = view.filter(|v| v.viewport.display.contour).and_then(|v| {
                v.viewport
                    .display
                    .vector
                    .clone()
                    .or_else(|| set.vectors.first().map(|x| x.name.clone()))
            });
            let shown = format!("Vec: {}", chosen.as_deref().unwrap_or("none"));
            let r =
                cell(ui, &p, Icon::Vector, &shown, true).on_hover_text("Contoured output vector");
            egui::Popup::menu(&r).show(|ui| {
                ui.set_min_width(220.0);
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        let mut picked = chosen.clone();
                        crate::panes::postprocessing::vector_menu(ui, set, &mut picked);
                        if picked != chosen {
                            if let Some(name) = picked {
                                command =
                                    Some(Command::Post(crate::post::Action::ShowVector(name)));
                                ui.close();
                            }
                        }
                    });
            });
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(space::XS);
            ui.weak(s.solve.status_text());
        });
    });
    command
}
