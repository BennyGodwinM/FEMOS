//! Drives the real application with raw input events, through egui's own input
//! path, without a window or a GPU. What a test can see is what a screen reader
//! sees: the accessibility tree, hit-tested by the same code Windows uses.

mod raster;

mod tests_audit;
mod tests_crawl;
mod tests_dock;
mod tests_hit;
mod tests_input;
mod tests_post;
mod tests_solve;

use crate::app::App;
use crate::safeio::test_dir::TestDir;
use crate::state::AppState;
use accesskit_consumer::{common_filter, FilterResult, NodeRef, Tree};
pub use eframe::egui::Role;
use eframe::egui::{
    self, accesskit, pos2, vec2, Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2,
};
use std::time::{Duration, Instant};

/// One node of the accessibility tree.
#[derive(Clone, Debug)]
pub struct Found {
    pub id: accesskit::NodeId,
    pub role: Role,
    pub name: String,
    pub value: Option<String>,
    /// In points.
    pub rect: Option<Rect>,
    pub enabled: bool,
    pub checked: Option<bool>,
    pub clickable: bool,
    pub modal: bool,
}

/// Changes of the tree are not announced to anyone here.
struct Silent;
impl accesskit_consumer::TreeChangeHandler for Silent {
    fn node_added(&mut self, _: &NodeRef<'_>) {}
    fn node_updated(&mut self, _: &NodeRef<'_>, _: &NodeRef<'_>) {}
    fn focus_moved(&mut self, _: Option<&NodeRef<'_>>, _: Option<&NodeRef<'_>>) {}
    fn node_removed(&mut self, _: &NodeRef<'_>) {}
}

pub struct Harness {
    pub app: App,
    pub ctx: egui::Context,
    /// Folder for the settings, jobs and pictures of this run.
    pub dir: TestDir,
    /// Physical pixels and the system's scale.
    pub screen: Vec2,
    pub native_ppp: f32,
    pub maximised: bool,
    time: f64,
    modifiers: Modifiers,
    tree: Option<Tree>,
    shapes: Vec<egui::epaint::ClippedShape>,
    textures: raster::Textures,
    pub copied: Vec<String>,
}

/// The repository's `solvers` folder, if it holds something.
pub fn solvers() -> Option<String> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()?
        .join("solvers");
    dir.join("mystran")
        .is_dir()
        .then(|| dir.display().to_string())
}

pub fn fixture(name: &str) -> String {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("fixtures")
        .join(name)
        .display()
        .to_string()
}

impl Harness {
    /// Starts the application as `femos <args>` would, at 1440 x 880.
    pub fn new(args: &[&str]) -> Harness {
        Harness::sized(args, [1440.0, 880.0], 1.0)
    }

    pub fn sized(args: &[&str], screen: [f32; 2], native_ppp: f32) -> Harness {
        Harness::in_dir(TestDir::new("harness"), args, screen, native_ppp)
    }

    /// The same in a folder that may already hold a settings file.
    pub fn in_dir(dir: TestDir, args: &[&str], screen: [f32; 2], native_ppp: f32) -> Harness {
        let settings = dir.path("settings.json");
        let data = dir.path("data");
        let mut list: Vec<std::ffi::OsString> = args.iter().map(Into::into).collect();
        list.extend([
            "--settings".into(),
            settings.into(),
            "--data".into(),
            data.into(),
        ]);
        let args = crate::parse_args(list).unwrap_or_else(|e| panic!("arguments: {e}"));
        let state = crate::startup_state(&args);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let app = App::with_context(&ctx, state, None, None);
        let mut h = Harness {
            app,
            ctx,
            dir,
            screen: vec2(screen[0], screen[1]),
            native_ppp,
            maximised: false,
            time: 0.0,
            modifiers: Modifiers::NONE,
            tree: None,
            shapes: Vec::new(),
            textures: Default::default(),
            copied: Vec::new(),
        };
        h.settle();
        h
    }

