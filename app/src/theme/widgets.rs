//! Widgets shaped like Nuxt UI's: button variants, checkbox, switch, radio,
//! tabs, badge, keyboard chip, card, alert, modal and the focus ring. They
//! report the same roles and names to a screen reader as egui's own.

use super::tokens::{self, space, stroke, SOFT};
use super::{current, medium, rgb, semibold};
use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, Response, Sense, Stroke, StrokeKind, TextStyle, Ui,
    WidgetText,
};

/// Nuxt UI's button variants.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Variant {
    /// The default action of a dialog.
    Solid,
    Outline,
    Soft,
    Subtle,
    Ghost,
    Link,
}

/// A button of the given variant in the accent colour (`Outline` is neutral).
pub fn button(ui: &mut Ui, variant: Variant, label: impl Into<WidgetText>) -> Response {
    button_enabled(ui, true, variant, label)
}

pub fn button_enabled(
    ui: &mut Ui,
    enabled: bool,
    variant: Variant,
    label: impl Into<WidgetText>,
) -> Response {
    let t = current(ui.ctx());
    let ground = t.p.elevated;
    let accent = t.p.accent;
    let tint = |a: f32| rgb(tokens::mix(ground, accent, a));
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for (state, step) in [
            (&mut w.inactive, 0.0),
            (&mut w.hovered, 1.0),
            (&mut w.active, 2.0),
        ] {
            let (fill, border, text) = match variant {
                Variant::Solid => {
                    let fill = rgb(tokens::mix(accent, ground, 0.12 * step));
                    (fill, fill, rgb(t.p.on_accent))
                }
                Variant::Outline => continue,
                Variant::Soft => (tint(SOFT + 0.05 * step), Color32::TRANSPARENT, rgb(accent)),
                Variant::Subtle => (tint(SOFT + 0.05 * step), tint(0.35), rgb(accent)),
                Variant::Ghost => (
                    if step == 0.0 {
                        Color32::TRANSPARENT
                    } else {
                        tint(SOFT * step)
                    },
                    Color32::TRANSPARENT,
                    rgb(accent),
                ),
                Variant::Link => (Color32::TRANSPARENT, Color32::TRANSPARENT, rgb(accent)),
            };
            state.weak_bg_fill = fill;
            state.bg_fill = fill;
            state.bg_stroke = Stroke::new(stroke::THIN, border);
            state.fg_stroke = Stroke::new(stroke::THIN, text);
        }
        ui.add_enabled(enabled, egui::Button::new(label.into()))
    })
    .inner
}

/// The solid accent button: a dialog's default action.
pub fn primary(ui: &mut Ui, label: impl Into<WidgetText>) -> Response {
    button(ui, Variant::Solid, label)
}

fn label_galley(ui: &Ui, text: WidgetText, lead: f32) -> Option<std::sync::Arc<egui::Galley>> {
    if text.is_empty() {
        return None;
    }
    let width = (ui.available_width() - lead).max(0.0);
    Some(text.into_galley(ui, None, width, TextStyle::Button))
}

/// A box, circle or track followed by its label, all one click target.
fn toggle(
    ui: &mut Ui,
    mark: egui::Vec2,
    text: WidgetText,
    info: impl Fn(&str) -> egui::WidgetInfo,
    paint: impl FnOnce(&Ui, &Response, egui::Rect),
) -> Response {
    let gap = ui.spacing().icon_spacing;
    let galley = label_galley(ui, text, mark.x + gap);
    let name = galley.as_ref().map_or("", |g| g.text()).to_string();
    let mut size = mark;
    if let Some(g) = &galley {
        size.x += gap + g.size().x;
        size.y = size.y.max(g.size().y);
    }
    size.y = size.y.max(ui.spacing().interact_size.y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| info(&name));
    if ui.is_rect_visible(rect) {
        let at = egui::Rect::from_min_size(pos2(rect.left(), rect.center().y - mark.y / 2.0), mark);
        paint(ui, &response, at);
        if let Some(g) = galley {
            let colour = ui.style().interact(&response).text_color();
            let pos = pos2(at.right() + gap, rect.center().y - g.size().y / 2.0);
            ui.painter().galley(pos, g, colour);
        }
    }
    response
}

fn faded(ui: &Ui, c: [u8; 3]) -> Color32 {
    if ui.is_enabled() {
        rgb(c)
    } else {
        rgb(c).gamma_multiply(0.5)
    }
}