    pub fn state(&self) -> &AppState {
        &self.app.state
    }
    pub fn state_mut(&mut self) -> &mut AppState {
        &mut self.app.state
    }

    /// The window's size in points.
    pub fn size(&self) -> Vec2 {
        self.screen / (self.native_ppp * self.ctx.zoom_factor())
    }

    /// One frame with these events.
    pub fn frame(&mut self, events: Vec<Event>) {
        self.time += 1.0 / 60.0;
        let screen = Rect::from_min_size(Pos2::ZERO, self.size());
        let mut input = egui::RawInput {
            screen_rect: Some(screen),
            time: Some(self.time),
            events,
            focused: true,
            max_texture_side: Some(4096),
            ..Default::default()
        };
        if let Some(v) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
            v.native_pixels_per_point = Some(self.native_ppp);
            v.inner_rect = Some(screen);
            v.monitor_size = Some(screen.size());
            v.maximized = Some(self.maximised);
            v.focused = Some(true);
        }
        let app = &mut self.app;
        let ctx = self.ctx.clone();
        let mut out = self.ctx.run_ui(input, |ui| {
            app.safety(&ctx);
            app.draw(ui);
        });
        self.textures.apply(&out.textures_delta);
        out.textures_delta.clear();
        self.shapes = std::mem::take(&mut out.shapes);
        for c in out.platform_output.commands.drain(..) {
            if let egui::OutputCommand::CopyText(t) = c {
                self.copied.push(t);
            }
        }
        if let Some(update) = out.platform_output.accesskit_update.take() {
            // As the Windows adapter does: one tree, changed by every update.
            match &mut self.tree {
                Some(tree) => tree.update_and_process_changes(update, &mut Silent),
                None => self.tree = Some(Tree::new(update, true)),
            }
        }
    }

    pub fn step(&mut self) {
        self.frame(Vec::new());
    }

    /// Enough frames for sizing passes, popups and queued commands to finish.
    pub fn settle(&mut self) {
        for _ in 0..4 {
            self.step();
        }
    }

    pub fn run_frames(&mut self, n: usize) {
        for _ in 0..n {
            self.step();
        }
    }

    // ----- queries -----

    fn describe(node: &NodeRef<'_>) -> Found {
        let role = node.role();
        let value = node.value();
        let name = node
            .label()
            .or_else(|| (role == Role::Label).then(|| value.clone()).flatten())
            .unwrap_or_default();
        Found {
            id: node.locate().0,
            role,
            name,
            value,
            rect: node
                .bounding_box()
                .map(|_| ())
                .and(node.raw_bounds())
                .map(|r| {
                    Rect::from_min_max(
                        pos2(r.x0 as f32, r.y0 as f32),
                        pos2(r.x1 as f32, r.y1 as f32),
                    )
                }),
            enabled: !node.is_disabled(),
            checked: node.toggled().map(|t| t == accesskit::Toggled::True),
            clickable: node.supports_action(accesskit::Action::Click, &|_| FilterResult::Include),
            modal: node.is_modal(),
        }
    }

    /// Every node, in tree order (later nodes lie on top).
    pub fn nodes(&self) -> Vec<Found> {
        fn walk(node: NodeRef<'_>, out: &mut Vec<Found>) {
            if node.is_hidden() {
                return;
            }
            out.push(Harness::describe(&node));
            for child in node.children() {
                walk(child, out);
            }
        }
        let mut out = Vec::new();
        if let Some(t) = &self.tree {
            walk(t.state().root(), &mut out);
        }
        out
    }

    pub fn find(&self, test: impl Fn(&Found) -> bool) -> Vec<Found> {
        self.nodes().into_iter().filter(|n| test(n)).collect()
    }

    pub fn named(&self, name: &str) -> Vec<Found> {
        self.find(|n| n.name == name)
    }

    pub fn shows(&self, text: &str) -> bool {
        self.nodes()
            .iter()
            .any(|n| n.name.contains(text) || n.value.as_deref().is_some_and(|v| v.contains(text)))
    }

    /// What the Windows adapter answers for this point: its
    /// `ElementProviderFromPoint` calls this very search, with the point in
    /// physical pixels of the client area taken through the root's transform.
    /// Children are searched last first, each before its parent's own
    /// rectangle.
    pub fn hit(&self, at: Pos2) -> Option<Found> {
        let tree = self.tree.as_ref()?;
        let root = tree.state().root();
        let point = root.transform().inverse() * self.physical(at);
        root.node_at_point(point, &common_filter)
            .map(|n| Harness::describe(&n))
    }

    fn physical(&self, at: Pos2) -> accesskit::Point {
        let ppp = f64::from(self.native_ppp * self.ctx.zoom_factor());
        accesskit::Point::new(f64::from(at.x) * ppp, f64::from(at.y) * ppp)
    }

    /// What a client finds that goes down the tree Windows shows it, topmost
    /// child first, and only into elements whose rectangle holds the point.
    pub fn walked(&self, at: Pos2) -> Option<Found> {
        fn down<'a>(node: NodeRef<'a>, at: accesskit::Point) -> Option<NodeRef<'a>> {
            node.filtered_children(common_filter)
                .rev()
                .find(|c| c.bounding_box().is_some_and(|r| r.contains(at)))
                .map(|c| down(c, at).unwrap_or(c))
        }
        let root = self.tree.as_ref()?.state().root();
        down(root, self.physical(at)).map(|n| Harness::describe(&n))
    }

    /// The topmost clickable, enabled node with this name.
    fn target(&self, role: Option<Role>, name: &str) -> Found {
        let all = self.named(name);
        let found = all.iter().rev().find(|n| {
            n.clickable && n.enabled && n.rect.is_some() && role.is_none_or(|r| r == n.role)
        });
        found.cloned().unwrap_or_else(|| {
            panic!("no enabled clickable '{name}' ({role:?}); nodes with that name: {all:?}\nbuttons shown: {:?}", self.button_names())
        })
    }

    /// The clickable control that goes by this name.
    pub fn target_named(&self, name: &str) -> Found {
        self.target(None, name)
    }

    pub fn button_names(&self) -> Vec<String> {
        self.find(|n| n.clickable && !n.name.is_empty())
            .into_iter()
            .map(|n| n.name)
            .collect()
    }

    // ----- audit -----

    /// The part of a widget that is on screen and can be pointed at.
    pub fn visible_rect(&self, f: &Found) -> Option<Rect> {
        #[allow(unsafe_code)]
        // SAFETY: the node id is the value of an egui `Id`.
        let id = unsafe { egui::Id::from_high_entropy_bits(f.id.0) };
        let r = self.ctx.read_response(id)?.interact_rect;
        r.is_positive().then_some(r)
    }

    fn layer(&self, f: &Found) -> Option<egui::LayerId> {
        #[allow(unsafe_code)]
        // SAFETY: the node id is the value of an egui `Id`.
        let id = unsafe { egui::Id::from_high_entropy_bits(f.id.0) };
        self.ctx.read_response(id).map(|r| r.layer_id)
    }

    /// Whether `top` is drawn in a layer over that of `under`.
    fn above(&self, top: &Found, under: &Found) -> bool {
        let (Some(top), Some(under)) = (self.layer(top), self.layer(under)) else {
            return false;
        };
        let order: Vec<egui::LayerId> = self.ctx.memory(|m| m.layer_ids().collect());
        let rank = |l: egui::LayerId| (l.order, order.iter().position(|x| *x == l));
        rank(top) > rank(under)
    }

    /// Layers above the panes: windows, dialogs and popups.
    pub fn overlays(&self) -> usize {
        self.ctx.memory(|m| {
            m.areas()
                .visible_layer_ids()
                .into_iter()
                .filter(|l| matches!(l.order, egui::Order::Middle | egui::Order::Foreground))
                .count()
        })
    }

    /// Everything wrong with the controls on screen, and how many were looked at.
    pub fn audit(&self) -> (usize, Vec<String>) {
        let (mut seen, mut wrong) = (0, Vec::new());
        for n in self.nodes() {
            let field = matches!(
                n.role,
                Role::TextInput
                    | Role::MultilineTextInput
                    | Role::SpinButton
                    | Role::Slider
                    | Role::ComboBox
                    | Role::CheckBox
                    | Role::RadioButton
            );
            if !(n.clickable || field) || n.role == Role::GenericContainer {
                continue;
            }
            let Some(rect) = self.visible_rect(&n) else {
                continue;
            };
            seen += 1;
            let at = rect.center();
            let place = format!("{:?} \x27{}\x27 at {:.0},{:.0}", n.role, n.name, at.x, at.y);
            if n.role == Role::Unknown {
                wrong.push(format!("no role: {place}"));
            }
            if n.name.trim().is_empty() {
                wrong.push(format!("no name: {place}"));
            }
            if n.enabled {
                for (how, got) in [("hit test", self.hit(at)), ("walk", self.walked(at))] {
                    match got {
                        Some(h) if h.id == n.id => {}
                        // Lying under an open window or menu is as it should be.
                        Some(h) if self.above(&h, &n) => {}
                        // A scroll bar floats over the edge of what it scrolls.
                        Some(h) if h.role == Role::ScrollBar => {}
                        Some(h) => wrong.push(format!(
                            "{how}: {place} gives {:?} \x27{}\x27",
                            h.role, h.name
                        )),
                        None => wrong.push(format!("{how}: {place} gives nothing")),
                    }
                }
            }
        }
        (seen, wrong)
    }

    // ----- pointer -----

    pub fn move_to(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
    }

    fn button_event(&self, at: Pos2, button: PointerButton, pressed: bool) -> Event {
        Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: self.modifiers,
        }
    }

    pub fn click_with(&mut self, at: Pos2, button: PointerButton) {
        self.move_to(at);
        self.step();
        self.frame(vec![self.button_event(at, button, true)]);
        self.frame(vec![self.button_event(at, button, false)]);
        self.settle();
    }

    pub fn click_at(&mut self, at: Pos2) {
        self.click_with(at, PointerButton::Primary);
    }

    pub fn right_click_at(&mut self, at: Pos2) {
        self.click_with(at, PointerButton::Secondary);
    }

    pub fn double_click_at(&mut self, at: Pos2) {
        self.run_frames(30);
        self.move_to(at);
        self.step();
        for pressed in [true, false, true, false] {
            self.frame(vec![self.button_event(at, PointerButton::Primary, pressed)]);
        }
        self.settle();
    }

    pub fn click_text(&mut self, name: &str) {
        let at = self.centre(&self.target(None, name));
        self.click_at(at);
    }

    pub fn click_role_name(&mut self, role: Role, name: &str) {
        let at = self.centre(&self.target(Some(role), name));
        self.click_at(at);
    }

    pub fn centre(&self, f: &Found) -> Pos2 {
        f.rect
            .unwrap_or_else(|| panic!("'{}' has no bounds", f.name))
            .center()
    }

    /// Press at `from`, move in `steps` frames, release at `to`.
    pub fn drag(&mut self, from: Pos2, to: Pos2, steps: usize) {
        self.drag_with(from, to, steps, PointerButton::Primary);
    }

    pub fn drag_with(&mut self, from: Pos2, to: Pos2, steps: usize, button: PointerButton) {
        self.move_to(from);
        self.step();
        self.frame(vec![self.button_event(from, button, true)]);
        for i in 1..=steps.max(1) {
            self.move_to(from.lerp(to, i as f32 / steps.max(1) as f32));
        }
        self.frame(vec![self.button_event(to, button, false)]);
        self.settle();
    }

    /// The whole press, move and release delivered in one frame.
    pub fn drag_in_one_frame(&mut self, from: Pos2, to: Pos2, button: PointerButton) {
        self.move_to(from);
        self.step();
        self.frame(vec![
            self.button_event(from, button, true),
            Event::PointerMoved(from.lerp(to, 0.5)),
            Event::PointerMoved(to),
            self.button_event(to, button, false),
        ]);
        self.run_frames(6);
    }

    pub fn scroll_at(&mut self, at: Pos2, lines: f32) {
        self.move_to(at);
        self.step();
        self.frame(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, lines),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: self.modifiers,
        }]);
        self.run_frames(20);
    }

    // ----- keyboard -----

    pub fn key(&mut self, key: Key) {
        self.chord(Modifiers::NONE, key);
    }

    pub fn chord(&mut self, modifiers: Modifiers, key: Key) {
        self.modifiers = modifiers;
        self.frame(vec![Event::ModifiersChanged(modifiers)]);
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        self.frame(vec![event(true)]);
        self.frame(vec![event(false)]);
        self.modifiers = Modifiers::NONE;
        self.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        self.settle();
    }

    pub fn type_text(&mut self, text: &str) {
        self.frame(vec![Event::Text(text.to_string())]);
        self.settle();
    }

    // ----- accessibility -----

    /// Sends the accessibility "invoke" action, as a screen reader does.
    pub fn invoke(&mut self, f: &Found) {
        self.frame(vec![Event::AccessKitActionRequest(
            accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target_tree: accesskit::TreeId::ROOT,
                target_node: f.id,
                data: None,
            },
        )]);
        self.settle();
    }

    pub fn invoke_accessible(&mut self, name: &str) {
        let f = self.target(None, name);
        self.invoke(&f);
    }

    /// Opens a menu bar entry and its submenus, then picks the last label.
    pub fn menu(&mut self, path: &[&str]) {
        let Some((first, rest)) = path.split_first() else {
            return;
        };
        // The bar comes first in the tree; the same words appear further on.
        let bar = self
            .named(first)
            .into_iter()
            .find(|n| n.role == Role::Button)
            .unwrap_or_else(|| panic!("no menu '{first}'"));
        let at = self.centre(&bar);
        self.click_at(at);
        for name in rest {
            self.click_text(name);
        }
    }

    // ----- waiting and pictures -----

    /// Steps until no file is being read and no analysis is running or waiting
    /// for a worker. A question to the user ends the wait too.
    pub fn wait_for_job(&mut self) {
        let start = Instant::now();
        loop {
            self.step();
            let s = self.state();
            let asking = s.solve.asking();
            if s.job.is_none() && !s.script.running() && (s.solve.active() == 0 || asking) {
                break;
            }
            assert!(
                start.elapsed().as_secs_f64() < 2.0 * crate::solve::test_timeout(),
                "job did not finish: {:?}",
                self.log_tail(20)
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        self.settle();
    }

    pub fn log_tail(&self, n: usize) -> Vec<String> {
        let e = &self.state().log.entries;
        e.iter()
            .skip(e.len().saturating_sub(n))
            .map(|x| x.line())
            .collect()
    }

    pub fn logged(&self, text: &str) -> bool {
        self.state()
            .log
            .entries
            .iter()
            .any(|e| e.text.contains(text))
    }

    /// Saves what egui drew. The 3D model itself needs the GPU and is left out.
    pub fn screenshot(&mut self, path: &std::path::Path) {
        let ppp = self.native_ppp * self.ctx.zoom_factor();
        let meshes = self.ctx.tessellate(self.shapes.clone(), ppp);
        let [w, h] = [self.screen.x as usize, self.screen.y as usize];
        let rgba = self.textures.render(&meshes, [w, h], ppp);
        let file = std::fs::File::create(path).unwrap_or_else(|e| panic!("{e}"));
        let mut enc = png::Encoder::new(file, w as u32, h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().unwrap_or_else(|e| panic!("{e}"));
        writer
            .write_image_data(&rgba)
            .unwrap_or_else(|e| panic!("{e}"));
    }
}