/// A check box: ringed when off, filled with the accent when on.
pub fn checkbox(ui: &mut Ui, on: &mut bool, text: impl Into<WidgetText>) -> Response {
    let t = current(ui.ctx());
    let side = ui.spacing().icon_width;
    let enabled = ui.is_enabled();
    let value = *on;
    let mut response = toggle(
        ui,
        egui::Vec2::splat(side),
        text.into(),
        // The state after this click, as egui's own check box reports it.
        |name| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, value, name),
        |ui, r, at| {
            let shown = value != r.clicked();
            let ring = if shown || r.hovered() {
                t.p.accent
            } else {
                t.p.border_accented
            };
            let fill = if shown { t.p.accent } else { t.p.input };
            ui.painter().rect(
                at,
                CornerRadius::from(t.r.sm.min(side * 0.3)),
                faded(ui, fill),
                Stroke::new(stroke::THIN, faded(ui, ring)),
                StrokeKind::Inside,
            );
            if shown {
                let p = |x: f32, y: f32| at.min + vec2(x, y) * side;
                ui.painter().add(egui::Shape::line(
                    vec![p(0.22, 0.52), p(0.42, 0.72), p(0.78, 0.30)],
                    Stroke::new(stroke::THICK, faded(ui, t.p.on_accent)),
                ));
            }
        },
    );
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response
}

/// An on/off setting as a sliding switch. To a screen reader it is a check box.
pub fn switch(ui: &mut Ui, on: &mut bool, text: impl Into<WidgetText>) -> Response {
    let t = current(ui.ctx());
    let height = ui.spacing().icon_width;
    let enabled = ui.is_enabled();
    let value = *on;
    let mut response = toggle(
        ui,
        vec2(height * 1.8, height),
        text.into(),
        |name| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, value, name),
        |ui, r, at| {
            let shown = value != r.clicked();
            let travel = ui.ctx().animate_bool(r.id, shown);
            let fill = if shown { t.p.accent } else { t.p.accented };
            let round = CornerRadius::from(if t.r.sm > 0.0 { height / 2.0 } else { 0.0 });
            ui.painter().rect_filled(at, round, faded(ui, fill));
            let thumb = height / 2.0 - stroke::THICK;
            let x = egui::lerp(at.left() + height / 2.0..=at.right() - height / 2.0, travel);
            ui.painter()
                .circle_filled(pos2(x, at.center().y), thumb, faded(ui, t.p.panel));
        },
    );
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response
}

/// A radio button with an accent ring and dot when chosen.
pub fn radio(ui: &mut Ui, chosen: bool, text: impl Into<WidgetText>) -> Response {
    let t = current(ui.ctx());
    let side = ui.spacing().icon_width;
    let enabled = ui.is_enabled();
    toggle(
        ui,
        egui::Vec2::splat(side),
        text.into(),
        |name| egui::WidgetInfo::selected(egui::Role::RadioButton, enabled, chosen, name),
        |ui, r, at| {
            let shown = chosen || r.clicked();
            let ring = if shown || r.hovered() {
                t.p.accent
            } else {
                t.p.border_accented
            };
            ui.painter().circle(
                at.center(),
                side / 2.0 - stroke::THIN,
                faded(ui, t.p.input),
                Stroke::new(stroke::MEDIUM, faded(ui, ring)),
            );
            if shown {
                ui.painter()
                    .circle_filled(at.center(), side * 0.24, faded(ui, t.p.accent));
            }
        },
    )
}

pub fn radio_value<T: PartialEq>(
    ui: &mut Ui,
    current_value: &mut T,
    value: T,
    text: impl Into<WidgetText>,
) -> Response {
    let mut response = radio(ui, *current_value == value, text);
    if response.clicked() && *current_value != value {
        *current_value = value;
        response.mark_changed();
    }
    response
}

/// Nuxt UI's pill tabs: a raised list with the chosen tab filled.
pub fn tabs<T: PartialEq>(
    ui: &mut Ui,
    value: &mut T,
    items: impl IntoIterator<Item = (T, String)>,
) {
    let t = current(ui.ctx());
    egui::Frame::new()
        .fill(rgb(if t.dark { t.p.category } else { t.p.hover }))
        .corner_radius(CornerRadius::from(t.r.lg))
        .inner_margin(egui::Margin::same(space::XS as i8))
        .show(ui, |ui| {
            let v = ui.visuals_mut();
            v.selection.bg_fill = rgb(t.p.accent);
            v.selection.stroke = Stroke::new(stroke::THIN, rgb(t.p.on_accent));
            v.widgets.hovered.weak_bg_fill = Color32::TRANSPARENT;
            v.widgets.hovered.bg_stroke = Stroke::NONE;
            v.widgets.active.weak_bg_fill = Color32::TRANSPARENT;
            ui.spacing_mut().button_padding.x = space::L;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = space::XS;
                for (item, label) in items {
                    ui.selectable_value(value, item, label);
                }
            });
        });
}

/// A soft badge in `colour`: a count or a status.
pub fn badge(ui: &mut Ui, text: &str, colour: [u8; 3]) -> Response {
    let t = current(ui.ctx());
    let size = TextStyle::Small.resolve(ui.style()).size;
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), medium(size), rgb(colour));
    let extent = galley.size() + vec2(space::M + space::XS, space::XS);
    let (rect, r) = ui.allocate_exact_size(extent, Sense::hover());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    ui.painter().rect(
        rect,
        CornerRadius::from(t.r.md),
        rgb(tokens::mix(t.p.elevated, colour, SOFT)),
        Stroke::new(stroke::THIN, rgb(tokens::mix(t.p.elevated, colour, 0.3))),
        StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, rgb(colour));
    r
}

/// Draws the ring of a keyboard chip round `rect`.
pub fn kbd_ring(ui: &Ui, rect: egui::Rect) {
    let t = current(ui.ctx());
    ui.painter().rect_stroke(
        rect,
        CornerRadius::from(t.r.sm),
        Stroke::new(stroke::THIN, rgb(t.p.border_accented)),
        StrokeKind::Inside,
    );
}

/// A keyboard key, as a chip.
pub fn kbd(ui: &mut Ui, key: &str) {
    let t = current(ui.ctx());
    let size = TextStyle::Small.resolve(ui.style()).size;
    let galley = ui
        .painter()
        .layout_no_wrap(key.to_string(), medium(size), rgb(t.p.text));
    let extent = vec2(galley.size().x + space::M, galley.size().y + space::XXS);
    let (rect, _) = ui.allocate_exact_size(extent, Sense::hover());
    kbd_ring(ui, rect);
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, rgb(t.p.text));
}

/// An outlined card with an optional heading.
pub fn card<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let t = current(ui.ctx());
    egui::Frame::new()
        .stroke(Stroke::new(stroke::THIN, rgb(t.p.border)))
        .corner_radius(CornerRadius::from(t.r.lg))
        .inner_margin(egui::Margin::same(space::L as i8))
        .show(ui, |ui| {
            if !title.is_empty() {
                ui.label(
                    egui::RichText::new(title)
                        .font(semibold(t.font_size))
                        .color(rgb(t.p.highlighted)),
                );
                ui.add_space(space::XS);
            }
            add(ui)
        })
        .inner
}

/// A soft alert in `colour`.
pub fn alert(ui: &mut Ui, colour: [u8; 3], title: &str, body: &str) {
    let t = current(ui.ctx());
    egui::Frame::new()
        .fill(rgb(tokens::mix(t.p.elevated, colour, SOFT)))
        .stroke(Stroke::new(
            stroke::THIN,
            rgb(tokens::mix(t.p.elevated, colour, 0.3)),
        ))
        .corner_radius(CornerRadius::from(t.r.lg))
        .inner_margin(egui::Margin::same(space::L as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new(title)
                    .font(semibold(t.font_size))
                    .color(rgb(colour)),
            );
            if !body.is_empty() {
                ui.label(egui::RichText::new(body).color(rgb(colour)));
            }
        });
}

/// A modal dialog with the program's dimming, ring, radius and padding.
pub fn modal(ctx: &egui::Context, id: egui::Id) -> egui::Modal {
    let t = current(ctx);
    let frame = egui::Frame::new()
        .fill(rgb(t.p.elevated))
        .stroke(Stroke::new(stroke::THIN, rgb(t.p.border_accented)))
        .corner_radius(CornerRadius::from(t.r.lg))
        .inner_margin(egui::Margin::same(space::XL as i8))
        .shadow(tokens::shadow(t.dark));
    egui::Modal::new(id)
        .frame(frame)
        .backdrop_color(tokens::backdrop(t.dark, rgb(t.p.hover)))
}

/// Nuxt UI's `focus-visible` halo round whatever has the keyboard.
pub fn focus_ring(ctx: &egui::Context) {
    let Some(r) = ctx
        .memory(|m| m.focused())
        .and_then(|id| ctx.read_response(id))
    else {
        return;
    };
    // Panes and drawings take focus too; only controls get a halo.
    if r.rect.height() > 3.0 * ctx.global_style().spacing.interact_size.y {
        return;
    }
    let t = current(ctx);
    ctx.layer_painter(r.layer_id)
        .with_clip_rect(r.interact_rect.expand(stroke::HALO))
        .rect_stroke(
            r.rect,
            CornerRadius::from(t.r.md),
            Stroke::new(stroke::HALO, rgb(t.p.accent).gamma_multiply(0.35)),
            StrokeKind::Outside,
        );
}

/// [`checkbox`] as a widget, for `add_enabled` and method chains.
pub struct Check<'a> {
    on: &'a mut bool,
    text: WidgetText,
}

impl<'a> Check<'a> {
    pub fn new(on: &'a mut bool, text: impl Into<WidgetText>) -> Self {
        Check {
            on,
            text: text.into(),
        }
    }
}

impl egui::Widget for Check<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        checkbox(ui, self.on, self.text)
    }
}

/// [`radio`] as a widget.
pub struct Radio {
    chosen: bool,
    text: WidgetText,
}

impl Radio {
    pub fn new(chosen: bool, text: impl Into<WidgetText>) -> Self {
        Radio {
            chosen,
            text: text.into(),
        }
    }
}

impl egui::Widget for Radio {
    fn ui(self, ui: &mut Ui) -> Response {
        radio(ui, self.chosen, self.text)
    }
}
